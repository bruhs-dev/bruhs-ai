import contextlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, patch

import peel_cli as cli
import peel_gallery as live


class GalleryTests(unittest.TestCase):
    def test_live_styles_only_accept_literal_changes_from_the_shared_source(self):
        text = (Path(__file__).resolve().parents[1] / live.SOURCE).read_text()
        mask, values = live.tokens(text)
        self.assertEqual(len(values.split()), 24)
        for name in live.SIZES:
            original = next(line for line in text.splitlines() if line.startswith(f"pub const {name}:"))
            edited = text.replace(original, f"pub const {name}: u16 = 23;")
            new_mask, new_values = live.tokens(edited)
            self.assertEqual(new_mask, mask)
            self.assertNotEqual(new_values, values)
        color = values.split()[1]
        changed = text.replace(f"0x{color}", "0x010203", 1)
        self.assertEqual(live.tokens(changed)[0], mask)
        self.assertEqual(live.tokens(changed)[1].split()[1], "010203")
        self.assertNotEqual(live.tokens(text + "\nconst EXTRA: bool = true;")[0], mask)
        self.assertIsNone(live.tokens(text.replace(f"0x{color}", "0xZZZZZZ", 1)))

    def test_failed_build_or_rejected_snapshot_keeps_the_old_window(self):
        previous = Mock()
        previous.child.poll.return_value = None
        previous.snapshot.return_value = "v1 true 180 1 2 draft 4869"
        with tempfile.TemporaryDirectory() as temp, patch.object(
            cli.peel_dev, "build_environment", return_value=contextlib.nullcontext(({}, 0))
        ):
            folder = Path(temp)
            build = Mock(side_effect=subprocess.CalledProcessError(1, "cargo"))
            with self.assertRaises(subprocess.CalledProcessError):
                live.rebuild(build, previous, folder)
            previous.snapshot.assert_not_called()
            previous.close.assert_not_called()
            with patch.object(live.shutil, "copy2"), patch.object(live, "Preview") as start:
                build = Mock(return_value=folder / "gallery")
                start.side_effect = ValueError("incompatible snapshot")
                with self.assertRaises(ValueError):
                    live.rebuild(build, previous, folder)
                previous.close.assert_not_called()
                start.side_effect = None
                self.assertIs(live.rebuild(build, previous, folder), start.return_value)
                start.assert_called_with(folder / "gallery", previous.snapshot.return_value)
                previous.close.assert_called_once()

    def test_replacement_must_preserve_draft_offset_and_reported_focus(self):
        saved = "v1 true 180 1 2 draft 4869"
        self.assertTrue(live.compatible(saved, saved))
        self.assertFalse(live.compatible(saved, saved.replace("180", "0")))
        self.assertFalse(live.compatible(saved, saved.replace("draft", "clear")))
        self.assertFalse(live.compatible(saved, saved + "21", check_focus=False))
        self.assertTrue(live.compatible(saved.replace("draft", "-"), saved))
        self.assertTrue(live.compatible(saved, saved.replace("draft", "-"), check_focus=False))

    def test_keystroke_during_launch_preserves_original_process(self):
        old = Mock()
        old.child.poll.return_value = None
        original = "v1 true 180 1 2 draft 4869"
        old.snapshot.side_effect = [original, original + "21"]
        with patch.object(
            cli.peel_dev, "build_environment", return_value=contextlib.nullcontext(({}, 0))
        ), patch.object(live.shutil, "copy2"), patch.object(live, "Preview") as start:
            with self.assertRaisesRegex(ValueError, "changed during launch"):
                live.rebuild(Mock(return_value=Path("gallery")), old, Path("copy"))
        old.close.assert_not_called()
        start.return_value.close.assert_called_once()

    def test_baseline_checks_pixels_and_control_tree_and_never_overwrites_itself(self):
        with tempfile.TemporaryDirectory() as temp:
            actual = Path(temp) / "actual"
            expected = Path(temp) / "expected"
            for directory in (actual, expected):
                directory.mkdir()
                for name in cli.FILES:
                    (directory / name).write_bytes(b"same")
            cli.compare(actual, expected)
            for name in cli.FILES:
                (actual / name).write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, name):
                    cli.compare(actual, expected)
                self.assertEqual((expected / name).read_bytes(), b"same")
                (actual / name).write_bytes(b"same")
            with patch.object(cli, "OUT", expected), self.assertRaisesRegex(ValueError, "baseline separate"):
                cli.cli(["check", "--baseline", str(expected)])

    def test_check_runs_tests_and_enforces_the_median_budget(self):
        with patch.object(
            cli.peel_dev, "build_environment", return_value=contextlib.nullcontext(({}, 0))
        ), patch.object(cli, "build") as build, patch.object(cli, "compare") as compare, patch.object(
            cli, "measure", side_effect=[10.0, 90.0, 11.0]
        ), contextlib.redirect_stdout(
            io.StringIO()
        ):
            with self.assertRaisesRegex(ValueError, "exceeded"):
                cli.cli(["check", "--budget-ms", "10.5"])
            build.assert_called_once_with({}, native=False, tests=True)
            self.assertEqual(compare.call_count, 2)
        for value in ("nan", "inf", "0"):
            with self.assertRaisesRegex(ValueError, "finite"):
                cli.cli(["bench", "--budget-ms", value])

    def test_native_gallery_build_does_not_pull_in_the_desktop_or_gpui(self):
        with patch.object(
            subprocess, "check_output", return_value='{"executable":"example","target":{"name":"gallery"}}'
        ) as cargo:
            self.assertEqual(cli.build({}, native=True), Path("example"))
            command = cargo.call_args.args[0]
            self.assertIn("bruhs-ui", command)
            self.assertIn("peel/native", command)
            self.assertNotIn("gallery-capture", command)
            self.assertNotIn("fontations", " ".join(command))
            self.assertEqual(command[-len(live.NATIVE_FLAGS) :], live.NATIVE_FLAGS)
            self.assertNotIn("bruhs-desktop", command)
            self.assertNotIn("gpui", " ".join(command))
