"""Record local gate runs. Only a complete full run on clean, unchanged sources qualifies for release."""

import argparse
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

import engineering_flakes as flakes
import engineering_history
from local_checks import passed_tests, workspace


GATE = Path("target/gate")
COMMON = "architecture hakari fmt rust-comments clippy clippy-peel test feature-tests wasm-check node-install site-test site-types crate-node-tests mobile mobile-targets bench-check bench-integrity script-tests bench-extra".split()
EXTRA = "shellcheck actionlint regressions inventory perf-models perf-peel bench-projects workbench-flow desktop-release rustdoc deny npm-audit".split()


def write(path, content):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as file:
        file.write(content + "\n")
    os.replace(file.name, path)


def toolchain():
    return {tool: subprocess.check_output([tool, "--version"], text=True).strip()
            for tool in ("rustc", "cargo", "node", "npm")}


def begin(directory, mode):
    # Point at this run immediately. An interrupted or superseded full gate
    # must never leave a previous successful run eligible for publication.
    write(GATE / f"latest-{mode}", directory.name)
    report = {"mode": mode, "status": "running", "source": workspace(), "tools": toolchain()}
    write(directory / "report.json", json.dumps(report, indent=2))


def finish(directory):
    path = directory / "report.json"
    report = json.loads(path.read_text())
    steps = []
    for line in (directory / "steps").read_text().splitlines():
        name, code, duration = line.split()
        steps.append({"name": name, "exit": int(code), "seconds": int(duration)})
    expected = COMMON + (EXTRA if report["mode"] == "full" else [])
    tests = passed_tests(directory / "test.log")
    skipped = [line for line in (directory / "mobile-targets.log").read_text().splitlines()
               if line.startswith("Skipping ")]
    for check in ("perf-models", "perf-peel"):
        log = directory / f"{check}.log"
        if log.exists():
            skipped.extend(f"{check} {line}" for line in log.read_text(errors="replace").splitlines()
                           if line.startswith(("skipped ", "noisy ")))
    errors = []
    if [step["name"] for step in steps] != expected:
        errors.append("Incomplete gate step list. Check scripts/gate.sh against gate_evidence.py.")
    if any(step["exit"] for step in steps):
        errors.append("One or more steps failed.")
    if not tests:
        errors.append("No passing Rust tests recorded.")
    unchanged = workspace() == report["source"] and toolchain() == report["tools"]
    if not unchanged:
        errors.append("Source or toolchain changed during the gate. Run it again.")
    variants = directory / "feature-tests.log"
    feature_count = passed_tests(variants) if variants.exists() else 0
    tests += feature_count
    report.update(status="failed" if errors else "passed", steps=steps, tests_passed=tests,
                  feature_tests_passed=feature_count,
                  optional_skips=skipped, errors=errors)
    write(path, json.dumps(report, indent=2))
    # The ledger is a convenience. Release verification reads the original gate evidence.
    try:
        folder, entry = engineering_history.begin("gate")
        entry.update(source=report["source"], evidence=str(path), mode=report["mode"])
        failed = [step["name"] for step in steps if step["exit"]]
        summary = f"{report['mode']} · {tests} passing Rust tests · {len(steps)} steps"
        if failed or errors or skipped:
            summary += " · " + " ".join(failed + errors + skipped)
        if unchanged:
            for step in steps:
                if step["name"] == "test":
                    log = directory / "test.log"
                    state, cases = flakes.parse(log.read_text(errors="replace"), step["exit"])
                    entry["test_outcome"] = state
                    flakes.observe(folder, entry, ["cargo", "test", "--workspace"], log, cases)
            _, summary = flakes.review(entry, report["status"], summary)
        engineering_history.record(folder, entry, report["status"], summary)
    except (OSError, sqlite3.Error, ValueError, subprocess.SubprocessError) as error:
        print(f"Local history unavailable ({error})", file=sys.stderr)
    if errors:
        raise ValueError(" ".join(errors))


def verify(report, source, tools):
    if report["mode"] != "full" or report["status"] != "passed":
        raise ValueError("No complete successful full gate for this release.")
    steps = report["steps"]
    if ([step["name"] for step in steps] != COMMON + EXTRA
            or any(step["exit"] != 0 for step in steps) or report["tests_passed"] <= 0):
        raise ValueError("No complete successful full gate for this release.")
    if not source["clean"] or report["source"] != source:
        raise ValueError("The release needs a full gate run on this clean commit.")
    if report["tools"] != tools:
        raise ValueError("The release toolchain differs from the tested toolchain.")


def verify_release():
    name = (GATE / "latest-full").read_text().strip()
    if not name.startswith("run.") or Path(name).name != name:
        raise ValueError("Invalid full gate directory.")
    report = json.loads((GATE / name / "report.json").read_text())
    verify(report, workspace(), toolchain())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    start = commands.add_parser("begin")
    start.add_argument("directory", type=Path)
    start.add_argument("mode", choices=["quick", "full"])
    commands.add_parser("finish").add_argument("directory", type=Path)
    commands.add_parser("verify")
    args = parser.parse_args()
    try:
        if args.action == "begin":
            begin(args.directory, args.mode)
        elif args.action == "finish":
            finish(args.directory)
        else:
            verify_release()
    except (KeyError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(f"Gate evidence unavailable ({error}). Run scripts/gate.sh on the final checkout.")
