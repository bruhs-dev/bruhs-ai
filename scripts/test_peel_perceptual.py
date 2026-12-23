import json
from pathlib import Path
import tempfile
import unittest

import numpy as np
from PIL import Image, ImageDraw

from peel_perceptual import evaluate, failures, measure, repeat_reference, scenes


class PerceptualTests(unittest.TestCase):
    def fixture(self, scale, base, ink):
        frame = Image.new("RGBA", (200 * scale, 160 * scale), (base, base, base))
        pen = ImageDraw.Draw(frame)
        pen.rectangle((10*scale, 10*scale, 90*scale, 40*scale), fill=(240, 115, 39))
        pen.rectangle((55*scale, 65*scale, 56*scale-1, 79*scale-1), fill=(ink, ink, ink))
        pen.text((65*scale, 100*scale), "Save changes", font_size=12*scale, fill=(ink, ink, ink))
        return frame

    def test_neutral_rounding_is_not_a_failure(self):
        for scale in (2, 3):
            for base in (0, 20, 240):
                frame = self.fixture(scale, base, 191)
                rounded = np.asarray(frame).copy()
                rounded[:, :, :3] += 1
                self.assertFalse(failures(measure(frame, Image.fromarray(rounded), scale)))

    def test_local_defects_cannot_hide_in_an_unchanged_background(self):
        for scale in (2, 3):
            for base, ink in ((20, 220), (240, 32)):
                frame = self.fixture(scale, base, ink)
                for defect in ("caret", "color", "glyph", "shift", "line"):
                    with self.subTest(scale=scale, base=base, defect=defect):
                        changed = frame.copy()
                        pen = ImageDraw.Draw(changed)
                        if defect == "caret":
                            pen.rectangle((55*scale, 65*scale, 56*scale, 79*scale),
                                          fill=(base, base, base))
                        if defect == "color":
                            pen.rectangle((10*scale, 10*scale, 90*scale, 40*scale),
                                          fill=(40, 165, 70))
                        if defect == "glyph":
                            pen.rectangle((65*scale, 100*scale, 72*scale, 115*scale),
                                          fill=(base, base, base))
                        if defect == "shift":
                            changed.paste(frame.crop((60*scale, 95*scale, 175*scale, 125*scale)),
                                          (61*scale, 95*scale))
                        if defect == "line":
                            pen.line((35*scale, 130*scale, 135*scale, 130*scale), fill=(128, 128, 128))
                        result = measure(frame, changed, scale)
                        self.assertTrue(any(k.startswith("local_") for k in failures(result)))
                        if defect == "color":
                            self.assertIn("local_delta_e", failures(result))
                        if defect == "caret":
                            x, y = result["delta_e_xy"]
                            self.assertTrue(x <= 55 < x+12 and y <= 72 < y+12)

    def test_invalid_frames_are_rejected(self):
        frame = self.fixture(2, 20, 225)
        with self.assertRaises(ValueError):
            measure(frame, frame.crop((1, 0, 400, 320)), 2)
        with self.assertRaises(ValueError):
            measure(frame, Image.new("RGBA", frame.size), 2)

    def test_keyboard_compare_uses_one_reference_for_both_scroller_styles_and_offline(self):
        run = Path("capture")
        actual = {name: (left, right, scale) for name, left, right, scale in scenes(run)
                  if name.split("/")[-1] == "keyboard"}
        expected = {}
        for folder in ("peel", "general-Always", "general-WhenScrolling"):
            key = "keyboard" if folder == "peel" else f"{folder}/keyboard"
            expected[key] = run / "desktop/keyboard.png", run / folder / "keyboard.png", 2
        self.assertEqual(actual, expected)

    def test_reference_repeat_rejects_reuse_and_changed_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            left, right = Path(tmp) / "first", Path(tmp) / "second"
            for directory in (left, right):
                (directory / "desktop").mkdir(parents=True)
                (directory / "input.json").write_text(directory.name)
            with self.assertRaisesRegex(ValueError, "independent"):
                repeat_reference(left, left)
            with self.assertRaisesRegex(ValueError, "inputs differ"):
                repeat_reference(left, right)
            (right / "input.json").write_text("first")
            for name, path, *_ in scenes(left):
                if path.parent.name == "desktop" and not path.exists():
                    path.touch()
                    (right / "desktop" / path.name).hardlink_to(path)
            with self.assertRaisesRegex(ValueError, "Reused reference"):
                repeat_reference(left, right)

    def test_missing_scene_fails_closed(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            for ios in (False, True):
                cases = {name: {} for name, *_ in scenes(directory, ios)}
                cases.popitem()
                (directory / "report.json").write_text(json.dumps(cases))
                with self.assertRaisesRegex(ValueError, "complete capture"):
                    evaluate(directory, ios)

    def test_peel_repeat_requires_independent_images_and_identical_inputs(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            first, second = Path(tmp) / "a", Path(tmp) / "b"
            frame = self.fixture(2, 20, 225)
            for root in (first, second):
                (root / "peel").mkdir(parents=True)
                (root / "report.json").write_text(json.dumps({"chat": {"size": list(frame.size)}}))
                for fixture in ("input.json", "inline-input.json", "planning-ms.txt"):
                    (root / fixture).write_text("1")
                frame.save(root / "peel/chat.png")
            with patch("peel_perceptual.scenes", return_value=[
                    ("chat", first / "missing-reference.png", first / "peel/chat.png", 2)]):
                self.assertFalse(evaluate(first, repeat=second)["chat"]["failed"])
                changed = second / "peel/chat.png"
                ImageDraw.Draw(frame).rectangle((15, 15, 90, 70), fill=(225, 225, 225))
                frame.save(changed)
                self.assertTrue(evaluate(first, repeat=second)["chat"]["failed"])
                changed.unlink()
                changed.hardlink_to(first / "peel/chat.png")
                with self.assertRaisesRegex(ValueError, "Reused Peel"):
                    evaluate(first, repeat=second)
                (second / "planning-ms.txt").write_text("2")
                with self.assertRaisesRegex(ValueError, "inputs differ"):
                    evaluate(first, repeat=second)
