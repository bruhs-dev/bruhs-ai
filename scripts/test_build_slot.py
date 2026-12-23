import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

import build_cache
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

    def test_shared_cargo_uses_one_dependency_cache_but_distinct_workspace_outputs(self):
        # Both trees have identical package metadata and intentionally old source times.
        dep = self.root / "dep"
        (dep / "src").mkdir(parents=True)
        (dep / "Cargo.toml").write_text('[package]\nname="dep"\nversion="0.1.0"\nedition="2021"\n')
        (dep / "src/lib.rs").write_text("pub fn value() -> u32 { 7 }")
        env = {k: v for k, v in self.env.items()
               if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                            "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER")}
        env["CARGO_HOME"] = str(self.root / "cargo-home")
        for index, cwd in enumerate((self.main, self.linked)):
            (cwd / "scripts").mkdir()
            shutil.copy(Path(SLOT).with_name("workspace-rustc"), cwd / "scripts")
            (cwd / "Cargo.toml").write_text('[package]\nname="fixture"\nversion="0.1.0"\nedition="2021"\n'
                                             '[dependencies]\ndep={path="../dep"}\n')
            (cwd / "src").mkdir()
            source = cwd / "src/lib.rs"
            source.write_text(f"#[test] fn from_tree_{index}() {{ assert_eq!(dep::value(), 7); }}")
            os.utime(source, (1, 1))
            result = subprocess.run([sys.executable, SLOT, "--shared", "cargo", "test", "--offline", "--lib"],
                                    cwd=cwd, env=env, text=True, capture_output=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(f"from_tree_{index} ... ok", result.stdout)
            self.assertFalse((cwd / "target").exists())
            if index:
                self.assertNotIn("Compiling dep ", result.stderr)
        # Targeted fast checks must keep their normal local evidence and use
        # the same dependency cache without ever running the other tree's test.
        for index, cwd in enumerate((self.main, self.linked)):
            for name in ("check.sh", "local_checks.py", "feature_tests.py",
                         "check_coordinator.py", "target_budget.py"):
                shutil.copy(Path(SLOT).with_name(name), cwd / "scripts")
            (cwd / ".gitignore").write_text("target/\n__pycache__/\n")
            result = subprocess.run([sys.executable, SLOT, "--shared", "--adaptive", "scripts/check.sh",
                                     "--fast", "-p", "fixture", "--lib", "--test", f"from_tree_{index}", "--json"],
                                    cwd=cwd, env=env, text=True, capture_output=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["tests_passed"], 1)
            self.assertTrue((cwd / report["report"]).is_file())
            self.assertFalse((cwd / "target/debug").exists())
            self.assertNotIn("Compiling dep ", (cwd / report["steps"]["test"]["log"]).read_text())
        deps = self.main / ".git" / build_cache.CACHE_NAME / "target/debug/deps"
        self.assertEqual(len(list(deps.glob("libdep-*.rlib"))), 1)
        self.assertEqual(len(list(deps.glob("fixture-*.d"))), 2)

    def test_expiry_only_removes_managed_idle_cache(self):
        cache = self.root / build_cache.CACHE_NAME
        cache.mkdir()
        sentinel = cache / "unowned"
        sentinel.touch()
        self.assertFalse(build_cache.expire(self.root))
        self.assertTrue(sentinel.exists())
        stamp = cache / build_cache.STAMP
        stamp.touch()
        self.assertFalse(build_cache.expire(self.root))
        expired = stamp.stat().st_mtime + build_cache.MAX_IDLE
        self.assertFalse(build_cache.expire(self.root, now=expired))
        sentinel.unlink()
        (cache / "target").mkdir()
        self.assertTrue(build_cache.expire(self.root, now=expired))
        self.assertFalse(cache.exists())
        cache.symlink_to(self.main, target_is_directory=True)
        (self.main / build_cache.STAMP).touch()
        self.assertFalse(build_cache.expire(self.root))
        self.assertTrue(self.main.is_dir())

    def test_shared_rejects_custom_targets_and_nested_invocations(self):
        for args, env in ((["cargo", "check"], {"CARGO_TARGET_DIR": "elsewhere"}),
                          (["cargo", "test", "--target-dir=other"], {}), (["cargo", "clean"], {})):
            with self.assertRaises(ValueError):
                build_cache.prepare(self.root, self.main, args, env)
        self.env[HELD] = "1"
        self.assertNotEqual(self.start(self.main, "--shared", "cargo", "check").wait(timeout=10), 0)

    def test_chosen_settings_win(self):
        self.assertEqual(settings({}, 12)["CARGO_INCREMENTAL"], "1")
        self.assertEqual(settings({"CARGO_INCREMENTAL": "0"}, 12)["CARGO_INCREMENTAL"], "0")
        self.assertEqual(settings({}, 12)["CARGO_BUILD_JOBS"], "8")
        self.assertEqual(settings({}, 1)["CARGO_BUILD_JOBS"], "1")
        self.assertEqual(settings({"CARGO_BUILD_JOBS": "3"}, 12)["CARGO_BUILD_JOBS"], "3")


if __name__ == "__main__":
    unittest.main()
