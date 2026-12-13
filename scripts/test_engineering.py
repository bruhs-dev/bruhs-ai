import argparse
import contextlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import engineering as eng
import engineering_history as history
import engineering_perf as perf
import rust_campaign as campaign


class RepairTests(unittest.TestCase):
    def test_menus_preserve_exactly_one_reference_and_hide_assertions(self):
        root = Path(__file__).resolve().parents[1]
        for case in campaign.CASES.values():
            source = (root / case.path).read_text()
            broken, tests = campaign.split_source(campaign.inject(case, source))
            fragment, menu = campaign.choices(case, broken)
            self.assertEqual(sum(campaign.apply(broken, edit) + tests == source for edit in menu), 1)
            prompt = campaign.prompt_for(case, fragment, menu, True)
            self.assertNotIn(case.test, prompt)
            self.assertNotIn("#[test]", prompt)

    def test_review_cannot_replace_passing_code_with_a_broken_edit(self):
        row = campaign.trial("reviewed", "ask", lambda q, i: {"choice": i + 1, "claims_fixed": True},
                             lambda choice: "passed" if choice == 1 else "caught")
        self.assertTrue(row["passed"])
        self.assertEqual(row["accepted"], 1)
        self.assertEqual([a["role"] for a in row["turns"]], ["author", "reviewer"])

    def test_only_one_repair_then_roll_back(self):
        for success in (True, False):
            def grade(choice):
                return "passed" if success and choice == 2 else "caught"
            row = campaign.trial("reviewed", "ask", lambda q, i: dict(choice=i, claims_fixed=True,
                                 input=10, output=5, seconds=1), grade)
            self.assertFalse(row["first"])
            self.assertEqual(row["passed"], success)
            self.assertEqual(row["accepted"], 2 if success else None)
            self.assertEqual([a["role"] for a in row["turns"]], ["author", "reviewer", "repair"])
            self.assertEqual(campaign.totals([row])["false_claims"], 2 if success else 3)

    def test_invalid_choices_cannot_reach_the_compiler(self):
        for choice in (True, -1, 3, "1"):
            response = dict(done=True, done_reason="stop", model="model", prompt_eval_count=10,
                            message=dict(content=json.dumps(dict(choice=choice, claims_fixed=True))))
            with patch.object(campaign, "api", return_value=response), self.assertRaises(ValueError):
                campaign.ask("model", "ask", 2, 100)


class HistoryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.enterContext(contextlib.chdir(temp.name))
        self.enterContext(patch.dict(os.environ, CARGO_TARGET_DIR=str(Path.cwd() / "target"),
                                     GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull))
        Path(".gitignore").write_text("target/\nignored\n")
        Path("Cargo.toml").write_text('[package]\nname="fixture"\nversion="1.0.0"\nedition="2021"\n')
        Path("src").mkdir()
        Path("src/lib.rs").write_text('''#[test]
fn alternates() {
    let path = std::path::Path::new("target/previous");
    if path.exists() {
        std::fs::remove_file(path).unwrap();
        panic!("every second run");
    }
    std::fs::write(path, "").unwrap();
}
''')
        for command in [["git", "init", "-q"], ["cargo", "generate-lockfile", "--offline"],
                        ["git", "add", "."], ["git", "-c", "user.name=test", "-c",
                         "user.email=test@example.test", "commit", "-qm", "fixture"]]:
            subprocess.run(command, check=True)

    def test_real_alternating_test_and_empty_selection(self):
        args = argparse.Namespace(package="fixture", test="alternates", runs=3)
        folder, report = history.begin("repeat")
        status, summary = eng.repeat(args, folder, report)
        self.assertEqual(status, "flaky", report)
        self.assertEqual([r["outcome"] for r in report["runs"]], ["passed", "failed", "passed"])
        history.record(folder, report, status, summary)
        self.assertEqual(next(history.previous("repeat"))["status"], "flaky")
        self.assertEqual(eng.run_test(folder, "missing", "fixture", name="absent")["outcome"], "invalid")

    def test_restore_preserves_pending_edits_and_rejects_corruption(self):
        Path("ignored").write_text("do not include")
        Path("pending").write_text("old")
        Path("pending").chmod(0o755)
        folder, data = history.begin("checkpoint")
        history.record(folder, data, *eng.checkpoint(None, folder, data))
        Path("pending").write_text("new")
        args = argparse.Namespace(checkpoint=folder.name)
        restored, report = history.begin("restore")
        eng.restore(args, restored, report)
        self.assertEqual(Path("pending").read_text(), "new")
        self.assertEqual((restored / "files/pending").read_text(), "old")
        self.assertTrue(os.access(restored / "files/pending", os.X_OK))
        self.assertFalse((restored / "files/ignored").exists())
        (folder / "files/pending").write_text("corrupt")
        with self.assertRaises(ValueError):
            eng.restore(args, *history.begin("restore"))
        with self.assertRaises(ValueError):
            eng.restore(argparse.Namespace(checkpoint="../bad"), *history.begin("restore"))

    def test_prioritize_until_an_unfiltered_pass(self):
        failure = dict(status="failed", failed_tests=[["fixture", "alternates"]])
        passed = dict(status="passed", packages=["fixture"])
        with patch.object(eng, "previous", return_value=[dict(passed, filter="one"), failure, failure, passed]):
            self.assertEqual(list(eng.priority(["fixture"])), [("fixture", "alternates")])
        with patch.object(eng, "previous", return_value=[passed, failure]):
            self.assertEqual(list(eng.priority(["fixture"])), [])


class PerformanceTests(unittest.TestCase):
    def test_absolute_noise_floor_and_missing_metrics(self):
        before = {"tiny ms": 0.001, "resident MiB": 10, "server ready ms": 10}
        after = {"tiny ms": 0.01, "resident MiB": 13, "server ready ms": 14}
        self.assertEqual(perf.regressions(after, before, 20), ["resident MiB 10.000 → 13.000"])
        with self.assertRaises(ValueError):
            perf.regressions({}, before, 20)
        with self.assertRaises(ValueError):
            perf.parse("desktop", "test result: ok. 0 passed;")
