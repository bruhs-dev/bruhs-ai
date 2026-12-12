import subprocess
import sys
import unittest
from pathlib import Path

import check_commit


class CommitAdviceTests(unittest.TestCase):
    def test_team_and_git_subjects(self):
        for subject in [
            "perf(core): reuse the index", "ci: check scripts",
            "fix(core,server)!: change polling", "Merge branch 'main'",
            'Revert "original"', "fixup! original", "squash! original", "amend! original",
        ]:
            with self.subTest(subject=subject):
                self.assertEqual(check_commit.check(subject), ([], []))

    def test_invalid_headers(self):
        for subject in ["", "wip", "feat(): empty", "Fix: type", "test: ", "unknown: verb"]:
            with self.subTest(subject=subject):
                self.assertTrue(check_commit.check(subject)[0])

    def test_enforcement_is_opt_in_and_length_is_advisory(self):
        for message, args, expected in [
            ("misc\n", [], 0), ("misc\n", ["--strict"], 1),
            ("docs: " + "a" * 100, ["--strict"], 0),
        ]:
            run = subprocess.run([sys.executable, check_commit.__file__, *args],
                                 input=message, text=True, capture_output=True)
            self.assertEqual(run.returncode, expected)
            self.assertIn("Commit subject advice", run.stderr)

    def test_file_ignores_body(self):
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "COMMIT_EDITMSG"
            file.write_text("fix: handle ties\n\nThe previous implementation lost mail.\n")
            subprocess.run([sys.executable, check_commit.__file__, "--strict", file], check=True)
