import json
from pathlib import Path
import tempfile
import unittest

from peel_reply_report import PHASES, summarize


class ReplyReportTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "reply.log"
        self.records = [
            "REPLY " + json.dumps(dict(renderer="session", count=100, phase=phase,
                                       sample=sample, us=sample or 999, paragraphs=0))
            for sample in range(22) for phase in PHASES
        ]

    def test_serial_libtest_prefix_and_warmup(self):
        self.path.write_text("test chat::paired_reply_cost ... " + "\n".join(self.records))
        result = summarize([self.path])
        self.assertEqual(len(result), len(PHASES))
        self.assertEqual(result[0]["n"], 21)
        self.assertEqual(result[0]["us"], dict(p50=11, p95=20, p99=21))

    def test_incomplete_and_duplicate_phases_fail(self):
        for lines in (self.records[:-1], self.records + self.records[-1:]):
            self.path.write_text("\n".join(lines))
            with self.assertRaises(ValueError):
                summarize([self.path])

    def test_native_first_display_and_tool_budget(self):
        records = [
            dict(renderer=renderer, count=count, phase=phase, sample=sample,
                 us=50000 if phase == "initial" else 8000, lines=1)
            for renderer in ("appkit-reader", "appkit-follow")
            for count in (100, 1000, 10000)
            for sample in range(3)
            for phase in ("initial", *PHASES)
        ]

        def run(rows):
            self.path.write_text("\n".join("REPLY " + json.dumps(r) for r in rows))
            return summarize([self.path], max_tool_ms=16.67)

        self.assertEqual(len(run(records)), 42)
        with self.assertRaisesRegex(ValueError, "initial"):
            run(records[1:])
        with self.assertRaisesRegex(ValueError, "appkit-follow"):
            run(records[:-21])
        records[-4]["us"] = 25000
        with self.assertRaisesRegex(ValueError, "appkit-follow 10000 output"):
            run(records)

    def test_matched_run_requires_every_mode_size_sample_and_counter(self):
        records = [
            dict(renderer=renderer, count=count, phase=phase, sample=sample, us=5,
                 **({"lines": 0} if renderer.startswith("appkit") else
                    {"paragraphs": 0, "source_bytes": 0, "layout_requests": 0}))
            for renderer in ("gpui", "session", "appkit-reader", "appkit-follow")
            for count in (100, 1000, 10000)
            for sample in range(3)
            for phase in PHASES
        ]

        def run(rows, n=2):
            self.path.write_text("\n".join("REPLY " + json.dumps(r) for r in rows))
            return summarize([self.path], matched_samples=n)

        self.assertEqual(len(run(records)), 72)
        with self.assertRaisesRegex(ValueError, "appkit-follow"):
            run(records[:-18])
        with self.assertRaisesRegex(ValueError, "samples"):
            run(records, 3)
        del records[-1]["lines"]
        with self.assertRaisesRegex(ValueError, "lines"):
            run(records)
