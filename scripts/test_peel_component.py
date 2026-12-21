from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import peel_gallery as live
import peel_latency as timing
from peel_component import Component


class ComponentTests(unittest.TestCase):
    def test_app_latency_rejects_gallery_only_modes_before_opening_a_window(self):
        import peel_cli

        for kind in ("logic", "style", "view", "restart"):
            with self.assertRaisesRegex(ValueError, "component"):
                peel_cli.cli(["latency", "--screen", "chat", "--kind", kind])

    def test_compiled_component_responds_to_new_state_without_recompiling(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp).resolve() / "gallery"
            shutil.copytree(live.EXAMPLE, folder)
            source = folder / "component.rs"
            source.write_text(timing.edit("component", source.read_text(), True))
            active = {source: (live.compile_component, None)}
            batch = [(2, source)]
            self.assertIsNone(live.patch(active, batch + [(2, folder / "parts.rs")]))
            worker = live.patch(active, batch)
            self.addCleanup(worker.close)
            inputs = ["0 3 4 0 8", "1 12 3 0 12"]
            frames = [worker.render(data) for data in inputs]
            self.assertIn("\ttrue\t104\tCount   3", frames[0])
            self.assertIn("\tPrimary\tCount\ttrue\tAdd 4", frames[0])
            self.assertIn("\tfalse\t104\tCount   12", frames[1])
            self.assertIn("\tPrimary\tCount\tfalse\tAdd 3", frames[1])
            native = Component(source, None)
            self.addCleanup(native.close)
            self.assertEqual(frames, [native.render(data) for data in inputs])
            worker.close()
            self.assertIsNotNone(worker.child.poll())

    def test_module_that_needs_cargo_uses_normal_handoff(self):
        source = live.COMPONENT.resolve()
        with patch("peel_component.subprocess.run", side_effect=subprocess.CalledProcessError(1, "rustc")):
            self.assertIsNone(live.patch({source: (live.compile_component, None)}, [(2, source)]))

    def test_replacement_is_transactional(self):
        preview = live.Preview.__new__(live.Preview)
        preview.generation = 1
        previous = Mock()
        preview.workers = {"1": previous}
        preview.request = Mock(side_effect=["invalid", ValueError("no response"), "styled"])
        invalid, failed, valid = Mock(), Mock(), Mock()
        self.assertEqual(preview.install(invalid), "invalid")
        with self.assertRaises(ValueError):
            preview.install(failed)
        invalid.close.assert_called_once()
        failed.close.assert_called_once()
        previous.close.assert_not_called()
        self.assertEqual(preview.install(valid), "styled")
        previous.close.assert_called_once()
        self.assertEqual(preview.workers, {"4": valid})
        valid.close.assert_not_called()

    def test_worker_exit_cannot_leave_the_reader_waiting(self):
        worker = live.compile_component(live.COMPONENT)
        self.addCleanup(worker.close)
        worker.child.kill()
        worker.child.wait()
        with self.assertRaisesRegex(ValueError, "Component stopped"):
            worker.render("0 0 1 0 3")

    def test_component_budget_is_independent_of_literal_changes_and_restarts(self):
        rows = [
            dict(kind=kind, ms=ms, warmup=False, window="onscreen")
            for kind, ms in [("view", 80), ("component", 499), ("restart", 800)]
        ]
        results = timing.summary(rows)
        self.assertTrue(results["component"]["passed"])
        self.assertEqual(results["component"]["target"], 500)
        self.assertFalse(results["restart"]["passed"])

    def test_workspace_compiles_responsive_variants_without_any_workspace_input(self):
        with tempfile.TemporaryDirectory() as temp:
            _, files = timing.setup_workspace(Path(temp).resolve())
            source = files["component"]
            source.write_text(timing.edit("workspace", source.read_text(), True))
            active = {source: (live.compile_workspace, None)}
            self.assertIsNone(live.patch(active, [(2, source), (2, source.with_name("workspace_parts.rs"))]))
            frame = live.patch(active, [(2, source)])
            self.assertEqual(frame.split("\t")[3::18], ["true", "true", "false", "false"])
            native = Component(source, None, workspace=True)
            self.addCleanup(native.close)
            self.assertEqual(frame, native.render(""))

    def test_desktop_keeps_running_after_compile_failure_and_detaches(self):
        import peel_desktop

        child = Mock()
        child.poll.return_value = None
        change = [(2, live.WORKSPACE)]
        events = [[], [(2, "other.rs")], change, change]
        with patch.object(live, "compile_workspace", side_effect=[ValueError("bad edit"), "workspace-v1\t🍊"]):
            self.assertEqual(peel_desktop.watch_client(child, events), 0)
        child.stdin.write.assert_called_once_with("workspace-v1\t🍊\n".encode())
        child.stdin.flush.assert_called_once()
        child.stdin.close.assert_called_once()
        child.terminate.assert_not_called()
        child.stdout.read.assert_not_called()
