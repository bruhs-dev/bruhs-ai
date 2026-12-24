import contextlib
import io
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import peel_chat
import peel_screens


class CaptureMethodTests(unittest.TestCase):
    def choose(self, code, requested=None):
        self.warning = io.StringIO()
        with (patch("peel_screens.subprocess.run",
                    return_value=SimpleNamespace(returncode=code, stderr="Window capture unavailable: test")) as run,
              contextlib.redirect_stderr(self.warning)):
            method = peel_screens.capture_method(Path("PeelChecks.app"), requested)
        self.checks = run.call_args_list
        return method

    def test_a_passing_check_uses_the_window(self):
        self.assertEqual(self.choose(0), "window")
        self.assertEqual(self.checks[0].kwargs["env"]["PEEL_CAPTURE_WINDOW"], "1")
        self.assertEqual(self.warning.getvalue(), "")

    def test_a_failing_check_falls_back_and_says_so(self):
        self.assertEqual(self.choose(1), "drawing")
        self.assertIn("Do not compare", self.warning.getvalue())
        self.assertIn("unavailable: test", self.warning.getvalue())

    def test_a_requested_window_never_falls_back(self):
        with self.assertRaisesRegex(SystemExit, "unavailable: test"):
            self.choose(1, "window")

    def test_a_requested_drawing_needs_no_check(self):
        self.assertEqual(self.choose(1, "drawing"), "drawing")
        self.assertEqual(self.checks, [])
        self.assertEqual(peel_screens.capture_env("drawing")["PEEL_CAPTURE_WINDOW"], "0")


class LateSceneTests(unittest.TestCase):
    def run_scene(self, *logs):
        with (patch("peel_chat.capture", side_effect=logs) as capture,
              contextlib.redirect_stderr(io.StringIO())):
            try:
                peel_chat.candidate(None, None, True, ("wide", "dark", "live"), "window")
            finally:
                self.attempts = capture.call_count

    def test_a_late_scene_starts_again(self):
        self.run_scene(f"1s {peel_chat.LATE} 0s", None)
        self.assertEqual(self.attempts, 2)

    def test_it_gives_up_after_three_late_scenes(self):
        with self.assertRaises(ValueError):
            self.run_scene(*[peel_chat.LATE] * 3)
        self.assertEqual(self.attempts, 3)

    def test_other_failures_are_not_retried(self):
        with self.assertRaisesRegex(ValueError, "lost focus"):
            self.run_scene("lost focus", None)
        self.assertEqual(self.attempts, 1)

    def test_the_late_message_is_the_one_the_scene_prints(self):
        source = peel_screens.ROOT / "crates/bruhs-peel/examples/appkit/transcript/matched.rs"
        self.assertIn(peel_chat.LATE, source.read_text())


if __name__ == "__main__":
    unittest.main()
