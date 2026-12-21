"""Replay one exact Rust test against isolated original and proposed implementations."""

from contextlib import ExitStack
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

import check_coordinator
from local_checks import git, workspace
from rust_campaign import edits

ROOT = Path(__file__).resolve().parents[1]


def configure(parser):
    parser.add_argument("-p", "--package", required=True)
    parser.add_argument("--base", default="HEAD", help="original commit (default HEAD)")
    parser.add_argument("--fixed", help="proposed commit (default Git-visible working files)")
    parser.add_argument("--test", required=True, help="exact libtest name, including modules")
    parser.add_argument("--test-file", type=Path, required=True, help="workspace-relative Rust test source")
    parser.add_argument("--expect", required=True, help="literal in the failing test's panic message")
    targets = parser.add_mutually_exclusive_group()
    targets.add_argument("--bin", help="unit tests in this binary instead of the library")
    targets.add_argument("--integration", help="integration test target under tests/")
    parser.add_argument("--features")
    parser.add_argument("--no-default-features", action="store_true")
    parser.add_argument("--timeout", type=int, default=900, help="seconds per cargo test")
    parser.add_argument("--mutate", help="also flip one production operator at FILE:LINE in the proposed code")


def checkout(root, revision):
    if any(key in os.environ for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE")):
        raise ValueError("Run the proof outside Git hooks with the default Git paths")
    commit = git("rev-parse", "--verify", "--end-of-options", revision + "^{commit}").decode().strip()
    git("clone", "--quiet", "--shared", "--no-checkout", ".", str(root))
    git("-c", "core.hooksPath=" + os.devnull, "checkout", "--quiet", "--detach", commit, cwd=root)
    return commit


def rust_file(root, path):
    if (path.is_absolute() or ".." in path.parts or ".git" in path.parts or path.suffix != ".rs"
            or (root / path).resolve() != root / path):
        raise ValueError(f"Expected a regular workspace Rust source path: {path}")
    return root / path


def transplant(args, before, after):
    old, new = (rust_file(root, args.test_file) for root in (before, after))
    proposed = new.read_bytes()
    if args.integration:
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"], cwd=after))
        targets = [Path(t["src_path"]) for p in metadata["packages"] if p["name"] == args.package
                   for t in p["targets"] if t["kind"] == ["test"] and t["name"] == args.integration
                   and new.is_relative_to(Path(p["manifest_path"]).parent / "tests")]
        if targets != [new]:
            raise ValueError("Supply the integration target's source file under its package's tests/ directory")
        old.parent.mkdir(parents=True, exist_ok=True)
        old.write_bytes(proposed)
        return proposed
    original = old.read_bytes()
    command = ["cargo", "run", "--quiet", "--offline", "--locked", "--manifest-path",
               str(ROOT / "tools/rust-comments/Cargo.toml"), "--target-dir", str(ROOT / "target/rust-comments"),
               "--bin", "test_item", "--", str(old), str(new), args.test]
    parser_env = dict(os.environ)
    parser_env.setdefault("CARGO_INCREMENTAL", "0")
    parser = subprocess.run(command, cwd=ROOT, env=parser_env, capture_output=True, text=True, timeout=180)
    if parser.returncode:
        raise ValueError(parser.stderr.strip() or "Unable to locate test function")
    start, end, left, right = json.loads(parser.stdout)
    test = proposed[left:right]
    replacement = b"\n" + test + b"\n" if start == end else test
    old.write_bytes(original[:start] + replacement + original[end:])
    return test


def classify(text, code, name, expected):
    summaries = re.findall(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", text, re.M)
    count = sum(int(passed) + int(failed) for _, passed, failed, _ in summaries)
    invalid = ("inconclusive", count)
    if (count != 1 or re.findall(r"^running (\d+) tests?$", text, re.M) != ["1"]
            or re.search(r"^error(?:\[|: could not compile)", text, re.M)):
        return invalid
    results = re.findall(r"^test (.+) \.\.\. (ok|FAILED|ignored)$", text, re.M)
    if code == 0 and summaries == [("ok", "1", "0", "0")] and results == [(name, "ok")]:
        return "passed", count
    if code == 101 and summaries == [("FAILED", "0", "1", "0")] and results == [(name, "FAILED")]:
        output = text.partition(f"---- {name} stdout ----\n")[2].partition("\nfailures:\n")[0]
        panics = list(re.finditer(r"^thread .+ panicked at .+:\d+:\d+:\n", output, re.M))
        if len(panics) == 1 and expected in output[panics[0].end():].partition("\nnote: ")[0]:
            return "expected_failure", count
    return invalid


def run_test(root, folder, label, args, command):
    source = workspace(root)
    log = folder / f"{label}.log"
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TERM_COLOR="never", RUST_BACKTRACE="0",
               CARGO_PROFILE_TEST_DEBUG="0", BRUHS_SERVER_URL="http://127.0.0.1:0",
               BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    env.setdefault("CARGO_INCREMENTAL", "0")
    timed_out = False
    start = time.monotonic()
    with tempfile.TemporaryDirectory() as target, log.open("wb") as output:
        env["CARGO_TARGET_DIR"] = target
        with subprocess.Popen(command, cwd=root, env=env, stdout=output, stderr=subprocess.STDOUT,
                              start_new_session=True) as proc:
            try:
                proc.wait(timeout=args.timeout)
            except (subprocess.TimeoutExpired, KeyboardInterrupt) as error:
                if os.name == "posix":
                    os.killpg(proc.pid, signal.SIGKILL)
                else:
                    proc.kill()
                if isinstance(error, KeyboardInterrupt):
                    raise
                timed_out = True
    outcome, count = classify(log.read_text(errors="replace"), proc.returncode, args.test, args.expect)
    changed = source != workspace(root)
    return dict(outcome="inconclusive" if timed_out or changed else outcome, source=source,
                count=count, exit=proc.returncode, timed_out=timed_out, source_changed=changed,
                seconds=round(time.monotonic() - start, 3), log=str(log))


def mutate(root, site):
    name, _, line = site.rpartition(":")
    path = rust_file(root, Path(name))
    source = path.read_text()
    production = re.split(r"(?m)^\s*#\[(?:cfg\(test\)|(?:\w+::)?test\b)", source, maxsplit=1)[0]
    replacements = [replacement for n, replacement in edits(production) if str(n) == line]
    if ("tests" in Path(name).parts or path.stem.endswith("tests") or path.stem.startswith("test_")
            or len(replacements) != 1):
        raise ValueError("Choose a production FILE:LINE with one supported operator")
    lines = source.splitlines(keepends=True)
    old, lines[int(line) - 1] = lines[int(line) - 1], replacements[0]
    path.write_text("".join(lines))
    return dict(site=site, original=old, replacement=replacements[0])


def prove(args, folder, report):
    """Check for a specific failure before the fix and one passing test after it."""
    target = ["--lib"]
    if args.bin:
        target = ["--bin", args.bin]
    if args.integration:
        target = ["--test", args.integration]
    command = ["cargo", "test", "--locked", "--offline", "-p", args.package, *target]
    if args.no_default_features:
        command.append("--no-default-features")
    if args.features:
        command.extend(["--features", args.features])
    command.extend(["--", "--exact", args.test, "--format", "pretty", "--test-threads=1"])
    report.update(package=args.package, test=args.test, test_file=str(args.test_file), expect=args.expect,
                  command=command, timeout=args.timeout)
    if any(c in value for value in (args.package, args.bin or "", args.integration or "") for c in "*?[]"):
        raise ValueError("Select one literal package and target")
    if not args.expect.strip() or args.timeout <= 0:
        raise ValueError("Provide a specific expected panic and positive timeout")
    with ExitStack() as stack:
        tmp = Path(stack.enter_context(tempfile.TemporaryDirectory())).resolve()
        before = tmp / "before"
        report["base"] = checkout(before, args.base)
        if args.fixed:
            after = tmp / "after"
            checkout(after, args.fixed)
            report["source"] = workspace(after)
        else:
            check_coordinator.ROOT.mkdir(parents=True, exist_ok=True)
            after = stack.enter_context(check_coordinator.snapshot(True, report["source"], workspace))
        test = transplant(args, before, after)
        report["test_sha256"] = hashlib.sha256(test).hexdigest()
        for label, root in [("before", before), ("after", after)]:
            report[label] = run_test(root, folder, label, args, command)
        proposal = report["source"]["commit"][:10]
        if not report["source"]["clean"]:
            proposal += "+" + report["source"]["pending_sha256"][:10]
        summary = f"{args.package} · {args.test} · {report['base'][:10]} → {proposal}"
        old, new = report["before"]["outcome"], report["after"]["outcome"]
        summary += f" · {old} → {new}"
        if old == "inconclusive" or new != "passed":
            return "inconclusive", summary
        if old == "passed":
            return "ineffective", summary
        if args.mutate:
            report["edit"] = mutate(after, args.mutate)
            result = report["mutation"] = run_test(after, folder, "mutation", args, command)
            summary += f" · mutation {result['outcome']}"
            if result["outcome"] != "expected_failure":
                return "survived" if result["outcome"] == "passed" else "inconclusive", summary
        return "passed", summary
