"""Inject known faults into isolated Bruhs Rust sources, or prepare and grade a local repair."""

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from local_checks import git, passed_tests, workspace


@dataclass(frozen=True)
class Case:
    module: str
    before: str
    after: str
    test: str
    prompt: str

    @property
    def path(self):
        return Path("crates/bruhs-models/src", self.module.replace("::", "/") + ".rs")

    @property
    def oracle(self):
        return f"{self.module}::tests::{self.test}"


BOARD = "coordination::board"
CASES = {
    "workspace": Case(BOARD, "if saved != current {", "if saved == current {",
                      "reviews::completed_reviews_require_matching_workspace_evidence",
                      "The board reports a completed verification as current after files change. Fix freshness for matching, changed and unavailable evidence."),
    "specification": Case(BOARD, "review.spec_revision != Some(spec.revision)",
                          "review.spec_revision == Some(spec.revision)",
                          "reviews::editing_the_saved_specification_invalidates_the_old_report_before_another_turn",
                          "Editing a saved specification leaves an earlier report current. Fix review freshness before the next turn."),
    "request": Case(BOARD, "if !requests\n", "if requests\n",
                    "reviews::a_new_request_invalidates_a_report_even_in_the_same_millisecond",
                    "New requests sometimes leave old reviews current. Handle equal timestamps without invalidating reviews for assistant replies."),
    # Regression from 3d6f9ffe. A remote acceptance must not create another local edit.
    "calendar": Case("models::scheduling", "stamp.min(synced)", "stamp.max(synced)",
                     "accepting_during_an_unfinished_sync_respects_the_previous_sync",
                     "Accepting a remote event during an unfinished sync can recreate the conflict. Keep the provider version bounded by the last completed sync and preserve older conflicts."),
    "wav": Case("logic::wav", "bps > self.data_bytes.saturating_sub(self.bytes_read)",
                "bps >= self.data_bytes.saturating_sub(self.bytes_read)",
                "streaming_reader_and_writer_round_trip_int16_float32_and_seek",
                "Streaming a WAV drops the last sample. Restore the sample boundary for integer and floating point audio without reading beyond the data chunk."),
}
TESTS = "#[cfg(test)]\nmod tests {"


def split_source(source):
    if source.count(TESTS) != 1:
        raise ValueError("Expected one trailing test module")
    production, tests = source.split(TESTS)
    return production, TESTS + tests


def inject(case, source):
    production, tests = split_source(source)
    if production.count(case.before) != 1:
        raise ValueError(f"Expected exactly one fault site in {case.path}")
    return production.replace(case.before, case.after) + tests


def snapshot(destination):
    paths = git("ls-files", "-co", "--exclude-standard", "-z", "--", "Cargo.toml", "Cargo.lock",
                "rust-toolchain.toml", "clippy.toml", "crates", "third_party", "bench/whiteboard/fixtures")
    for name in paths.split(b"\0"):
        if not name:
            continue
        path = Path(os.fsdecode(name))
        if path.is_symlink() or not path.resolve().is_relative_to(Path.cwd()):
            raise ValueError(f"Refusing to follow {path}")
        if path.is_file():
            (destination / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, destination / path)


def outcome(case, code, log):
    lines = log.read_text(errors="replace").splitlines()
    if code == 0 and f"test {case.oracle} ... ok" in lines and passed_tests(log):
        return "passed"
    if (code == 101 and f"test {case.oracle} ... FAILED" in lines
            and any(line.startswith("test result: FAILED.") for line in lines)):
        return "caught"
    return "invalid"


def test(root, case, log, *, exact):
    env = dict(os.environ, CARGO_TARGET_DIR=str(Path("target/regression-build").resolve()),
               CARGO_TERM_COLOR="never", CARGO_PROFILE_TEST_DEBUG="0", CARGO_NET_OFFLINE="true")
    env.setdefault("CARGO_INCREMENTAL", "0")
    command = ["cargo", "test", "--locked", "--offline", "-p", "bruhs-models", "--lib", "--",
               "--format", "pretty", "--test-threads=1"]
    command.extend(["--exact", case.oracle] if exact else [case.module + "::"])
    start = time.monotonic()
    with log.open("wb") as output:
        result = subprocess.run(command, cwd=root, env=env, stdout=output, stderr=subprocess.STDOUT,
                                timeout=600)
    return dict(outcome=outcome(case, result.returncode, log), log=str(log),
                seconds=round(time.monotonic() - start, 2), exit=result.returncode)


def run(args):
    Path("target").mkdir(exist_ok=True)
    directory = Path(tempfile.mkdtemp(dir="target", prefix="regressions-"))
    report = dict(source=workspace(), cases={}, status="failed")
    report_path = directory / "report.json"
    print(report_path, flush=True)
    try:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            snapshot(root)
            if args.prepare:
                case = CASES[args.prepare]
                path = root / case.path
                path.write_text(split_source(inject(case, path.read_text()))[0])
                if case.module == BOARD:
                    shutil.rmtree(path.with_suffix("") / "tests")
                (root / "TASK.md").write_text(f"{case.prompt}\n\nOnly edit `{case.path}`.\n")
                shutil.copytree(root, args.directory)
                print(args.directory / "TASK.md")
                report["prepared"] = args.prepare
            selected = [] if args.prepare else list(CASES)
            if args.grade:
                selected = [args.grade]
            for name in selected:
                case = CASES[name]
                path = root / case.path
                source = path.read_text()
                evidence = report["cases"][name] = {"oracle": case.oracle}
                try:
                    if args.grade:
                        candidate = args.directory / case.path
                        if not candidate.resolve().is_relative_to(args.directory.resolve()):
                            raise ValueError("Candidate source is outside the submitted directory")
                        code = candidate.read_text()
                        evidence["submitted_sha256"] = hashlib.sha256(code.encode()).hexdigest()
                        if TESTS in code:
                            raise ValueError("Submit only the production section")
                        path.write_text(code + "\n" + split_source(source)[1])
                        evidence["grade"] = test(root, case, directory / f"{name}.log", exact=False)
                        evidence["ok"] = evidence["grade"]["outcome"] == "passed"
                    else:
                        baseline = test(root, case, directory / f"{name}-baseline.log", exact=True)
                        evidence["baseline"] = baseline
                        if baseline["outcome"] != "passed":
                            raise ValueError(f"{name} baseline did not pass, see {baseline['log']}")
                        path.write_text(inject(case, source))
                        mutant = test(root, case, directory / f"{name}-fault.log", exact=True)
                        evidence["mutant"] = mutant
                        evidence["ok"] = mutant["outcome"] == "caught"
                    print(name, "PASS" if evidence["ok"] else "FAIL", flush=True)
                finally:
                    path.write_text(source)
            if workspace() != report["source"]:
                raise ValueError("Workspace changed while running regressions")
            if args.prepare or (report["cases"] and all(item["ok"] for item in report["cases"].values())):
                report["status"] = "passed"
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        report["error"] = str(error)
        raise
    finally:
        report_path.write_text(json.dumps(report, indent=2) + "\n")
    return int(report["status"] != "passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--prepare", choices=CASES)
    mode.add_argument("--grade", choices=CASES)
    parser.add_argument("directory", nargs="?", type=Path)
    args = parser.parse_args()
    if bool(args.prepare or args.grade) != bool(args.directory):
        parser.error("Use --prepare CASE NEW_DIR or --grade CASE DIR, or no arguments for mutation checks.")
    try:
        sys.exit(run(args))
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
