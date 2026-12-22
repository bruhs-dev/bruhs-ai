"""Run focused, offline Rust checks and record the source identity they tested."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys


def git(*args, cwd=None):
    return subprocess.check_output(["git", *args], cwd=cwd)


def changed_paths(base):
    revision = git("rev-parse", "--verify", "--end-of-options", base + "^{commit}").strip().decode()
    changed = git("diff", "--name-only", "--no-renames", "-z", revision, "--")
    new = git("ls-files", "--others", "--exclude-standard", "-z")
    return {os.fsdecode(name) for name in (changed + new).split(b"\0") if name}


def workspace(root=Path(".")):
    head = git("rev-parse", "HEAD", cwd=root).decode().strip()
    status = git("status", "--porcelain=v2", "--no-renames", "-z", "--untracked-files=all", cwd=root)
    digest = hashlib.sha256(status)
    # Status includes index object IDs. Hash the actual pending bytes too,
    # including untracked files and files changed again after staging.
    for entry in status.split(b"\0"):
        if not entry:
            continue
        if entry.startswith(b"u "):
            raise ValueError("Resolve the Git conflicts before checking this checkout.")
        path = root / Path(os.fsdecode(entry[2:] if entry.startswith(b"? ") else entry.split(b" ", 8)[8]))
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
        if name in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "clippy.toml", "rustfmt.toml",
                    "scripts/local_checks.py", "scripts/check_coordinator.py", "scripts/feature_tests.py",
                    "scripts/target_budget.py", "scripts/check_linker/cc"} or name.startswith((".cargo/", "third_party/")):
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
    count = report["tests_passed"]
    timing = f' (cargo test took {step["seconds"]:.3f}s)' if report["mode"] == "fast" else ""
    note = "Snapshot only. Checkout changed. " if report.get("checkout_changed") else ""
    return note + f"{count} {'test' if count == 1 else 'tests'} passed{timing}"


def add_fast_options(parser):
    coordination = parser.add_argument_group("concurrent checks")
    coordination.add_argument("--snapshot", action="store_true", help="check a private copy of Git-visible inputs")
    coordination.add_argument("--isolated", action="store_true", help="use the bounded secondary build directory")
    coordination.add_argument("--time-links", action="store_true", help="measure links using cc on Unix")
    group = parser.add_argument_group("fast iteration", "Target and feature options require --fast.")
    group.add_argument("--fast", action="store_true",
                       help="only run cargo test for one -p PACKAGE and --test FILTER")
    add_test_options(group)


def add_test_options(group):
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
    return test_flags(args)


def test_flags(args):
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
    for attempt in range(3):
        result = run_once(args)
        if not result.get("replan") or attempt == 2:
            return result
        print("Checkout changed before checks started. Replanning.", file=sys.stderr, flush=True)


def run_once(args):
    from feature_tests import commands as feature_commands

    start = workspace()
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"]))
    base = args.base
    if base:
        base = git("rev-parse", "--verify", "--end-of-options", base + "^{commit}").decode().strip()
    paths = set() if args.package else changed_paths(base or "HEAD")
    packages, outside = select(metadata, paths, args.package, args.affected)
    flags = [flag for package in packages for flag in ("-p", package)]
    cargo = ["--offline", "--locked", *flags]
    comments = [sys.executable, str(Path(__file__).with_name("rust_comments.py"))]
    if base:
        comments.extend(["--base", base])
    scopes = []
    if args.package:
        for package in metadata["packages"]:
            if package["name"] in packages and package["id"] in metadata["workspace_members"]:
                folder = Path(package["manifest_path"]).parent.relative_to(metadata["workspace_root"])
                scopes.append(folder)
                comments.extend(["--scope", str(folder)])
    commands = {
        "architecture": [sys.executable, str(Path(__file__).with_name("architecture.py"))],
        "fmt": ["cargo", "fmt", *flags, "--check"],
        "rust-comments": comments,
        "clippy": ["cargo", "clippy", *cargo, "--all-targets", "--all-features", "--", "-D", "warnings"],
        "test": ["cargo", "test", *cargo, *args.test_flags, "--no-fail-fast",
                 *(["--", args.test] if args.test else [])],
    }
    feature_packages = packages
    if not args.package and not args.affected:
        feature_packages, _ = select(metadata, paths, [], True)
    commands.update(feature_commands(metadata, feature_packages, args.test))
    skipped = []
    if args.fast:
        skipped = [name for name in commands if name != "test"]
        commands = {"test": commands["test"]}
    report = {"source": start, "packages": packages, "outside_rust": outside,
              "mode": "fast" if args.fast else "focused", "skipped": skipped,
              "commands": commands, "steps": {}, "status": "plan"}
    report.update(snapshot=args.snapshot, isolated=args.isolated or args.snapshot,
                  time_links=args.time_links, cache_gib=int(os.environ.get("BRUHS_CHECK_CACHE_GIB", "16")))
    if report["cache_gib"] < 1:
        raise ValueError("BRUHS_CHECK_CACHE_GIB must be a positive integer")
    if args.plan:
        return report

    from check_coordinator import SourceChanged, build_slot, coordinate, snapshot

    env = dict(os.environ, CARGO_TERM_COLOR="never", CARGO_NET_OFFLINE="true",
               BRUHS_SERVER_URL="http://127.0.0.1:0", BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    env.setdefault("CARGO_INCREMENTAL", "0")
    pending = {path for path in changed_paths("HEAD")
               if not scopes or any(Path(path).is_relative_to(scope) for scope in scopes)}
    with coordinate(report, env, pending) as (directory, result):
        if directory is None:
            if result.get("replan"):
                return result
            if not args.snapshot and workspace() != start:
                raise ValueError("Workspace changed while waiting. Run again on the final files.")
            if args.snapshot:
                result["checkout_changed"] = workspace() != start
            return result
        report["status"] = "failed"
        try:
            with snapshot(args.snapshot, start, workspace) as root, build_slot(report, env):
                if workspace(root) != start:
                    raise SourceChanged("Workspace changed while queued. Run again on the final files.")
                execute(report, directory, root, env, args.test)
                if workspace(root) != start:
                    raise ValueError("Workspace changed during checks. Run again on the final files.")
            if args.snapshot:
                report["checkout_changed"] = workspace() != start
            report["status"] = "passed"
        except (OSError, ValueError, subprocess.CalledProcessError) as error:
            if isinstance(error, SourceChanged):
                report["replan"] = True
            report["error"] = str(error)
        path = Path(report["report"])
        stage = path.with_suffix(".tmp")
        stage.write_text(json.dumps(report, indent=2) + "\n")
        stage.replace(path)
        return report


def execute(report, directory, root, env, test_filter):
    from check_coordinator import run_step

    if report["skipped"]:
        print("Fast test only. Skipping " + ", ".join(report["skipped"]) + ".", file=sys.stderr, flush=True)
    for name, command in report["commands"].items():
        log = directory / f"{name}.log"
        packages = [command[command.index("-p") + 1]] if name.startswith("test-") else report["packages"]
        print(f"{name}  {' '.join(packages)}  ({log})", file=sys.stderr, flush=True)
        if report["snapshot"] and name in ("architecture", "rust-comments"):
            script = root / "scripts" / Path(command[1]).name
            if script.is_file():
                command = [command[0], str(script), *command[2:]]
        test = name == "test" or name.startswith("test-")
        step = run_step(command, env, root, log, report["time_links"] and test)
        report["steps"][name] = step
        if test:
            step["passed"] = passed_tests(log)
            report["tests_passed"] = report.get("tests_passed", 0) + step["passed"]
        if step["exit"]:
            raise ValueError(f"{name} failed. See {log}")
        if test and not step["passed"] and not test_filter:
            raise ValueError(f"No passing Rust tests recorded for {name}. See {log}")
    if not report.get("tests_passed"):
        raise ValueError("No passing Rust tests recorded. Check the package and test filter.")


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
