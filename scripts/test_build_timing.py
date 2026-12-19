from pathlib import Path
import tempfile
import unittest

import build_timing


class BuildTimingTests(unittest.TestCase):
    def test_probe_restores_original_bytes_even_when_the_build_fails(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "lib.rs"
            path.write_bytes(b"pub fn kept() {}\n")
            with self.assertRaises(RuntimeError):
                with build_timing.probed(path, "7"):
                    self.assertIn(b"pub fn __build_timing_probe_7() -> u32", path.read_bytes())
                    raise RuntimeError("cargo failed")
            self.assertEqual(path.read_bytes(), b"pub fn kept() {}\n")

    def test_probe_removal_keeps_edits_made_during_the_build(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "lib.rs"
            path.write_bytes(b"pub fn kept() {}\n")
            with build_timing.probed(path, "8"):
                path.write_bytes(b"pub fn edited() {}\n" + path.read_bytes())
            self.assertEqual(path.read_bytes(), b"pub fn edited() {}\npub fn kept() {}\n")

    def test_summary_reports_median_and_relative_spread(self):
        summary = build_timing.summarize([{"seconds": s, "load": 1.0} for s in (10.0, 12.0, 11.0)])
        self.assertEqual((summary["median"], summary["min"], summary["max"]), (11.0, 10.0, 12.0))
        self.assertEqual(summary["spread"], 0.182)


if __name__ == "__main__":
    unittest.main()
