"""Local engineering diagnostics for a trusted Bruhs checkout. Run from the repository root."""

import argparse
from collections import Counter
from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

import check_coordinator
import engineering_flakes as flakes
from changed_coverage import changes
from engineering_history import ROOT, begin, previous, record
from local_checks import (add_fast_options, add_test_options, check_summary, fast_flags, git,
                          passed_tests, run as focused, test_flags, workspace)
from rust_campaign import edits
from rust_regressions import snapshot


def members():
    data = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--offline", "--locked", "--format-version", "1"]))
    return {p["name"]: p for p in data["packages"] if p["id"] in data["workspace_members"]}


def failures(log):
    return sorted(set(re.findall(r"^test (\S+) (?:- should panic )?\.\.\. FAILED$",
                                 log.read_text(errors="replace"), re.M)))


def run_test(folder, label, package, *, name=None, root=None, substring=None, flags=(), timeout=900,
             isolate=False, report=None):
    packages = [package] if isinstance(package, str) else package
    command = ["cargo", "test", "--offline", "--locked"]
    if not packages:
        command.append("--workspace")
    for selected in packages:
        command += ["-p", selected]
    command += [*flags, "--no-fail-fast", "--", "--format", "pretty"]
    if name:
        command += ["--exact", name]
    if substring:
        command.append(substring)
    env = dict(os.environ, CARGO_TERM_COLOR="never", CARGO_NET_OFFLINE="true",
               BRUHS_SERVER_URL="http://127.0.0.1:0", BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    env.setdefault("CARGO_INCREMENTAL", "0")
    if root:
        env.update(CARGO_TARGET_DIR=str(Path("target/regression-build").resolve()),
                   CARGO_PROFILE_TEST_DEBUG="0")
    log = folder / f"{label}.log"
    result = dict(outcome="invalid", exit=None, tests=0, failures=[], log=str(log), command=command)
    with ExitStack() as stack, log.open("wb") as out:
        if isolate:
            check_coordinator.ROOT.mkdir(parents=True, exist_ok=True)
            root = stack.enter_context(check_coordinator.snapshot(True, report["source"], workspace))
            (root / "target").mkdir(exist_ok=True)
            temp = stack.enter_context(tempfile.TemporaryDirectory())
            env.update(TMPDIR=temp, TMP=temp, TEMP=temp, RUST_TEST_THREADS="1",
                       CARGO_TARGET_DIR=str(Path(env.get("CARGO_TARGET_DIR", "target")).resolve()))
        try:
            with subprocess.Popen(command, env=env, cwd=root, stdout=out, stderr=subprocess.STDOUT,
                                  start_new_session=True) as proc:
                try:
                    result["exit"] = proc.wait(timeout=timeout)
                except (subprocess.TimeoutExpired, KeyboardInterrupt) as error:
                    if os.name == "posix":
                        os.killpg(proc.pid, signal.SIGKILL)
                    else:
                        proc.kill()
                    if isinstance(error, KeyboardInterrupt):
                        raise
                    return dict(result, reason="timeout")
        except OSError as error:
            return dict(result, reason="infrastructure", error=str(error))
        if isolate and workspace(root) != report["source"]:
            return dict(result, reason="source_changed")
    failed = failures(log)
    count = passed_tests(log)
    text = log.read_text(errors="replace")
    result.update(tests=count, failures=failed)
    if name:
        state, cases = flakes.parse(text, result["exit"], name)
        if not cases:
            return dict(result, reason=state)
        if report is not None:
            flakes.observe(folder, report, command, log, cases)
        return dict(result, outcome=state, binary=cases[0][0])
    if result["exit"] == 0 and count and not failed:
        result["outcome"] = "passed"
    elif (result["exit"] == 101 and failed and "test result: FAILED." in text
          and not re.search(r"^error(?:\[|: could not compile)", text, re.M)):
        result["outcome"] = "failed"
    return result


def classify(outcomes):
    states = set(outcomes)
    if not states or not states <= {"passed", "failed"}:
        return "invalid"
    return "flaky" if len(states) > 1 else next(iter(states))


def repeat(args, folder, report):
    results = report["runs"] = []
    flags = getattr(args, "test_flags", [])
    report.update(package=args.package, test=args.test, flags=flags,
                  timeout=getattr(args, "timeout", 900), isolated=getattr(args, "isolated", False))
    for n in range(args.runs):
        result = run_test(folder, n, args.package, name=args.test, flags=flags,
                          timeout=report["timeout"], isolate=report["isolated"], report=report)
        results.append(result)
        if workspace() != report["source"]:
            return "stale", "Checkout changed between attempts. Repeat on the final source."
        if result["outcome"] == "invalid":
            break
    if len({item["binary"] for item in results if "binary" in item}) > 1:
        return "invalid", "The matching binary changed between attempts. Select one test target."
    outcomes = [item["outcome"] for item in results]
    details = dict(Counter(item.get("reason", item["outcome"]) for item in results))
    scope = args.package if isinstance(args.package, str) else ", ".join(args.package)
    return classify(outcomes), f"{scope or 'workspace'} · {args.test} · {details}"


def mutation_sites(package, revision):
    files = changes(revision, package / "src")
    for absolute in sorted(files):
        path = absolute.relative_to(Path.cwd())
        if "tests" in path.parts or path.stem.endswith("tests") or path.stem.startswith("test_"):
            continue
        # Stop before inline test modules. Never reward a broken assertion.
        production = re.split(r"(?m)^\s*#\[cfg\(test\)\]", path.read_text(), maxsplit=1)[0]
        for number, replacement in edits(production):
            if number in files[absolute]:
                yield path, number, replacement


def mutate(args, folder, report):
    revision = git("rev-parse", "--verify", "--end-of-options", args.base + "^{commit}").decode().strip()
    package = Path(members()[args.package]["manifest_path"]).parent.relative_to(Path.cwd())
    sites = list(mutation_sites(package, revision))
    if not sites:
        raise ValueError("No supported operators on changed production lines")
    results = report["mutations"] = []
    report.update(package=args.package, base=revision, available=len(sites), test=args.test)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        snapshot(root)
        baseline = report["baseline"] = run_test(folder, "baseline", args.package, root=root,
                                                  substring=args.test)
        if baseline["outcome"] != "passed":
            return "invalid", "A passing baseline is required"
        for i, (path, number, replacement) in enumerate(sites[:args.limit]):
            target = root / path
            original = target.read_text()
            lines = original.splitlines(keepends=True)
            old, lines[number - 1] = lines[number - 1], replacement
            try:
                target.write_text("".join(lines))
                result = run_test(folder, i, args.package, root=root, substring=args.test)
            finally:
                target.write_text(original)
            state = {"passed": "survived", "failed": "caught", "invalid": "invalid"}[result["outcome"]]
            result.update(file=str(path), line=number, before=old.strip(), after=replacement.strip(), state=state)
            results.append(result)
            print(path, number, state, flush=True)
    counts = Counter(r["state"] for r in results)
    detail = [f"{r['file']}:{r['line']}" for r in results if r["state"] != "caught"]
    return ("passed" if not detail else "failed",
            f"{args.package} · {len(results)}/{len(sites)} sites · {dict(counts)} " + " ".join(detail))


# Direct dependencies that enable features or serve code compiled via #[path].
INDIRECT = {
    ("bruhs-backup", "aes"): "zeroize round keys on drop",
    ("bruhs-server", "async-channel"): "desktop server_client.rs in server tests",
}


def dependencies(args, folder, report):
    findings = report["packages"] = {}
    for name, member in members().items():
        root = Path(member["manifest_path"]).parent
        # Hints only. Macros, generated code and linker-only crates need manual review.
        tokens = set()
        for source in root.rglob("*.rs"):
            if "target" not in source.relative_to(root).parts and not source.is_symlink():
                tokens.update(re.findall(r"\b\w+\b", source.read_text()))
        deps = member["dependencies"]
        unused = sorted({d["name"] for d in deps if (name, d["name"]) not in INDIRECT
                         and (d["rename"] or d["name"]).replace("-", "_") not in tokens})
        findings[name] = {"no_source_reference": unused,
                          "requested_features": [{"name": d["name"], "default": d["uses_default_features"],
                                                  "indirect": INDIRECT.get((name, d["name"])),
                                                  "features": d["features"], "kind": d["kind"],
                                                  "target": d["target"]} for d in deps]}
    tree = subprocess.check_output(["cargo", "tree", "--locked", "--offline", "--workspace",
                                    "--duplicates", "--depth", "0"], text=True)
    report["duplicate_versions"] = tree.splitlines()
    hints = [name + " → " + ", ".join(data["no_source_reference"])
             for name, data in findings.items() if data["no_source_reference"]]
    return "measured", f"{len(findings)} crates scanned. " + (
        "Review possible unused dependencies. " + " · ".join(hints) if hints else "No unused dependency hints.")


def priority(packages):
    seen = set()
    for run in previous("check"):
        if run["status"] not in ("passed", "failed", "flaky"):
            continue
        for package, name in run.get("failed_tests", []):
            if package in packages and (package, name) not in seen:
                seen.add((package, name))
                yield package, name
        if run["status"] == "passed" and not run.get("filter") and set(packages) <= set(run["packages"]):
            break


def check(args, folder, report):
    selection = argparse.Namespace(**vars(args), plan=True)
    report.update(filter=args.test, prioritized=[], failed_tests=[])
    if not args.test and not args.snapshot:
        packages = focused(selection)["packages"]
        for package, name in list(priority(packages))[:5]:
            attempt = run_test(folder, len(report["prioritized"]), package, name=name, report=report)
            report["prioritized"].append(attempt)
    # The full selected scope is always run, even if a prioritized test has gone away.
    selection.plan = False
    result = report["checks"] = focused(selection)
    if args.snapshot:
        report["source"] = result["source"]
    packages = report["packages"] = result["packages"]
    test = result["steps"].get("test", {})
    failed = failures(Path(test["log"])) if test else []
    for label, step in result["steps"].items():
        if label == "test" or label.startswith("test-"):
            log = Path(step["log"])
            state, cases = flakes.parse(log.read_text(errors="replace"), step["exit"])
            step["outcome"] = state
            flakes.observe(folder, report, result["commands"][label], log, cases)
    # Priority reruns use the default package features and targets.
    if len(packages) == 1 and not args.fast:
        report["failed_tests"] = [(packages[0], name) for name in failed]
    if result["status"] == "failed" and not failed:
        states = {step.get("outcome") for step in result["steps"].values()}
        if "infrastructure" in states or ("zero_matches" in states and not result.get("tests_passed")
                                           and "failed" not in states):
            reason = "infrastructure" if "infrastructure" in states else "zero_matches"
            return "invalid", f"{reason} · {check_summary(result)}"
    if failed:
        message = ", ".join(failed[:6])
    else:
        message = check_summary(result)
    if result["status"] == "passed" and any(item["outcome"] == "failed" for item in report["prioritized"]):
        return "failed", "A prioritized test failed before the selected suite passed"
    prefix = "Snapshot · " if args.snapshot else ""
    if args.fast:
        prefix += "Fast test only · "
    return result["status"], prefix + ", ".join(packages) + " · " + message


def deep(args, folder, report):
    steps = report["steps"] = {}
    env = dict(os.environ, PROPTEST_CASES="4096", CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never")
    env.setdefault("CARGO_INCREMENTAL", "0")
    cargo = ["test", "--offline", "--locked"]
    models = ["-p", "bruhs-models", "--lib", "--"]
    for name, command in [
        ("properties", ["cargo", *cargo, *models, "wav_fuzz_truncation", "review_wire_snapshot"]),
        ("loom", ["cargo", *cargo, "--manifest-path", "tools/stream-loom/Cargo.toml"]),
        ("miri", ["cargo", "+nightly", "miri", *cargo, *models, "serialized_record_queries_keep",
                  "malformed_stream_reports_one_error"]),
    ]:
        log = folder / f"{name}.log"
        with log.open("wb") as out:
            result = subprocess.run(command, stdout=out, stderr=subprocess.STDOUT, timeout=900, env=env)
        count = passed_tests(log)
        ok = result.returncode == 0 and count == (1 if name == "loom" else 2)
        steps[name] = dict(command=command, passed=ok, tests=count, exit=result.returncode, log=str(log))
    failed = [name for name, step in steps.items() if not step["passed"]]
    if failed:
        return "failed", "Check logs for " + ", ".join(failed)
    return "passed", "4,096 WAV property cases · review snapshot · Loom · two Miri tests"


def copy_files(source, destination, names):
    destination.mkdir(mode=0o700)
    fingerprint = hashlib.sha256()
    for name in sorted(names):
        path = source / name
        if (name.is_absolute() or ".." in name.parts or ".git" in name.parts
                or path.resolve() != source.resolve() / name or not path.is_file()):
            raise ValueError(f"Unsupported checkpoint path {name}")
        dest = destination / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(path, dest)
        fingerprint.update(os.fsencode(name) + b"\0" + str(dest.stat().st_mode).encode() + b"\0")
        with dest.open("rb") as content:
            fingerprint.update(hashlib.file_digest(content, "sha256").digest())
    return fingerprint.hexdigest()


def checkpoint(args, folder, report):
    names = [Path(os.fsdecode(name)) for name in git("ls-files", "--cached", "--others",
            "--exclude-standard", "--deduplicate", "-z").split(b"\0") if name and os.path.lexists(name)]
    report["digest"] = copy_files(Path.cwd(), folder / "files", names)
    report["files"] = [str(n) for n in names]
    return "passed", f"{len(names)} Git-visible files · recover with python3 scripts/engineering.py restore {folder.name}"


def restore(args, folder, report):
    source = ROOT / args.checkpoint
    if not re.fullmatch(r"checkpoint-[\w-]+", args.checkpoint) or source.resolve() != ROOT.resolve() / source.name:
        raise ValueError("Supply a local checkpoint ID")
    saved = json.loads((source / "report.json").read_text())
    if saved["kind"] != "checkpoint" or saved["status"] != "passed" or (source / "files").is_symlink():
        raise ValueError("Checkpoint incomplete")
    report["checkpoint"] = args.checkpoint
    stage = folder / "partial"
    report["digest"] = copy_files(source / "files", stage, [Path(n) for n in saved["files"]])
    if report["digest"] != saved["digest"]:
        raise ValueError("Checkpoint contents changed")
    stage.rename(folder / "files")
    return "passed", f"Verified recovery copy at {folder}/files · original checkout untouched"


def once(args):
    folder, report = begin(args.action)
    try:
        status, summary = args.run(args, folder, report)
        replay = args.action == "prove" and args.fixed
        if not replay and not report.get("checks", {}).get("snapshot") and report["source"] != workspace():
            status, summary = "stale", "Checkout changed during the run. Repeat on the final source."
    except (OSError, KeyError, ValueError, subprocess.SubprocessError) as error:
        status, summary = ("inconclusive" if args.action == "prove" else "invalid"), str(error)
    status, summary = flakes.review(report, status, summary)
    record(folder, report, status, summary)
    return int(status not in ("passed", "measured", "baseline"))


def main():
    import regression_proof

    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    proof = commands.add_parser("prove", description=regression_proof.prove.__doc__)
    regression_proof.configure(proof)
    proof.set_defaults(run=regression_proof.prove)
    for name, run in [("check", check), ("repeat", repeat), ("mutate", mutate),
                      ("dependencies", dependencies), ("deep", deep),
                      ("checkpoint", checkpoint), ("restore", restore)]:
        cmd = commands.add_parser(name, description=run.__doc__)
        cmd.set_defaults(run=run)
        if name == "restore":
            cmd.add_argument("checkpoint")
        if name == "check":
            source = cmd.add_mutually_exclusive_group()
            source.add_argument("-p", "--package", action="append", default=[])
            source.add_argument("--base")
            cmd.add_argument("--affected", action="store_true")
            cmd.set_defaults(changed=False)
            add_fast_options(cmd)
            cmd.add_argument("--watch", action="store_true", help="check after Git-visible edits settle")
        if name == "mutate":
            cmd.add_argument("-p", "--package", required=True)
        if name in ("check", "repeat", "mutate"):
            cmd.add_argument("--test", required=name == "repeat")
        if name == "repeat":
            scope = cmd.add_mutually_exclusive_group(required=True)
            scope.add_argument("-p", "--package", action="append", default=[])
            scope.add_argument("--workspace", action="store_true")
            cmd.add_argument("--runs", type=int, default=10)
            cmd.add_argument("--timeout", type=int, default=900, help="seconds per Cargo invocation")
            cmd.add_argument("--isolated", action="store_true", help="fresh checkout and temporary files per attempt")
            add_test_options(cmd)
        if name == "mutate":
            cmd.add_argument("--limit", type=int, default=10)
            cmd.add_argument("--base", default="HEAD")
    args = parser.parse_args()
    if args.action == "repeat":
        if set(args.package) - members().keys() or args.timeout <= 0:
            parser.error("Choose workspace packages and a positive timeout")
        try:
            args.test_flags = test_flags(args)
        except ValueError as error:
            parser.error(str(error))
    if args.action == "mutate" and args.package not in members():
        parser.error("Choose a Rust workspace package")
    if getattr(args, "test", None) is not None and (not args.test.strip() or args.test.startswith("-")):
        parser.error("Supply a nonempty test name")
    if args.action == "check":
        try:
            args.test_flags = fast_flags(args)
        except ValueError as error:
            parser.error(str(error))
    if not 2 <= getattr(args, "runs", 2) <= 100 or not 1 <= getattr(args, "limit", 1) <= 100:
        parser.error("Use 2–100 repetitions or 1–100 mutation sites")
    if not getattr(args, "watch", False):
        return once(args)
    last = None
    while True:
        current = workspace()
        if current != last:
            time.sleep(1)
            if current == workspace():
                once(args)
                last = current
        time.sleep(2)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
