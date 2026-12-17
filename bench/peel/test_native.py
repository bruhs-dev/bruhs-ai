import json
from pathlib import Path
import tempfile
import unittest

import native


class NativeTrials(unittest.TestCase):
    def setUp(self):
        self.rows = [
            dict(iteration=i, warmup=i == 0, viewport_width=1280,
                 viewport_height=900, scale_factor=2, action="search-hit",
                 rows=1, dispatch_ms=i, handler_to_following_callback_ms=i + 2,
                 cpu=dict(thread_cpu_ms=i or 999, process_cpu_ms=i + 1,
                          energy_nj=None, gpu_utilisation_delta_raw=0,
                          physical_footprint_bytes=1024))
            for i in range(21)
        ]

    def check(self):
        return native.measure(self.rows, "search-hit", 100, 20, 1)

    def test_nearest_rank_excludes_warmup_and_marks_unavailable_counters(self):
        values = self.check()
        self.assertEqual(values["thread_cpu_ms"], 19)
        self.assertIsNone(values["gpu_utilisation_delta_raw"])
        self.assertIsNone(values["energy_nj"])

    def test_rejects_invalid_samples_even_during_warmup(self):
        for field in (dict(rows=2), dict(iteration=1), dict(scale_factor=1),
                      dict(action="clear-search"), dict(warmup=False)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                native.measure([{**self.rows[0], **field}, *self.rows[1:]],
                               "search-hit", 100, 20, 1)
        self.rows[-1]["cpu"]["process_cpu_ms"] = float("nan")
        with self.assertRaises(ValueError):
            self.check()

    def test_gpui_requires_the_expected_query_and_a_draw(self):
        for row in self.rows:
            row.update(validation=dict(sidebar_query="quartz", sidebar_visible=True,
                                       sidebar_order_ids=1), frames=[1])
        self.check()
        self.rows[1]["frames"] = []
        with self.assertRaises(ValueError):
            self.check()
        self.rows[1]["frames"] = [1]
        self.rows[1]["validation"]["sidebar_query"] = ""
        with self.assertRaises(ValueError):
            self.check()

    def test_rejects_debug_or_mixed_renderer_builds(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "cargo.jsonl"
            app = dict(reason="compiler-artifact", target=dict(name="appkit"),
                       executable=str(path), profile=dict(test=False, opt_level="3",
                                                          debug_assertions=False))
            path.write_text(json.dumps(app))
            self.assertEqual(native.artifacts(path, False), path)
            gpui = dict(reason="compiler-artifact", target=dict(name="gpui"), features=[])
            path.write_text(json.dumps(app) + "\n" + json.dumps(gpui))
            with self.assertRaises(ValueError):
                native.artifacts(path, False)
            app["profile"]["opt_level"] = "0"
            path.write_text(json.dumps(app))
            with self.assertRaises(ValueError):
                native.artifacts(path, False)
