"""Measure changed Rust lines in a workspace package with the pinned Rust LLVM tools."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from engineering_history import begin, record
from local_checks import changed_paths, git, passed_tests, workspace


def added_lines(diff):
    lines = set()
    for start, length in re.findall(rb"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", diff, re.M):
        lines.update(range(int(start), int(start) + int(length or 1)))
    return lines


def changes(revision, package):
    result = {}
    tracked = set(git("ls-tree", "--name-only", "-rz", revision, "--", str(package)).split(b"\0"))
    for name in sorted(changed_paths(revision)):
        path = Path(name)
        if path.suffix != ".rs" or not path.is_relative_to(package) or not path.is_file() or path.is_symlink():
            continue
        if os.fsencode(name) in tracked:
            lines = added_lines(git("--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv",
                                    "--no-renames", "-U0", revision, "--", name))
        else:
            lines = set(range(1, len(path.read_bytes().splitlines()) + 1))
        if lines:
            result[path.resolve()] = lines
    return result


def summarize(changed, lcov):
    counts = {file: {} for file in changed}
    current = None
    for line in lcov:
        if line.startswith("SF:"):
            current = Path(line[3:].rstrip("\r\n")).resolve()
        elif current in changed and line.startswith("DA:"):
            number, count, *_ = line[3:].split(",")
            number = int(number)
            if number in changed[current]:
                counts[current][number] = counts[current].get(number, 0) + int(count)
    files = {}
    for path, lines in changed.items():
        data = counts[path]
        files[str(path.relative_to(Path.cwd()))] = {
            "changed": len(lines), "measured": len(data), "covered": sum(n > 0 for n in data.values()),
            "missed": sorted(line for line, n in data.items() if n == 0),
            "unmapped": sorted(lines - data.keys()),
        }
    return files


def run(args, folder, summary):
    source = summary["source"]
    base = git("rev-parse", "--verify", "--end-of-options", args.base + "^{commit}").decode().strip()
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"]))
    members = {p["name"]: p for p in metadata["packages"]
               if p["id"] in metadata["workspace_members"]}
    if args.package not in members:
        raise ValueError("Choose a Rust workspace package")
    member = members[args.package]
    package = Path(member["manifest_path"]).parent.relative_to(Path.cwd())
    kinds = {kind for target in member["targets"] for kind in target["kind"]}
    targets = [flag for kind, flag in [("lib", "--lib"), ("bin", "--bins")] if kind in kinds]
    if not targets:
        raise ValueError("No supported library or binary targets")
    changed = changes(base, package)
    if not changed:
        raise ValueError("No added or edited Rust lines in this package")
    libdir = Path(subprocess.check_output(["rustc", "--print", "target-libdir"], text=True).strip())
    llvm = libdir.parent / "bin"
    if not (llvm / "llvm-cov").exists():
        raise ValueError("Install matching tools with rustup component add llvm-tools-preview")
    Path("target").mkdir(exist_ok=True)
    directory = Path(tempfile.mkdtemp(dir="target", prefix="coverage-")).resolve()
    from target_budget import prune_runs
    prune_runs(Path("target"), ("coverage-",), keep=5, active={directory.name})
    print(directory, flush=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(Path("target/coverage-build").resolve()),
               RUSTFLAGS="-C instrument-coverage", CARGO_PROFILE_TEST_DEBUG="0",
               LLVM_PROFILE_FILE=os.devnull, CARGO_NET_OFFLINE="true",
               BRUHS_SERVER_URL="http://127.0.0.1:0", BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    env.setdefault("CARGO_INCREMENTAL", "0")
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    # The crash fixtures deliberately SIGKILL children before normal profile flush.
    # Darwin continuous mode maps counters to disk and requires page-aligned sections.
    continuous = sys.platform == "darwin"
    if continuous:
        page = hex(os.sysconf("SC_PAGE_SIZE"))
        layout = ",".join(f"-sectalign,__DATA,__llvm_prf_{kind},{page}"
                          for kind in ("cnts", "bits", "data"))
        env["RUSTFLAGS"] += f" -C link-arg=-Wl,{layout}"
    command = ["cargo", "test", "--offline", "--locked", "-p", args.package, *targets]
    build = subprocess.check_output([*command, "--no-run", "--message-format=json-render-diagnostics"],
                                    env=env, text=True)
    binaries = [m["executable"] for m in map(json.loads, build.splitlines())
                if m["reason"] == "compiler-artifact" and m["profile"]["test"] and m["executable"]]
    if not binaries:
        raise ValueError("Cargo produced no unit test executables")
    # Run through Cargo to preserve per-package variables, runner and library paths.
    env["LLVM_PROFILE_FILE"] = str(directory / ("%m-%p%c.profraw" if continuous else "%m-%p.profraw"))
    log = directory / "tests.log"
    with log.open("wb") as output:
        subprocess.run([*command, *(["--", args.test] if args.test else [])], check=True,
                       env=env, stdout=output, stderr=subprocess.STDOUT)
    tests = passed_tests(log)
    if not tests:
        raise ValueError("No passing tests recorded")
    if args.also_ignored:
        extra_log = directory / "ignored.log"
        with extra_log.open("wb") as output:
            subprocess.run([*command, "--", "--ignored", "--exact", args.also_ignored],
                           check=True, env=env, stdout=output, stderr=subprocess.STDOUT)
        if passed_tests(extra_log) != 1 or "LLVM Profile Error:" in extra_log.read_text(errors="replace"):
            raise ValueError(f"Expected one passing ignored test with a usable profile. See {extra_log}")
        tests += 1
    if "LLVM Profile Error:" in log.read_text(errors="replace"):
        raise ValueError(f"Profile collection failed. See {log}")
    profiles = list(directory.glob("*.profraw"))
    if args.workbench:
        build = subprocess.check_output(
            ["cargo", "build", "--offline", "--locked", "-p", "bruhs-server",
             "--message-format=json-render-diagnostics"],
            env=dict(env, CARGO_PROFILE_DEV_DEBUG="0", LLVM_PROFILE_FILE=os.devnull), text=True)
        servers = [m["executable"] for m in map(json.loads, build.splitlines())
                   if m["reason"] == "compiler-artifact" and m["target"]["name"] == "bruhs-server"
                   and m["executable"]]
        if len(servers) != 1:
            raise ValueError("Could not identify the instrumented server")
        fixture = directory / "review"
        subprocess.run([sys.executable, "-m", "bench.workbench.verification_review",
                        "--server", servers[0], "--output", fixture, "--coverage",
                        "--discard-successful-binary"], check=True)
        extra = list(fixture.glob("*.profraw"))
        if not extra or "LLVM Profile Error:" in (fixture / "server.log").read_text(errors="replace"):
            raise ValueError("Workbench fixture did not produce usable coverage")
        binaries.extend(servers)
        profiles.extend(extra)
    profile = directory / "merged.profdata"
    subprocess.run([llvm / "llvm-profdata", "merge", "-sparse", *profiles,
                    "-o", profile], check=True)
    with (directory / "lines.lcov").open("w+") as output:
        subprocess.run([llvm / "llvm-cov", "export", "-format=lcov", "-skip-functions",
                        f"-instr-profile={profile}", binaries[0],
                        *(arg for binary in binaries[1:] for arg in ("-object", binary))],
                       stdout=output, check=True)
        output.seek(0)
        files = summarize(changed, output)
    totals = {key: sum(f[key] for f in files.values()) for key in ("changed", "covered", "measured")}
    if workspace() != source:
        raise ValueError("Workspace changed while measuring coverage")
    report = dict(source=source, base=base, package=args.package, test=args.test,
                  tests=tests, workbench=args.workbench, also_ignored=args.also_ignored, files=files, **totals)
    (directory / "report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(totals))
    if not totals["measured"]:
        raise ValueError("No changed lines mapped to the instrumented binaries")
    failed = args.require_covered and totals["covered"] < totals["measured"]
    summary.update(report, evidence=str(directory))
    misses = [f"{file}:{number}" for file, data in files.items() for number in data["missed"]]
    record(folder, summary, "failed" if failed else "measured",
           f"{args.package} · {totals['covered']}/{totals['measured']} measured lines covered · "
           f"{totals['changed'] - totals['measured']} unmapped" +
           (" · missed " + ", ".join(misses[:10]) if misses else ""))
    return int(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-p", "--package", required=True)
    parser.add_argument("--base", default="HEAD")
    parser.add_argument("--test")
    parser.add_argument("--also-ignored", metavar="EXACT", help="also run one explicitly selected ignored test")
    parser.add_argument("--workbench", action="store_true", help="include the real server review fixture on macOS")
    parser.add_argument("--require-covered", action="store_true", help="fail for uncovered measured lines")
    args = parser.parse_args()
    if args.also_ignored is not None and (not args.also_ignored.strip() or args.also_ignored.startswith("-")):
        parser.error("Supply an exact ignored test name")
    if args.workbench and (sys.platform != "darwin" or args.package not in ("bruhs-server", "bruhs-core")):
        parser.error("--workbench needs bruhs-server or bruhs-core and Darwin continuous profiles")
    if args.test is not None and (not args.test.strip() or args.test.startswith("-")):
        parser.error("Supply a nonempty test substring")
    folder, summary = begin("coverage")
    try:
        sys.exit(run(args, folder, summary))
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        record(folder, summary, "invalid", f"{args.package} · {error}")
        sys.exit(1)
