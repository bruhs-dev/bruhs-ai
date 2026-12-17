import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import engineering_perf as perf


OUTPUT = """launch 901000 4608
editing 510000 7100
scrolling 1650000 0
streaming 300000 4010
"""


def samples(*times, calls=10):
    return {"samples": [{"editing ms": n, "editing allocations": calls} for n in times]}


class BudgetTests(unittest.TestCase):
    def test_inventory_requires_all_scenarios_and_counts(self):
        metrics = perf.parse("peel", OUTPUT)
        self.assertEqual(len(metrics), 8)
        self.assertEqual(metrics["launch ms"], 0.901)
        self.assertEqual(metrics["scrolling allocations"], 0)
        for broken in [OUTPUT + "launch 1 1\n", OUTPUT.replace("editing", "other"),
                       OUTPUT.replace(" 7100", ""), OUTPUT.replace("901000", "0")]:
            with self.assertRaises(perf.Missing):
                perf.parse("peel", broken)

    def test_noise_does_not_mask_a_different_regression(self):
        old = samples(1, 1, 1, 1, 1)
        new = samples(1, 1, 4, 4, 4, calls=13)
        self.assertEqual(perf.evaluate(new, old, 20), "failed")
        self.assertEqual(new["noisy"], ["editing ms"])
        self.assertEqual(new["regressions"], ["editing allocations 10.000 → 13.000"])
        self.assertEqual(perf.evaluate(samples(1, 1, 3, 3, 3), old, 20), "noisy")
        self.assertEqual(perf.evaluate(samples(2, 2, 2, 2, 2), old, 20), "failed")
        self.assertEqual(perf.evaluate(samples(1, 1, 1, 1, 99), old, 20), "passed")

    def test_noise_cannot_hide_a_slowdown_beyond_the_entire_baseline(self):
        old = samples(1, 1, 1, 2, 2)
        new = samples(50, 50, 55, 60, 60)
        self.assertEqual(perf.evaluate(new, old, 20), "failed")
        self.assertEqual(new["noisy"], ["editing ms"])
        self.assertEqual(new["regressions"], ["editing ms 2.000 → 50.000 (all samples)"])
        close = samples(2.1, 2.2, 4, 4, 4)
        self.assertEqual(perf.evaluate(close, old, 20), "noisy")

    def test_one_scroll_allocation_fails_even_without_local_baseline(self):
        run = {"samples": [perf.parse("peel", OUTPUT) for _ in range(5)]}
        run["samples"][0]["scrolling allocations"] = 1
        self.assertEqual(perf.evaluate(run, None, 20), "failed")
        self.assertIn("warm scrolling must allocate zero times", run["regressions"])

    def test_missing_measurements_are_not_regressions(self):
        for rows in [[], [{"a": 1}] * 2, [{"a": 1}, {"b": 1}, {"a": 1}],
                     [{"a": float("nan")}] * 3, [{"a": -1}] * 3]:
            with self.assertRaises(perf.Missing):
                perf.summarize(rows)
        with self.assertRaises(perf.Missing):
            perf.evaluate(samples(1, 1, 1), {"samples": [{"b": 1}] * 3}, 20)

    def test_proof_requires_the_seeded_metric_to_regress(self):
        healthy = samples(1, 1, 1, 1, 1) | {"command": ["probe"], "max_slowdown": 20}
        for times, calls, outcome in [(1, 10, "failed"), (1, 15, "failed"), (51, 10, "proved")]:
            with patch.object(perf, "capture", return_value={"editing ms": times, "editing allocations": calls}):
                status, _ = perf.prove(Path("."), healthy, {})
                self.assertEqual(status, outcome)
                self.assertEqual(len(healthy["proof"]["samples"]), 5)

    def test_missing_framework_is_optional_only_for_an_unpinned_gate(self):
        with (tempfile.TemporaryDirectory() as tmp, patch.object(perf, "ROOT", Path(tmp)),
              patch.object(perf, "PEEL", Path(tmp) / "peel/src/lib.rs"),
              patch.object(perf, "begin", return_value=(Path(tmp), {})),
              patch.object(perf, "record") as record, patch.object(Path, "read_text", return_value="")):
            self.assertEqual(perf.main(["peel", "--gate"]), 0)
            self.assertEqual(record.call_args.args[2], "skipped")
            self.assertEqual(perf.main(["peel"]), 1)
            self.assertEqual(record.call_args.args[2], "missing")

    def test_gate_pin_requires_confirmation_and_cannot_move_on_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            identity = {"suite": "peel", "host": "local", "flags": ["-O"]}
            old = samples(1, 1, 1, 1, 1)
            old.update(identity=identity, status="baseline", sample_count=5, medians=old["samples"][0])
            baseline = root / "perf-first"
            baseline.mkdir()
            report = baseline / "report.json"
            report.write_text(json.dumps(old))
            pin = root / "budget-peel"
            outcomes = []

            def measure(suite, count, folder, entry, env):
                entry.update(samples(*timings))

            def record(folder, entry, status, summary):
                outcomes.append((status, entry))

            with (patch.object(perf, "ROOT", root), patch.object(perf, "PEEL", report),
                  patch.object(perf, "fingerprint", return_value=identity),
                  patch.object(perf, "measure", measure), patch.object(perf, "workspace", return_value={}),
                  patch.object(perf, "begin", side_effect=lambda kind: (root, {"source": {}})),
                  patch.object(perf, "record", record)):
                gate = ["peel", "--gate"]
                pin_args = ["peel", "--baseline", baseline.name, "--pin"]
                timings = [2] * 5
                self.assertEqual(perf.main(gate), 0)
                self.assertEqual(outcomes[-1][0], "baseline")
                self.assertEqual(perf.main(pin_args), 1)
                self.assertFalse(pin.exists())
                timings = [1] * 5
                self.assertEqual(perf.main(pin_args), 0)
                self.assertEqual(pin.read_text().strip(), baseline.name)
                timings = [1, 1, 3, 3, 3]
                self.assertEqual(perf.main(gate), 0)
                self.assertEqual(outcomes[-1][0], "noisy")
                timings = [2] * 5
                self.assertEqual(perf.main(gate), 1)
                self.assertEqual(outcomes[-1][0], "failed")
                self.assertIn("--baseline perf-first", outcomes[-1][1]["reproduce"])
                self.assertEqual(pin.read_text().strip(), baseline.name)
                for key in ("host", "flags", "suite"):
                    report.write_text(json.dumps(old | {"identity": identity | {key: "changed"}}))
                    self.assertEqual(perf.main(gate), 1)
                    self.assertEqual(outcomes[-1][0], "incompatible")
                report.write_text(json.dumps(old | {"samples": old["samples"][:-1]}))
                self.assertEqual(perf.main(gate), 1)
                self.assertEqual(outcomes[-1][0], "missing")
                pin.write_text("perf-absent")
                self.assertEqual(perf.main(gate), 1)
                self.assertEqual(outcomes[-1][0], "missing")
