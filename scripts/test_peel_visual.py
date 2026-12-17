from pathlib import Path
import tempfile
import unittest

from PIL import Image, ImageCms

from peel_visual import (check_composer_alignment, check_details, check_footer_alignment, check_inline, check_inline_alignment,
                         check_panel_chat, check_panel_resize, check_resized_chat, check_rename,
                         check_review_git, check_review_numbers, check_snooze, compare)


class VisualTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.reference = Path(directory.name) / "reference.png"
        self.actual = self.reference.with_name("actual.png")
        self.image = Image.new("RGBA", (32, 1))
        for i in range(32):
            self.image.putpixel((i, 0), (i, 32, 64, 255))
        self.image.save(self.reference)

    def test_footer_alignment_rejects_a_missing_chevron_and_shifted_icon(self):
        base, trial = self.reference.parent, self.reference.parent / "trial"
        trial.mkdir()
        image = Image.new("RGB", (2560, 1800))
        for x in [36, 79, 297, 363, 433]:
            image.putpixel((x, 1752), (255, 255, 255))
        image.save(base / "redraw.png")
        image.save(trial / "redraw.png")
        check_footer_alignment(base, trial)
        for x, label in [(297, "app chevron"), (36, "app icon")]:
            sample = image.copy()
            sample.putpixel((x, 1752), (0, 0, 0))
            if x == 36:
                sample.putpixel((x - 3, 1752), (255, 255, 255))
            sample.save(trial / "redraw.png")
            with self.assertRaisesRegex(ValueError, label):
                check_footer_alignment(base, trial)

    def test_composer_alignment_requires_text_even_when_the_caret_is_visible(self):
        base, trial = self.reference.parent, self.reference.parent / "trial"
        trial.mkdir()
        image = Image.new("RGB", (2560, 1800))
        for xy in [(1267, 695), (895, 891), (895, 934), (835, 1133)]:
            image.putpixel(xy, (255, 255, 255))
        reference = image.copy()
        reference.paste("white", (821, 1039, 880, 1068))
        reference.save(base / "redraw.png")
        for dx, dy in [(0, 0), (3, 0), (0, -3), (0, 50)]:
            sample = image.copy()
            sample.paste("white", (821 + dx, 1039 + dy, 880 + dx, 1068 + dy))
            # AppKit antialiases the four corners of the insertion point.
            sample.paste("white", (818, 1035, 822, 1068))
            sample.paste("white", (819, 1034, 821, 1069))
            sample.save(trial / "redraw.png")
            if dx == dy == 0:
                check_composer_alignment(base, trial)
                self.assertNotEqual(reference.tobytes(), sample.tobytes())
            else:
                with self.assertRaisesRegex(ValueError, "draft prompt"):
                    check_composer_alignment(base, trial)

    def test_composer_alignment_checks_both_axes_and_missing_text(self):
        base, trial = self.reference.parent, self.reference.parent / "trial"
        trial.mkdir()
        image = Image.new("RGB", (2560, 1800))
        for xy in [(1267, 695), (895, 891), (895, 934), (821, 1039), (835, 1133)]:
            image.putpixel(xy, (255, 255, 255))
        image.save(base / "redraw.png")
        for dx, dy in [(2, -2), (3, 0), (0, -3), (0, 50)]:
            sample = image.copy()
            sample.putpixel((821, 1039), (0, 0, 0))
            sample.putpixel((821 + dx, 1039 + dy), (255, 255, 255))
            sample.save(trial / "redraw.png")
            if dx == 2:
                check_composer_alignment(base, trial)
            else:
                with self.assertRaisesRegex(ValueError, "draft prompt"):
                    check_composer_alignment(base, trial)

    def test_review_requires_only_the_matching_number_on_each_edit(self):
        folder = self.reference.parent
        image = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        path = folder / "review-open.png"
        image.save(path)
        with self.assertRaisesRegex(ValueError, "heading"):
            check_review_numbers(folder)
        image.paste((31, 27, 23, 255), (1280, 296, 2560, 340))
        image.paste((42, 27, 25, 255), (1280, 340, 2560, 380))
        image.paste((27, 34, 22, 255), (1280, 380, 2560, 420))
        image.paste((240, 134, 130, 255), (1470, 340, 1510, 356))
        image.paste((120, 200, 104, 255), (1470, 380, 1510, 396))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "columns"):
            check_review_numbers(folder)
        ink = (194, 180, 167, 255)
        image.paste(ink, (1340, 340, 1348, 356))
        image.paste(ink, (1420, 380, 1428, 396))
        image.save(path)
        check_review_numbers(folder)
        image.paste((20, 18, 16, 255), (1280, 380, 1330, 408))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "background"):
            check_review_numbers(folder)
        image.paste((27, 34, 22, 255), (1280, 380, 1330, 408))
        image.paste((20, 18, 16, 255), (1280, 402, 2560, 420))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "height"):
            check_review_numbers(folder)
        image.paste((27, 34, 22, 255), (1280, 402, 2560, 420))
        image.paste(ink, (1420, 380, 1428, 405))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "Misaligned"):
            check_review_numbers(folder)
        image.paste((27, 34, 22, 255), (1420, 396, 1428, 405))
        image.paste(ink, (1340, 380, 1348, 396))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "columns"):
            check_review_numbers(folder)

    def test_review_git_requires_wrap_height_centered_label_and_rules(self):
        folder = self.reference.parent
        path = folder / "review-git.png"
        image = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        for start, end in [(296, 336), (612, 652)]:
            image.paste((42, 27, 25, 255), (1280, start, 2560, end))
        for start, end in [(336, 520), (652, 732)]:
            image.paste((27, 34, 22, 255), (1280, start, 2560, end))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "divider"):
            check_review_git(folder)
        image.paste((165, 155, 135, 255), (1780, 536, 2060, 556))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "rule"):
            check_review_git(folder)
        image.paste((45, 40, 36, 255), (1306, 545, 1760, 547))
        image.paste((45, 40, 36, 255), (2080, 545, 2534, 547))
        image.save(path)
        check_review_git(folder)
        image.paste((20, 18, 16, 255), (1280, 296, 2560, 336))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "edit"):
            check_review_git(folder)
        image.paste((42, 27, 25, 255), (1280, 296, 2560, 336))
        image.paste((20, 18, 16, 255), (1280, 512, 2560, 520))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "edit"):
            check_review_git(folder)

    def test_resized_chat_checks_both_gutters_and_inline_action(self):
        folder = self.reference.parent
        image = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        image.paste((40, 35, 30, 255), (536, 750, 1240, 1100))
        image.paste((220, 104, 26, 255), (820, 894, 960, 950))
        path = folder / "panel-resized.png"
        image.save(path)
        with self.assertRaisesRegex(ValueError, "gutters"):
            check_resized_chat(folder)
        image.paste((30, 26, 23, 255), (536, 1116, 1240, 1316))
        image.save(path)
        check_resized_chat(folder)
        image.paste((40, 35, 30, 255), (820, 894, 960, 950))
        image.save(path)
        with self.assertRaisesRegex(ValueError, "resized sign-in"):
            check_resized_chat(folder)

    def test_panel_resize_rejects_a_stale_frame_and_partial_divider(self):
        folder = self.reference.parent
        def save(name, edge, bottom):
            page = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
            page.paste((34, 30, 25, 255), (edge, 0, edge + 2, bottom))
            page.save(folder / f"{name}.png")
        save("panel-tasks", 1480, 1800)
        save("panel-resized", 1280, 1800)
        check_panel_resize(folder)
        for edge, bottom in [(1480, 1800), (1280, 1290), (1279, 1800)]:
            save("panel-resized", edge, bottom)
            with self.assertRaisesRegex(ValueError, "Missing divider"):
                check_panel_resize(folder)

    def test_panel_chat_rejects_stacked_actions_and_changed_gutters(self):
        folder = self.reference.parent
        image = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        image.paste((40, 35, 30, 255), (536, 839, 1440, 1006))
        action = (1030, 898, 1140, 940)
        image.paste((212, 107, 44, 255), action)
        for name in ("panel-launcher", "panel-tasks"):
            image.save(folder / f"{name}.png")
        check_panel_chat(folder)
        image.paste((40, 35, 30, 255), action)
        image.save(folder / "panel-tasks.png")
        with self.assertRaisesRegex(ValueError, "inline sign-in"):
            check_panel_chat(folder)
        image.paste((40, 35, 30, 255), (520, 805, 1456, 1037))
        image.save(folder / "panel-tasks.png")
        with self.assertRaisesRegex(ValueError, "gutters"):
            check_panel_chat(folder)

    def test_inline_capture_requires_activity_and_a_stationary_conversation(self):
        folder = self.reference.parent
        page = Image.new("RGBA", (3440, 1800), (20, 18, 16, 255))
        page.save(folder / "inline-hidden.png")
        page.paste((50, 45, 40, 255), (2848, 192, 3408, 448))
        for y in (226, 308, 394):
            page.save(folder / "show-sidebar.png")
            with self.assertRaisesRegex(ValueError, "Missing inline details"):
                check_inline(folder)
            page.paste((220, 200, 180, 255), (2910, y, 3100, y + 10))
        page.save(folder / "show-sidebar.png")
        with self.assertRaisesRegex(ValueError, "Missing active details toggle"):
            check_inline(folder)
        page.paste((69, 39, 17, 255), (3232, 16, 3288, 72))
        page.save(folder / "show-sidebar.png")
        check_inline(folder)
        candidate = folder / "candidate"
        candidate.mkdir()
        (candidate / "inline-hidden.png").write_bytes((folder / "inline-hidden.png").read_bytes())
        shifted = page.copy()
        shifted.paste((50, 45, 40, 255), (2910, 394, 2924, 404))
        shifted.save(candidate / "show-sidebar.png")
        with self.assertRaisesRegex(ValueError, "Misaligned inline title in row 3"):
            check_inline_alignment(folder, candidate)
        page.putpixel((1700, 1100), (100, 100, 100, 255))
        page.save(folder / "show-sidebar.png")
        with self.assertRaisesRegex(ValueError, "moved the conversation"):
            check_inline(folder)

    def test_details_capture_needs_both_rows_below_the_toolbar(self):
        folder = self.reference.parent
        card = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        card.save(folder / "show-sidebar.png")
        card.paste((50, 45, 40, 255), (1968, 192, 2528, 444))
        for y in (226, 308):
            card.save(folder / "thread-details.png")
            with self.assertRaisesRegex(ValueError, "Missing Thread details row"):
                check_details(folder)
            card.paste((220, 200, 180, 255), (2030, y, 2220, y + 10))
        card.save(folder / "thread-details.png")
        check_details(folder)
        card.putpixel((2200, 170), (50, 45, 40, 255))
        card.save(folder / "thread-details.png")
        with self.assertRaisesRegex(ValueError, "surrounding workspace"):
            check_details(folder)

    def test_rename_must_show_an_editor_and_keep_the_timestamp_and_count(self):
        folder = self.reference.parent
        page = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
        page.save(folder / "show-sidebar.png")
        page.save(folder / "rename.png")
        with self.assertRaisesRegex(ValueError, "Missing inline"):
            check_rename(folder)
        page.paste((220, 80, 20, 255), (38, 330, 380, 370))
        page.save(folder / "rename.png")
        check_rename(folder)
        for point in [(412, 350), (90, 1750)]:
            changed = page.copy()
            changed.putpixel(point, (255, 255, 255, 255))
            changed.save(folder / "rename.png")
            with self.assertRaisesRegex(ValueError, "outside"):
                check_rename(folder)

    def test_snooze_captures_need_a_visible_form_and_an_undimmed_menu(self):
        folder = self.reference.parent
        page = Image.new("RGBA", (100, 80), (20, 18, 16, 255))
        page.save(folder / "show-sidebar.png")
        page.save(folder / "snooze-custom.png")
        menu = page.copy()
        menu.paste((68, 58, 44, 255), (12, 10, 38, 32))
        menu.save(folder / "snooze-options.png")
        with self.assertRaisesRegex(ValueError, "Missing custom"):
            check_snooze(folder)
        page.paste((47, 41, 34, 255), (30, 30, 70, 50))
        page.save(folder / "snooze-custom.png")
        check_snooze(folder)
        menu.paste((12, 10, 9, 255), (60, 0, 100, 80))
        menu.save(folder / "snooze-options.png")
        with self.assertRaisesRegex(ValueError, "empty workspace"):
            check_snooze(folder)

    def test_profile_comparison_keeps_strict_raw_counts(self):
        profile = ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes()
        self.image.putpixel((1, 0), (9, 32, 64, 255))
        self.image.putpixel((2, 0), (11, 32, 64, 255))
        self.image.save(self.actual, icc_profile=profile)
        result = compare(self.reference, self.actual, check_profiles=True)
        self.assertEqual(result["different"], 2)
        self.assertEqual(result["over_8"], 1)
        self.assertEqual(result["srgb_over_8"], 1)

    def test_invalid_profile_is_not_silently_assumed_srgb(self):
        self.image.save(self.actual, icc_profile=b"invalid profile")
        with self.assertRaisesRegex(ValueError, "ICC"):
            compare(self.reference, self.actual, check_profiles=True)

    def test_composer_compares_fixed_regions_and_rejects_a_shifted_banner(self):
        def save(path, top):
            image = Image.new("RGBA", (2560, 1800), (20, 18, 16, 255))
            image.paste((61, 57, 53, 255), (830, top, 2226, top + 2))
            for i in range(32):
                image.putpixel((810 + i, top + 45), (i, 32, 64, 255))
            if path == self.actual:
                image.putpixel((792, top - 1), (255, 0, 0, 255))
                image.putpixel((2263, top + 349), (255, 0, 0, 255))
            image.save(path)

        save(self.reference, 857)
        save(self.actual, 811)
        result = compare(self.reference, self.actual, check_profiles=True, composer=True)
        self.assertEqual(result["size"], [1472, 350])
        self.assertEqual(result["different"], 1)
        self.assertEqual(result["srgb_over_8"], 1)
        save(self.actual, 812)
        with self.assertRaisesRegex(ValueError, "banner edge"):
            compare(self.reference, self.actual, composer=True)
