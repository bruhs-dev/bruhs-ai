"""Run focused, offline Rust checks and record the source identity they tested."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time


def git(*args):
    return subprocess.check_output(["git", *args])


def changed_paths(base):
    revision = git("rev-parse", "--verify", "--end-of-options", base + "^{commit}").strip().decode()
    changed = git("diff", "--name-only", "--no-renames", "-z", revision, "--")
    new = git("ls-files", "--others", "--exclude-standard", "-z")
    return {os.fsdecode(name) for name in (changed + new).split(b"\0") if name}


def workspace():
    head = git("rev-parse", "HEAD").decode().strip()
    status = git("status", "--porcelain=v2", "--no-renames", "-z", "--untracked-files=all")
    digest = hashlib.sha256(status)
    # Status includes index object IDs. Hash the actual pending bytes too,
    # including untracked files and files changed again after staging.
    for entry in status.split(b"\0"):
        if not entry:
            continue
        if entry.startswith(b"u "):
            raise ValueError("Resolve the Git conflicts before checking this checkout.")
        path = Path(os.fsdecode(entry[2:] if entry.startswith(b"? ") else entry.split(b" ", 8)[8]))
        if path.is_symlink():
            content = hashlib.sha256(os.fsencode(os.readlink(path)))
        elif path.is_file():
            with path.open("rb") as handle:
                content = hashlib.file_digest(handle, "sha256")
        elif not path.exists():
            content = hashlib.sha256(b"deleted")
        else:
            raise ValueError(f"Cannot verify pending contents of {path}")
        digest.update(content.digest())
    return {"commit": head, "clean": not status, "pending_sha256": digest.hexdigest()}


def select(metadata, paths, packages, affected):
    root = Path(metadata["workspace_root"])
    members = {Path(p["manifest_path"]).parent: p for p in metadata["packages"]
               if p["id"] in metadata["workspace_members"]}
    all_names = {p["name"] for p in members.values()}
    selected = set(packages)
    if selected - all_names:
        raise ValueError(f"Unknown workspace packages: {sorted(selected - all_names)}")
    outside = []
    for name in paths:
        if name in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "clippy.toml", "rustfmt.toml"} or name.startswith((".cargo/", "third_party/")):
            selected.update(all_names)
            continue
        owner = next((members[d]["name"] for d in (root / name).parents if d in members), None)
        if owner:
            selected.add(owner)
        elif name.startswith("crates/"):
            selected.update(all_names)  # A removed or relocated package.
        else:
            outside.append(name)
    if not selected:
        raise ValueError("No Rust workspace packages selected. Use -p PACKAGE or --base REV, or run scripts/gate.sh for other changes.")
    if affected:
        previous = set()
        while previous != selected:
            previous = selected.copy()
            for package in members.values():
                for dep in package["dependencies"]:
                    local = members.get(Path(dep["path"])) if dep.get("path") else None
                    if local and local["name"] in previous:
                        selected.add(package["name"])
    return sorted(selected), sorted(outside)


def passed_tests(log):
    # Some tests run the same executable in a child. Its libtest summary
    # precedes the parent summary. Count only the last one per Cargo target.
    total = 0
    current = 0
    with log.open(encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if line.startswith(("     Running ", "   Doc-tests ")):
                total += current
                current = 0
            elif match := re.match(r"^test result: (ok|FAILED)\. (\d+) passed;", line):
                current = int(match[2]) if match[1] == "ok" else 0
    return total + current


def check_summary(report):
    if "error" in report:
        return report["error"]
    step = report["steps"]["test"]
    count = step["passed"]
    timing = f' (cargo test took {step["seconds"]:.3f}s)' if report["mode"] == "fast" else ""
    return f"{count} {'test' if count == 1 else 'tests'} passed{timing}"


def add_fast_options(parser):
    group = parser.add_argument_group("fast iteration", "Target and feature options require --fast.")
    group.add_argument("--fast", action="store_true",
                       help="only run cargo test for one -p PACKAGE and --test FILTER")
    target = group.add_mutually_exclusive_group()
    target.add_argument("--lib", action="store_true", help="library unit tests only")
    target.add_argument("--bin", metavar="NAME", help="unit tests in one binary")
    target.add_argument("--integration", metavar="NAME", help="one integration test target")
    group.add_argument("--no-default-features", action="store_true")
    group.add_argument("--features", metavar="LIST", help="comma-separated Cargo features")


def fast_flags(args):
    if not args.fast:
        if (args.lib or args.bin is not None or args.integration is not None
                or args.no_default_features or args.features is not None):
            raise ValueError("Target and feature options require --fast.")
        return []
    if len(args.package) != 1 or not args.test or args.affected or args.changed:
        raise ValueError("--fast requires one -p PACKAGE and --test FILTER without --changed or --affected.")
    flags = []
    if args.no_default_features:
        flags.append("--no-default-features")
    if args.features is not None:
        if not args.features.strip() or args.features.startswith("-"):
            raise ValueError("Supply a nonempty Cargo feature list.")
        flags.extend(["--features", args.features])
    if args.lib:
        flags.append("--lib")
    for flag, name in [("--bin", args.bin), ("--test", args.integration)]:
        if name is not None:
            if not name.strip() or name.startswith("-") or any(c in name for c in "*?[]"):
                raise ValueError("Supply one literal Cargo target name.")
            flags.extend([flag, name])
    return flags


def run(args):
    start = workspace()
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"]))
    paths = set() if args.package else changed_paths(args.base or "HEAD")
    packages, outside = select(metadata, paths, args.package, args.affected)
    flags = [flag for package in packages for flag in ("-p", package)]
    cargo = ["--offline", "--locked", *flags]
    comments = [sys.executable, str(Path(__file__).with_name("rust_comments.py"))]
    if args.base:
        comments.extend(["--base", args.base])
    if args.package:
        for package in metadata["packages"]:
            if package["name"] in packages and package["id"] in metadata["workspace_members"]:
                folder = Path(package["manifest_path"]).parent.relative_to(metadata["workspace_root"])
                comments.extend(["--scope", str(folder)])
    commands = {
        "architecture": [sys.executable, str(Path(__file__).with_name("architecture.py"))],
        "fmt": ["cargo", "fmt", *flags, "--check"],
        "rust-comments": comments,
        "clippy": ["cargo", "clippy", *cargo, "--all-targets", "--all-features", "--", "-D", "warnings"],
        "test": ["cargo", "test", *cargo, *args.test_flags, "--no-fail-fast",
                 *(["--", args.test] if args.test else [])],
    }
    skipped = []
    if args.fast:
        skipped = [name for name in commands if name != "test"]
        commands = {"test": commands["test"]}
    report = {"source": start, "packages": packages, "outside_rust": outside,
              "mode": "fast" if args.fast else "focused", "skipped": skipped,
              "commands": commands, "steps": {}, "status": "plan"}
    if args.plan:
        return report
    Path("target").mkdir(exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix="checks-", dir="target"))
    report["report"] = str(directory / "report.json")
    env = dict(os.environ, CARGO_TERM_COLOR="never", CARGO_NET_OFFLINE="true",
               BRUHS_SERVER_URL="http://127.0.0.1:0", BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    report["status"] = "failed"
    if skipped:
        print("Fast test only. Skipping " + ", ".join(skipped) + ".", file=sys.stderr, flush=True)
    for name, command in commands.items():
        log = directory / f"{name}.log"
        print(f"{name}  {' '.join(packages)}  ({log})", file=sys.stderr, flush=True)
        before = time.monotonic()
        with log.open("wb") as handle:
            result = subprocess.run(command, env=env, stdout=handle, stderr=subprocess.STDOUT)
        step = {"seconds": round(time.monotonic() - before, 3), "exit": result.returncode, "log": str(log)}
        report["steps"][name] = step
        if result.returncode:
            report["error"] = f"{name} failed. See {log}"
            break
        if name == "test":
            step["passed"] = passed_tests(log)
            if not step["passed"]:
                report["error"] = "No passing Rust tests recorded. Check the package and test filter."
                break
    else:
        if workspace() != start:
            report["error"] = "Workspace changed during checks. Run again on the final files."
        else:
            report["status"] = "passed"
    Path(report["report"]).write_text(json.dumps(report, indent=2) + "\n")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("--changed", action="store_true", help="check changed crates only (default)")
    scope.add_argument("--affected", action="store_true", help="also check transitive workspace dependents")
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--base", help="compare the working tree against this commit (default HEAD)")
    source.add_argument("-p", "--package", action="append", default=[], help="choose a crate explicitly")
    parser.add_argument("--test", help="run tests matching a literal substring")
    add_fast_options(parser)
    parser.add_argument("--plan", action="store_true", help="print selection and commands without running checks")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        if args.test is not None and (not args.test.strip() or args.test.startswith("-")):
            raise ValueError("Provide a nonempty test name, without test-runner options.")
        args.test_flags = fast_flags(args)
        report = run(args)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        report = {"status": "failed", "error": str(error)}
    if args.json or args.plan:
        print(json.dumps(report, indent=2))
    else:
        if report.get("outside_rust"):
            print("Outside Rust checks:", ", ".join(report["outside_rust"]))
        print(check_summary(report))
        if "report" in report:
            print(report["report"])
    return int(report["status"] == "failed")


if __name__ == "__main__":
    sys.exit(main())
