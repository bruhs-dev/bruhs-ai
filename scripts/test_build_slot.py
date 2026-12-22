import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

from build_slot import HELD, settings

SLOT = str(Path(__file__).with_name("build_slot.py").resolve())
SPAN = "import sys,time; a=time.time(); time.sleep(0.4); open(sys.argv[1],'w').write(f'{a} {time.time()}')"


class BuildSlotTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.main, self.linked = self.root / "main", self.root / "linked"
        self.env = {k: v for k, v in os.environ.items() if k != HELD}
        git = ["git", "-c", "user.name=t", "-c", "user.email=t@example.test", "-c", "commit.gpgsign=false"]
        subprocess.run([*git, "init", "-q", str(self.main)], check=True)
        subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "x"], cwd=self.main, check=True)
        subprocess.run([*git, "worktree", "add", "-q", str(self.linked)], cwd=self.main, check=True)

    def start(self, cwd, *command):
        return subprocess.Popen([sys.executable, SLOT, *command], cwd=cwd, env=self.env, stderr=subprocess.DEVNULL)

    def test_builds_in_different_worktrees_never_overlap(self):
        files = [self.root / str(n) for n in range(3)]
        runs = [self.start(cwd, sys.executable, "-c", SPAN, str(path))
                for cwd, path in zip([self.main, self.linked, self.main], files)]
        self.assertEqual([run.wait(timeout=30) for run in runs], [0, 0, 0])
        spans = sorted(tuple(map(float, path.read_text().split())) for path in files)
        for (_, end), (begin, _) in zip(spans, spans[1:]):
            self.assertLessEqual(end, begin)

    def test_nested_commands_run_and_exit_codes_pass_through(self):
        nested = [sys.executable, SLOT, sys.executable, "-c", "raise SystemExit(7)"]
        self.assertEqual(self.start(self.main, *nested).wait(timeout=30), 7)

    def test_trims_only_old_incremental_sessions_after_a_build(self):
        sessions = self.linked / "target/debug/incremental"
        for name, age in (("old", 7 * 3600), ("recent", 60)):
            (sessions / name).mkdir(parents=True)
            for path in (sessions / name / "data", sessions / name):
                path.touch()
                os.utime(path, (time.time() - age,) * 2)
        self.assertEqual(self.start(self.linked, "true").wait(timeout=30), 0)
        self.assertEqual([p.name for p in sessions.iterdir()], ["recent"])

    def test_chosen_settings_win(self):
        self.assertEqual(settings({}, 12)["CARGO_INCREMENTAL"], "1")
        self.assertEqual(settings({"CARGO_INCREMENTAL": "0"}, 12)["CARGO_INCREMENTAL"], "0")
        self.assertEqual(settings({}, 12)["CARGO_BUILD_JOBS"], "8")
        self.assertEqual(settings({}, 1)["CARGO_BUILD_JOBS"], "1")
        self.assertEqual(settings({"CARGO_BUILD_JOBS": "3"}, 12)["CARGO_BUILD_JOBS"], "3")


if __name__ == "__main__":
    unittest.main()
