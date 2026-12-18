import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import target_budget as budget


def _touch(path, content, mtime):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)
    os.utime(path, (mtime, mtime))


class TargetBudgetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.target = Path(temp.name) / "target"
        self.target.mkdir()
        self.now = 1_700_000_000.0

    def test_prune_runs_keeps_newest_active_recent_and_coverage_build(self):
        old = self.now - 7200
        recent = self.now - 300
        # 5 old checks runs + 1 active old + 1 recent + 1 coverage-build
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
        # checks: newest 2 are checks-recent and checks-old-4; active is protected; 0..3 removed (4)
        # coverage: newest 2 are run-3 and run-2; coverage-build excluded; run-0 and run-1 removed (2)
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
        # expired removed by age (500); remaining 1200 > 850, so mid_old (400) removed -> 800 <= 850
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

        # Older than the binaries, but it's a compiled library so must survive if non-libs suffice.
        old_lib = deps / "libtokio-abcdef.rlib"
        _touch(old_lib, b"l" * 700, self.now - 72 * 3600)

        # Total = 2100. Cap = 1300 -> need to free >= 800. Non-libs are 900 total (600 + 300).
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

    def test_sweep_target_respects_disable_flag_busy_cargo_and_coordinator_registry(self):
        coord = self.target / "check-coordinator"
        coord.mkdir()
        (coord / "checks-live.json").write_text("{}")
        live = self.target / "checks-live"
        _touch(live / "log", b"a" * 50, self.now - 9000)
        os.utime(live, (self.now - 9000, self.now - 9000))

        with patch.dict(os.environ, {"BRUHS_TARGET_SWEEP": "0"}):
            disabled = budget.sweep_target(self.target, now=self.now)
            self.assertEqual(disabled["skipped"], "disabled")

        inc = self.target / "debug" / "incremental" / "stale"
        _touch(inc / "f", b"b" * 100, self.now - 10 * 3600)
        os.utime(inc, (self.now - 10 * 3600, self.now - 10 * 3600))

        with patch.object(budget, "_cargo_busy_for", return_value=True):
            busy = budget.sweep_target(self.target, keep_runs=0, check_processes=True, now=self.now)
            self.assertEqual(busy["skipped"], "cargo_busy")
            self.assertTrue(inc.exists())
            self.assertTrue(live.exists())

        with patch.object(budget, "_cargo_busy_for", return_value=False):
            cleaned = budget.sweep_target(self.target, keep_runs=0, check_processes=True, now=self.now)
            self.assertEqual(cleaned["incremental"]["removed"], 1)
            self.assertFalse(inc.exists())
            self.assertTrue(live.exists())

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


if __name__ == "__main__":
    unittest.main()
