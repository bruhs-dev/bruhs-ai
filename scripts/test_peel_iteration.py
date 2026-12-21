import io
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from contextlib import redirect_stdout

import peel_affected as affected
import peel_cli
import peel_dev as dev
import peel_digest
import peel_gallery as live
import peel_latency as timing


class IterationTests(unittest.TestCase):
    def test_only_literal_layout_edits_are_hot(self):
        source = (Path(__file__).resolve().parents[1] / live.LAYOUT).read_text()
        mask, message = live.layout(source)
        self.assertTrue(message.startswith("layout "))
        for field in ["TITLE", "BUTTONS", "PADDING", "GAP", "CHOICES_FIRST", "SHOW_KEYS"]:
            line = next(s for s in source.splitlines() if s.startswith("pub const " + field + ":"))
            kind, value = line[:-1].split(" = ")
            replacement = {"true": "false", "false": "true"}.get(
                value, str(int(value) + 1) if value.isdecimal() else '"New title 🍊"'
            )
            updated = source.replace(line, kind + " = " + replacement + ";")
            self.assertEqual(live.layout(updated)[0], mask)
            self.assertNotEqual(live.layout(updated)[1], message)
        self.assertNotEqual(live.layout(source + "\nfn something() {}")[0], mask)
        self.assertIsNone(live.layout(source.replace('TITLE: &str = "', 'TITLE: &str = "\\n')))

    def test_unrelated_or_simultaneous_edits_go_to_cargo(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root).resolve() / "layout.rs"
            text = live.LAYOUT.read_text()
            path.write_text(timing.edit("view", text, True))
            active = {path: (live.layout, live.layout(text))}
            self.assertTrue(live.patch(active, [(1, path)]).startswith("layout "))
            self.assertIsNone(live.patch(active, [(1, path), (2, path.parent / "main.rs")]))
            path.write_text(text + "\nfn unrelated() {}")
            self.assertIsNone(live.patch(active, [(1, path)]))

    def test_live_rust_compiler_matches_native_rules_and_rejects_mixed_saves(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root).resolve()
            for name in ("rules.rs", "compile_rules.rs"):
                shutil.copyfile(live.EXAMPLE / name, folder / name)
            source = folder / "logic.rs"
            active = {source: (live.compile_logic, None)}
            batch = [(2, source)]
            source.write_text(timing.edit("logic", "", True))
            self.assertIsNone(live.patch(active, batch + [(2, folder / "rules.rs")]))
            changed = live.patch(active, batch)
            self.assertEqual(changed, "rules-v1 2 0 4294967295 1 0 4294967295 1 0 4294967295")
            with patch.object(live, "wasm_runner", return_value=None):
                self.assertEqual(live.patch(active, batch), changed)
            with patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "rustc")):
                with self.assertRaises(subprocess.CalledProcessError):
                    live.patch(active, batch)
            source.write_text(timing.edit("logic", "", False))
            self.assertNotEqual(live.patch(active, batch), changed)
            self.assertIsNone(live.patch({}, batch))

    def test_logic_budget_requires_a_visible_window_and_keeps_restarts_separate(self):
        stats = timing.summary(
            [
                dict(kind="logic", ms=150, warmup=False, window="offscreen"),
                dict(kind="restart", ms=1400, warmup=False, window="onscreen"),
            ]
        )
        self.assertFalse(stats["logic"]["passed"])
        self.assertEqual(stats["logic"]["count"], 1)
        self.assertFalse(stats["restart"]["passed"])
        self.assertEqual(timing.edit("logic", "", True), timing.edit("restart", "", True))

    def test_app_replacement_checks_every_draft_even_when_old_window_loses_focus(self):
        def state(b="B", focus="draft"):
            return "app1 " + json.dumps(dict(current="a", focus=focus, drafts={"a": "😀", "b": b}))

        self.assertTrue(live.compatible(state(), state()))
        self.assertFalse(live.compatible(state(), state(focus=None)))
        self.assertTrue(live.compatible(state(), state(focus=None), check_focus=False))
        self.assertFalse(live.compatible(state(), state("C", None), check_focus=False))
        self.assertFalse(live.compatible(state(), "v1 false 0 0 0 - "))

    def test_changes_select_component_suites_and_widen_for_shared_dependencies(self):
        self.assertEqual(affected.select([live.WORKSPACE]), ["preview"])
        self.assertEqual(affected.select(["crates/bruhs-peel/src/workspace_views/codec.rs"]), ["preview"])
        self.assertEqual(affected.select(["crates/bruhs-peel/src/chat/composer.rs"]), ["chat", "preview"])
        self.assertEqual(affected.select(["crates/bruhs-peel/src/dock/tasks.rs"]), ["dock", "preview"])
        self.assertEqual(affected.select([live.LAYOUT]), ["gallery"])
        self.assertEqual(affected.select([live.EXAMPLE / "inspect.rs"]), ["gallery", "preview"])
        self.assertEqual(
            affected.select(["crates/peel/src/runtime.rs", "crates/bruhs-peel/src/chat/composer.rs"]),
            ["app", "gallery", "runtime", "ui"],
        )
        self.assertEqual(affected.select(["CONTRIBUTING.md"]), [])
        with redirect_stdout(io.StringIO()), patch.object(affected.subprocess, "run") as run:
            self.assertEqual(peel_cli.cli(["test", "--affected", "--plan", str(live.LAYOUT)]), 0)
            run.assert_not_called()

    def test_cache_maintenance_is_shared_and_retries_after_failure(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(dev, "trim_cache") as trim:
            root = Path(tmp)
            cache = root / "build"
            trim.side_effect = OSError("busy")
            with self.assertRaises(OSError):
                dev.maintain_cache(root, cache)
            trim.side_effect = None
            dev.maintain_cache(root, cache)
            dev.maintain_cache(root, cache)
            self.assertEqual(trim.call_count, 2)
            os.utime(root / "cache-checked", (0, 0))
            dev.maintain_cache(root, cache)
            self.assertEqual(trim.call_count, 3)

    def test_cache_pressure_keeps_recent_units_and_counts_hard_links_once(self):
        with tempfile.TemporaryDirectory() as root:
            cache = Path(root)
            old = cache / "debug/incremental/a"
            new = cache / "debug/incremental/b"
            for item in [old, new]:
                item.mkdir(parents=True)
                (item / "state").write_bytes(b"12345")
            os.utime(old, (0, 0))
            binary = cache / "binary"
            binary.write_bytes(b"12345")
            os.link(binary, cache / "alias")
            dev.trim_cache(cache, 15)
            self.assertTrue(old.exists())
            dev.trim_cache(cache, 13)
            self.assertFalse(old.exists())
            self.assertTrue(new.exists())
            self.assertTrue(binary.exists())

    def test_latency_distinguishes_warmup_and_nearest_rank_budgets(self):
        rows = [dict(kind="style", ms=500, warmup=True)]
        rows += [dict(kind="style", ms=x, warmup=False) for x in range(1, 21)]
        rows += [dict(kind="view", ms=99, warmup=False), dict(kind="logic", ms=500, warmup=False)]
        stats = timing.summary(rows)
        self.assertEqual(stats["style"]["p95"], 19)
        self.assertEqual(stats["style"]["p99"], 20)
        self.assertFalse(stats["style"]["passed"])
        self.assertTrue(stats["view"]["passed"])
        self.assertFalse(stats["logic"]["passed"])

    def test_measurement_edits_use_the_watcher_payloads(self):
        for kind, source, parse in [("style", live.SOURCE, live.tokens), ("view", live.LAYOUT, live.layout)]:
            text = source.read_text()
            edited = timing.edit(kind, text, True)
            self.assertEqual(parse(text)[0], parse(edited)[0])
            self.assertNotEqual(parse(edited)[1], parse(timing.edit(kind, edited, False))[1])

    @unittest.skipUnless(sys.platform == "darwin", "kqueue is the macOS live edit fast path")
    def test_vnode_detects_edits_and_reattaches_after_atomic_replace(self):
        import queue
        import threading
        import peel_watch

        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "layout.rs"
            path.write_text("before")
            pending = queue.Queue()
            stop, ready = threading.Event(), threading.Event()
            worker = threading.Thread(target=peel_watch.direct, args=([path], pending, stop, ready))
            worker.start()
            try:
                self.assertTrue(ready.wait(2))
                path.write_text("first")
                self.assertIn((2, str(path)), pending.get(timeout=2))
                temp = path.with_suffix(".tmp")
                temp.write_text("second")
                temp.replace(path)
                self.assertIn((2, str(path)), pending.get(timeout=2))
            finally:
                stop.set()
                worker.join(timeout=2)
            self.assertFalse(worker.is_alive())

    @unittest.skipUnless(sys.platform == "darwin", "ScreenCaptureKit is macOS only")
    def test_probe_skips_empty_window_bounds_during_restart(self):
        with tempfile.TemporaryDirectory() as root:
            check = Path(root) / "main.swift"
            check.write_text(
                """import Foundation
precondition(Probe.captureSize(.zero) == nil)
precondition(Probe.captureSize(CGRect(x: 0, y: 0, width: 760, height: 0)) == nil)
let size = Probe.captureSize(CGRect(x: 968, y: 33, width: 760, height: 642))
precondition(size?.width == 190 && size?.height == 160)
"""
            )
            binary = Path(root) / "check"
            subprocess.run(
                ["swiftc", "-DPEEL_FRAME_TEST", "scripts/peel_frame.swift", check, "-o", binary],
                check=True,
            )
            subprocess.run([binary], check=True)

    def test_offscreen_frames_cannot_pass_visible_budgets(self):
        rows = [dict(kind="view", ms=3, warmup=False, window="offscreen")]
        self.assertFalse(timing.summary(rows)["view"]["passed"])

    def test_cross_host_comparison_includes_every_file(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            for name in peel_cli.FILES:
                (root / name).write_bytes(b"baseline")
            reference = peel_digest.digest(root)
            for name in peel_cli.FILES:
                (root / name).write_bytes(b"edited")
                self.assertNotEqual(peel_digest.digest(root), reference)
                (root / name).write_bytes(b"baseline")
