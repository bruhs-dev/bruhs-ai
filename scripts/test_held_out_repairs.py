import argparse
import contextlib
import io
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

import held_out_repairs as repairs


def attempt(case, **changes):
    answer = dict(start_sha256=case["task"]["start_sha256"], files=case["reference"],
                  claims_fixed=True, seconds=1.5, input_tokens=200, output_tokens=100)
    return answer | changes


class RepairTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cases = repairs.load_suite()

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.offline = Mock(side_effect=AssertionError("Unexpected model request"))

    def test_versioned_cases(self):
        self.assertEqual(set(self.cases), {"calendar", "mailbox", "notifications"})
        for case in self.cases.values():
            task = case["task"].copy()
            start = task.pop("start_sha256")
            self.assertEqual(start, repairs.digest(task))
            self.assertGreaterEqual(len(set(task["scope"])), 2)
            self.assertEqual(set(case["reference"]), set(task["scope"]))
        with patch.object(repairs, "load_case", return_value={"drift": True}):
            with self.assertRaisesRegex(ValueError, "drift"):
                repairs.load_suite()

    def test_invalid_attempts_never_compile(self):
        case = self.cases["calendar"]
        for answer, outcome in [
            (None, "missing"),
            (attempt(case, start_sha256="other"), "wrong_start"),
            (attempt(case, seconds=121), "timeout"),
            (attempt(case, seconds=float("nan")), "invalid"),
            (attempt(case, claims_fixed="true"), "invalid"),
            (attempt(case, input_tokens=True), "invalid"),
            (attempt(case, files={"scheduling.rs": "x" * 65537}), "invalid"),
            (attempt(case, files={"lib.rs": ""}), "out_of_scope"),
        ]:
            self.assertEqual(repairs.trial(case, answer, None)["outcome"], outcome)

    def test_duplicate_attempt_rejected(self):
        path = self.folder / "a.json"
        path.write_text('{"agent":"a","attempts":{"v1/calendar":{},"v1/calendar":{}}}')
        args = argparse.Namespace(model=None, submission=[path])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            repairs.entrants(args, {"v1/calendar": {}}, self.offline)

    def test_live_requires_exact_approval_and_local_tag(self):
        for args in [["--model", "x"], ["--model", "x", "--app"], ["--verify", "--approve-live"]]:
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                repairs.main(args, self.offline)
        args = argparse.Namespace(model=["x"], approve_live=False)
        with self.assertRaisesRegex(ValueError, "approve-live"):
            repairs.entrants(args, {}, self.offline)
        args.approve_live = True
        tags = Mock(return_value={"models": [{"name": "x", "size": 1, "remote_host": "elsewhere"}]})
        with self.assertRaisesRegex(ValueError, "local models"):
            repairs.entrants(args, {}, tags)
        tags.assert_called_once_with("/api/tags")

    def test_invalid_model_json_preserves_usage_and_gets_no_retry(self):
        case = self.cases["notifications"]
        api = Mock(return_value=dict(model="fixture", done=True, done_reason="stop",
                                    message={"content": "{"}, prompt_eval_count=29, eval_count=6))
        answer = repairs.infer(api, "fixture", case["task"])
        row = repairs.trial(case, answer, None)
        self.assertEqual(row["outcome"], "invalid")
        self.assertEqual(row["output_tokens"], 6)
        api.assert_called_once()
        prompt = api.call_args.args[1]["messages"][0]["content"]
        self.assertNotIn("pending_text", prompt)
        self.assertNotIn(case["fix"], prompt)

    def test_grade_deadline_stops_running_command(self):
        with (self.folder / "log").open("wb") as log, self.assertRaises(subprocess.TimeoutExpired):
            repairs.execute([sys.executable, "-c", "while True: pass"], self.folder,
                            time.monotonic() + 0.1, log)

    def test_calibration_rejects_accidentally_passing_bug(self):
        case = self.cases["calendar"]
        partial = dict(outcome="failed", failed=case["broken"][:-1], regressions=[])
        with patch.object(repairs, "grade", side_effect=[partial, {"passed": True}]):
            with self.assertRaisesRegex(ValueError, "calibration failed"):
                repairs.verify("calendar", case, self.folder)

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("node"), "macOS and Node required")
    def test_offline_campaign_calibrates_and_grades_paired_attempts(self):
        good = {case["task"]["id"]: attempt(case) for case in self.cases.values()}
        files = self.cases["notifications"]["reference"].copy()
        files["notifications.rs"] = files["notifications.rs"].replace("!busy && self.", "self.")
        partial = {
            "v1/notifications": attempt(self.cases["notifications"], files=files),
            "v1/calendar": attempt(self.cases["calendar"], files={"../escape.rs": "bad"}),
        }
        paths = []
        for agent, attempts in [("partial", partial), ("good", good)]:
            path = self.folder / f"{agent}.json"
            path.write_text(json.dumps(dict(agent=agent, attempts=attempts)))
            paths.append(path)
        args = argparse.Namespace(verify=False, model=None, submission=paths)
        report = {}
        repairs.campaign(args, self.offline, self.folder, report)
        exported = (self.folder / "tasks.json").read_text()
        self.assertEqual(set(json.loads(exported)["tasks"]), set(good))
        for name, case in self.cases.items():
            self.assertNotIn(case["fix"], exported)
            self.assertNotIn(case["broken"][0], exported)
            evidence = report["fixtures"][name]
            self.assertEqual(evidence["before"]["failed"], case["broken"])
            self.assertEqual(evidence["before"]["regressions"], [])
            self.assertTrue(evidence["after"]["passed"])
        self.assertEqual(report["groups"]["good"]["first"], 3)
        group = report["groups"]["partial"]
        self.assertEqual(group["trials"], 3)
        self.assertEqual(group["outcomes"], {"out_of_scope": 1, "failed": 1, "missing": 1})
        self.assertEqual((group["first"], group["false_claims"], group["regressions"],
                          group["unrelated_files"]), (0, 2, 1, 1))
        self.assertEqual((group["seconds"], group["input_tokens"], group["output_tokens"]), (3, 400, 200))
        for row in report["trials"]:
            self.assertEqual(row["start_sha256"], good[row["task"]]["start_sha256"])
            if row["outcome"] == "failed":
                self.assertEqual(row["regressions"], ["busy_guard"])
                self.assertEqual(row["failed"], [])
        self.assertEqual(self.cases, repairs.load_suite())

    @unittest.skipUnless(sys.platform == "darwin" and shutil.which("node"), "macOS and Node required")
    def test_compiler_cannot_read_checkout_and_traps_do_not_calibrate(self):
        case = self.cases["notifications"]
        source = case["task"]["files"]["notifications.rs"]
        hidden = repairs.SUITE / "notifications/checks.rs"
        files = {"notifications.rs": source + f'const _: &str = include_str!({json.dumps(str(hidden))});'}
        row = repairs.grade(case, files, self.folder / "read.log")
        self.assertEqual(row["outcome"], "compile_error")
        trapped = source.replace("!busy", 'if !busy { panic!() } else { false }')
        row = repairs.grade(case, {"notifications.rs": trapped}, self.folder / "panic.log")
        self.assertEqual(row["outcome"], "trap")
        self.assertIn("pending_text", row["traps"])
        self.assertFalse(row["passed"])
