import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, SCRIPTS_DIR)

import check_coordinator as coordinator
import target_budget as budget


def _touch(path, content, mtime):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)
    os.utime(path, (mtime, mtime))


def _set_tree_mtime(root, mtime):
    for base, dirs, files in os.walk(root, topdown=False, followlinks=False):
        for name in files:
            os.utime(os.path.join(base, name), (mtime, mtime))
        for name in dirs:
            os.utime(os.path.join(base, name), (mtime, mtime))
        os.utime(base, (mtime, mtime))


class TargetBudgetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.target = self.root / "target"
        self.target.mkdir()
        self.now = 1_700_000_000.0

    def test_prune_runs_keeps_newest_active_recent_and_coverage_build(self):
        old = self.now - 7200
        recent = self.now - 300
        for idx in range(5):
            d = self.target / f"checks-old-{idx}"
            _touch(d / "log", b"x" * 100, old + idx * 10)
            os.utime(d, (old + idx * 10, old + idx * 10))
        active = self.target / "checks-active"
        _touch(active / "log", b"x" * 100, old - 100)
        os.utime(active, (old - 100, old - 100))
        fresh = self.target / "checks-recent"
        _touch(fresh / "log", b"x" * 100, recent)
        os.utime(fresh, (recent, recent))

        for idx in range(4):
            d = self.target / f"coverage-run-{idx}"
            _touch(d / "report.json", b"y" * 200, old + idx * 10)
            os.utime(d, (old + idx * 10, old + idx * 10))
        cov_build = self.target / "coverage-build"
        _touch(cov_build / "debug" / "deps" / "a.rlib", b"z" * 500, old - 500)
        os.utime(cov_build, (old - 500, old - 500))

        result = budget.prune_runs(
            self.target,
            ("checks-", "coverage-"),
            keep=2,
            min_age_seconds=3600,
            active={"checks-active"},
            now=self.now,
        )
        self.assertEqual(result["removed"], 6)
        self.assertEqual(result["bytes_freed"], 4 * 100 + 2 * 200)
        self.assertTrue(active.exists())
        self.assertTrue(fresh.exists())
        self.assertTrue((self.target / "checks-old-4").exists())
        self.assertFalse((self.target / "checks-old-0").exists())
        self.assertTrue(cov_build.exists())
        self.assertTrue((self.target / "coverage-run-3").exists())
        self.assertFalse((self.target / "coverage-run-0").exists())

    def test_prune_incremental_evicts_expired_and_enforces_size_cap_oldest_first(self):
        inc = self.target / "debug" / "incremental"
        expired = inc / "crate-expired"
        _touch(expired / "s.bin", b"a" * 500, self.now - 7 * 3600)
        os.utime(expired, (self.now - 7 * 3600, self.now - 7 * 3600))

        mid_old = inc / "crate-mid-old"
        _touch(mid_old / "s.bin", b"b" * 400, self.now - 3 * 3600)
        os.utime(mid_old, (self.now - 3 * 3600, self.now - 3 * 3600))

        mid_new = inc / "crate-mid-new"
        _touch(mid_new / "s.bin", b"c" * 400, self.now - 2 * 3600)
        os.utime(mid_new, (self.now - 2 * 3600, self.now - 2 * 3600))

        hot = inc / "crate-hot"
        _touch(hot / "s.bin", b"d" * 400, self.now - 60)
        os.utime(hot, (self.now - 60, self.now - 60))

        result = budget.prune_incremental(
            self.target,
            max_bytes=850,
            max_age_seconds=6 * 3600,
            min_age_seconds=1800,
            now=self.now,
        )
        self.assertEqual(result["removed"], 2)
        self.assertEqual(result["bytes_freed"], 900)
        self.assertFalse(expired.exists())
        self.assertFalse(mid_old.exists())
        self.assertTrue(mid_new.exists())
        self.assertTrue(hot.exists())

    def test_prune_deps_evicts_stale_test_binaries_before_libraries(self):
        deps = self.target / "debug" / "deps"
        stale_bin = deps / "bruhs_desktop-oldhash"
        _touch(stale_bin, b"x" * 600, self.now - 4 * 3600)

        stale_dsym = deps / "bruhs_desktop-oldhash.dSYM"
        _touch(stale_dsym / "dwarf", b"y" * 300, self.now - 4 * 3600)
        os.utime(stale_dsym, (self.now - 4 * 3600, self.now - 4 * 3600))

        hot_bin = deps / "bruhs_desktop-newhash"
        _touch(hot_bin, b"z" * 500, self.now - 120)

        old_lib = deps / "libtokio-abcdef.rlib"
        _touch(old_lib, b"l" * 700, self.now - 72 * 3600)

        result = budget.prune_deps(
            self.target,
            max_bytes=1300,
            min_age_seconds=3600,
            lib_min_age_seconds=48 * 3600,
            now=self.now,
        )
        self.assertEqual(result["removed"], 2)
        self.assertEqual(result["bytes_freed"], 900)
        self.assertFalse(stale_bin.exists())
        self.assertFalse(stale_dsym.exists())
        self.assertTrue(hot_bin.exists())
        self.assertTrue(old_lib.exists())

    def test_profile_dirs_finds_nested_subtargets_and_skips_source_and_coordinator(self):
        depth1 = self.target / "debug"
        depth2 = self.target / "aarch64-apple-ios-sim" / "debug"
        depth3_peel = self.target / "peel-dev" / "build" / "debug"
        depth3_verify = self.target / "verify-abc" / "target" / "debug"
        depth4_stage = self.target / "foo-stage" / "target" / "aarch64-apple-ios-sim" / "debug"
        skipped_coord = self.target / "check-coordinator" / "build" / "debug"
        skipped_crates = self.target / "verify-abc" / "crates" / "fake" / "debug"

        for p in (depth1, depth2, depth3_peel, depth3_verify, depth4_stage, skipped_coord, skipped_crates):
            (p / "incremental").mkdir(parents=True)

        found = set(budget._profile_dirs(self.target))
        self.assertEqual(found, {depth1, depth2, depth3_peel, depth3_verify, depth4_stage})

    def test_prune_scratch_removes_stale_adhoc_dirs_and_protects_active_recent_and_known_dirs(self):
        old = self.now - 8 * 3600
        recent = self.now - 1800

        stale_verify = self.target / "verify-1234"
        _touch(stale_verify / "Cargo.toml", b"[workspace]\n", old)
        _touch(stale_verify / "target" / "debug" / "incremental" / "s" / "f", b"a" * 300, old)
        _set_tree_mtime(stale_verify, old)

        stale_stage = self.target / "zoom-mac-stage"
        _touch(stale_stage / "Cargo.toml", b"[workspace]\n", old)
        _touch(stale_stage / "log.txt", b"b" * 200, old)
        _set_tree_mtime(stale_stage, old)

        stale_isolated = self.target / "creation-isolated"
        _touch(stale_isolated / "CACHEDIR.TAG", b"Signature", old)
        _touch(stale_isolated / "debug" / "deps" / "x", b"c" * 400, old)
        _set_tree_mtime(stale_isolated, old)

        stale_custom_subtarget = self.target / "mobile-status-sim"
        _touch(stale_custom_subtarget / ".rustc_info.json", b"{}", old)
        _touch(stale_custom_subtarget / "debug" / "deps" / "y", b"d" * 250, old)
        _set_tree_mtime(stale_custom_subtarget, old)

        stale_checkout = self.target / "local-focus-red"
        _touch(stale_checkout / "Cargo.toml", b"[workspace]\n", old)
        _set_tree_mtime(stale_checkout, old)

        recent_stage = self.target / "fresh-stage"
        _touch(recent_stage / "Cargo.toml", b"[workspace]\n", recent)
        _set_tree_mtime(recent_stage, recent)

        busy_stage = self.target / "active-stage"
        _touch(busy_stage / "Cargo.toml", b"[workspace]\n", old)
        _set_tree_mtime(busy_stage, old)

        # Known persistent / non-scratch dirs must never be touched even if old.
        protected_dirs = [
            self.target / "debug" / "deps",
            self.target / "aarch64-apple-ios-sim" / "debug" / "deps",
            self.target / "peel-dev" / "build" / "debug" / "deps",
            self.target / "rust-comments" / "debug" / "deps",
            self.target / "coverage-build" / "debug" / "deps",
            self.target / "regression-build" / "debug" / "deps",
            self.target / "engineering",
            self.target / "gate",
            self.target / "composer-after",
        ]
        for d in protected_dirs:
            _touch(d / "marker", b"k" * 10, old)
            _set_tree_mtime(d.parent if d.parent != self.target else d, old)
        _touch(self.target / "rust-comments" / "CACHEDIR.TAG", b"sig", old)
        _set_tree_mtime(self.target / "rust-comments", old)

        commands = [f"python3 scripts/check.py {busy_stage.resolve()}/target/debug"]
        # Verify dry-run does not double-count stale_verify's nested incremental bytes.
        with patch.object(budget, "_running_commands", return_value=commands):
            dry = budget.sweep_target(
                self.target,
                scratch_min_age_seconds=6 * 3600,
                check_processes=True,
                now=self.now,
                dry_run=True,
            )
            self.assertEqual(dry["scratch"]["removed"], 5)
            self.assertEqual(dry["incremental"]["removed"], 0)
            self.assertTrue(stale_verify.exists())

            cleaned = budget.sweep_target(
                self.target,
                scratch_min_age_seconds=6 * 3600,
                check_processes=True,
                now=self.now,
                dry_run=False,
            )
        self.assertEqual(cleaned["scratch"]["removed"], 5)
        self.assertEqual(cleaned["bytes_freed"], dry["bytes_freed"])
        for removed_dir in (stale_verify, stale_stage, stale_isolated, stale_custom_subtarget, stale_checkout):
            self.assertFalse(removed_dir.exists(), f"{removed_dir} should be removed")
        self.assertTrue(recent_stage.exists())
        self.assertTrue(busy_stage.exists())
        for d in protected_dirs:
            self.assertTrue(d.exists(), f"{d} must be protected")

    def test_sweep_target_respects_disable_flag_per_profile_busy_and_coordinator_registry(self):
        old = self.now - 10 * 3600
        coord = self.target / "check-coordinator"
        coord.mkdir()
        (coord / "checks-live.json").write_text("{}")
        live = self.target / "checks-live"
        _touch(live / "log", b"a" * 50, old)
        _set_tree_mtime(live, old)

        with patch.dict(os.environ, {"BRUHS_TARGET_SWEEP": "0"}):
            disabled = budget.sweep_target(self.target, now=self.now)
            self.assertEqual(disabled["skipped"], "disabled")

        debug_inc = self.target / "debug" / "incremental" / "stale-debug"
        _touch(debug_inc / "f", b"b" * 100, old)
        _set_tree_mtime(debug_inc, old)

        ios_inc = self.target / "aarch64-apple-ios-sim" / "debug" / "incremental" / "stale-ios"
        _touch(ios_inc / "f", b"c" * 120, old)
        _set_tree_mtime(ios_inc, old)

        debugger_inc = self.target / "debugger" / "incremental" / "stale-debugger"
        _touch(debugger_inc / "f", b"d" * 80, old)
        _set_tree_mtime(debugger_inc, old)

        # Active rustc in target/aarch64-apple-ios-sim/debug and target/check-coordinator/build/debug
        # must NOT block sweeping target/debug or target/debugger.
        unrelated_cmds = [
            f"rustc --out-dir {self.target.resolve()}/aarch64-apple-ios-sim/debug/deps",
            f"rustc --out-dir {self.target.resolve()}/check-coordinator/build/debug/deps",
        ]
        with patch.object(budget, "_running_commands", return_value=unrelated_cmds):
            partial = budget.sweep_target(self.target, keep_runs=0, check_processes=True, now=self.now)
            self.assertEqual(partial["incremental"]["removed"], 2)
            self.assertEqual(partial["incremental"]["bytes_freed"], 180)
            self.assertEqual(partial["busy_profiles"], [str((self.target / "aarch64-apple-ios-sim" / "debug").resolve())])
            self.assertFalse(debug_inc.exists())
            self.assertFalse(debugger_inc.exists())
            self.assertTrue(ios_inc.exists())
            self.assertTrue(live.exists())

        # Active rustc in target/debugger must NOT match target/debug.
        debug_inc2 = self.target / "debug" / "incremental" / "stale-debug-2"
        _touch(debug_inc2 / "f", b"e" * 90, old)
        _set_tree_mtime(debug_inc2, old)
        debugger_inc2 = self.target / "debugger" / "incremental" / "stale-debugger-2"
        _touch(debugger_inc2 / "f", b"f" * 70, old)
        _set_tree_mtime(debugger_inc2, old)
        with patch.object(budget, "_running_commands",
                          return_value=[f"rustc --out-dir {self.target.resolve()}/debugger/deps"]):
            cleaned = budget.sweep_target(self.target, keep_runs=0, check_processes=True, now=self.now)
            self.assertFalse(debug_inc2.exists())
            self.assertFalse(ios_inc.exists())
            self.assertTrue(debugger_inc2.exists())
            self.assertEqual(cleaned["incremental"]["removed"], 2)

        # Exact root cargo --target-dir /repo/target protects direct target/debug
        # while still sweeping nested sub-target peel-dev/build/debug.
        debug_inc3 = self.target / "debug" / "incremental" / "stale-debug-3"
        _touch(debug_inc3 / "f", b"g" * 60, old)
        _set_tree_mtime(debug_inc3, old)
        peel_inc = self.target / "peel-dev" / "build" / "debug" / "incremental" / "stale-peel"
        _touch(peel_inc / "f", b"h" * 55, old)
        _set_tree_mtime(peel_inc, old)
        with patch.object(budget, "_running_commands",
                          return_value=[f"cargo test --target-dir {self.target.resolve()} -p bruhs-core"]):
            root_busy = budget.sweep_target(self.target, keep_runs=0, check_processes=True, now=self.now)
            self.assertTrue(debug_inc3.exists())
            self.assertFalse(peel_inc.exists())
            self.assertEqual(root_busy["incremental"]["removed"], 1)

    def test_prune_spare_removes_idle_oversized_cache_and_spares_locked_one(self):
        import fcntl
        coord = self.target / "check-coordinator"
        coord.mkdir()
        (coord / "isolated").touch()
        spare = coord / "build"
        _touch(spare / "debug" / "deps" / "libx.rlib", b"c" * 100, self.now)

        small = budget.prune_spare(self.target, max_bytes=100)
        self.assertEqual(small["removed"], 0)
        self.assertTrue(spare.exists())

        with (coord / "isolated").open("a+b") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            busy = budget.prune_spare(self.target, max_bytes=10)
            self.assertEqual(busy["skipped"], "in_use")
            self.assertTrue(spare.exists())

        dry = budget.prune_spare(self.target, max_bytes=10, dry_run=True)
        self.assertEqual(dry["bytes_freed"], 100)
        self.assertTrue(spare.exists())

        removed = budget.prune_spare(self.target, max_bytes=10)
        self.assertEqual((removed["removed"], removed["bytes_freed"]), (1, 100))
        self.assertFalse(spare.exists())

    def test_scan_multiple_parents_deduplicates_and_survives_permission_error(self):
        old = self.now - 10 * 3600
        parent_a = self.root / "parent-a"
        parent_b = self.root / "parent-b"
        repo_a = parent_a / "repo-a"
        repo_b = parent_b / "repo-b"
        for repo, payload in ((repo_a, b"a" * 100), (repo_b, b"b" * 200)):
            (repo / "Cargo.toml").parent.mkdir(parents=True, exist_ok=True)
            (repo / "Cargo.toml").write_text("[workspace]\n")
            inc = repo / "target" / "debug" / "incremental" / "stale"
            _touch(inc / "f", payload, old)
            _set_tree_mtime(inc, old)

        # Repeatable --scan-parent + duplicate parent should sweep each repo once.
        with patch.object(budget, "_running_commands", return_value=[]):
            report = budget.sweep_parent([parent_a, parent_b, parent_a], now=self.now, dry_run=True)
        self.assertEqual(len(report["repos"]), 2)
        self.assertEqual(report["bytes_freed"], 300)

        # Unreadable parent must be recorded in errors without blocking readable parents.
        orig_iterdir = Path.iterdir

        def fake_iterdir(path_self):
            if path_self == parent_a:
                raise PermissionError(1, "Operation not permitted", str(path_self))
            return orig_iterdir(path_self)

        with patch.object(Path, "iterdir", fake_iterdir), patch.object(budget, "_running_commands", return_value=[]):
            partial = budget.sweep_parent([parent_a, parent_b], now=self.now, dry_run=False)
        self.assertEqual(len(partial["repos"]), 1)
        self.assertEqual(partial["bytes_freed"], 200)
        self.assertEqual(len(partial["errors"]), 1)
        self.assertEqual(partial["errors"][0]["parent"], str(parent_a))
        self.assertFalse((repo_b / "target" / "debug" / "incremental" / "stale").exists())
        self.assertTrue((repo_a / "target" / "debug" / "incremental" / "stale").exists())

    def test_worktrees_flag_discovers_and_sweeps_git_worktrees(self):
        old = self.now - 10 * 3600
        env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        main_repo = self.root / "repos" / "main-repo"
        wt_repo = self.root / "worktrees" / "wt-1"
        main_repo.mkdir(parents=True)
        (main_repo / "Cargo.toml").write_text('[package]\nname="demo"\nversion="0.1.0"\nedition="2021"\n')
        subprocess.run(["git", "init", "-q"], cwd=main_repo, env=env, check=True)
        subprocess.run(["git", "add", "."], cwd=main_repo, env=env, check=True)
        subprocess.run(
            ["git", "-c", "user.name=test", "-c", "user.email=t@example.test",
             "-c", "commit.gpgsign=false", "commit", "-qm", "init"],
            cwd=main_repo, env=env, check=True,
        )
        subprocess.run(
            ["git", "worktree", "add", "-q", "-b", "wt-branch", str(wt_repo)],
            cwd=main_repo, env=env, check=True,
        )

        main_inc = main_repo / "target" / "debug" / "incremental" / "stale-main"
        _touch(main_inc / "f", b"m" * 150, old)
        _set_tree_mtime(main_inc, old)
        wt_inc = wt_repo / "target" / "debug" / "incremental" / "stale-wt"
        _touch(wt_inc / "f", b"w" * 250, old)
        _set_tree_mtime(wt_inc, old)

        discovered = budget.git_worktree_targets(main_repo)
        self.assertEqual(
            {p.resolve() for p in discovered},
            {(main_repo / "target").resolve(), (wt_repo / "target").resolve()},
        )

        # CLI --scan-parent + --worktrees deduplicates and sweeps both main and worktree.
        buf = io.StringIO()
        argv = [
            "target_budget.py",
            "--scan-parent", str(self.root / "repos"),
            "--scan-parent", str(self.root / "worktrees"),
            "--worktrees",
            "--dry-run",
        ]
        with (
            patch("sys.argv", argv),
            patch.object(budget, "_running_commands", return_value=[]),
            patch.object(budget.time, "time", return_value=self.now),
            contextlib.redirect_stdout(buf),
        ):
            code = budget.main()
        self.assertEqual(code, 0)
        report = json.loads(buf.getvalue())
        self.assertEqual(len(report["repos"]), 2)
        self.assertEqual(report["bytes_freed"], 400)

        # CLI --worktrees alone from cwd sweeps both main and worktree.
        buf2 = io.StringIO()
        with (
            contextlib.chdir(main_repo),
            patch("sys.argv", ["target_budget.py", "--worktrees"]),
            patch.object(budget, "_running_commands", return_value=[]),
            patch.object(budget.time, "time", return_value=self.now),
            contextlib.redirect_stdout(buf2),
        ):
            code = budget.main()
        self.assertEqual(code, 0)
        report2 = json.loads(buf2.getvalue())
        self.assertEqual(len(report2["repos"]), 2)
        self.assertEqual(report2["bytes_freed"], 400)
        self.assertFalse(main_inc.exists())
        self.assertFalse(wt_inc.exists())

    def test_build_slot_defaults_cargo_incremental_to_zero_without_overriding_explicit_value(self):
        with contextlib.chdir(self.root):
            coordinator.ROOT.mkdir(parents=True, exist_ok=True)
            report = {"isolated": True, "cache_gib": 16, "coordination": {}}
            env = {}
            with coordinator.build_slot(report, env):
                self.assertEqual(env["CARGO_INCREMENTAL"], "0")
            explicit = {"CARGO_INCREMENTAL": "1"}
            with coordinator.build_slot(report, explicit):
                self.assertEqual(explicit["CARGO_INCREMENTAL"], "1")


if __name__ == "__main__":
    unittest.main()
