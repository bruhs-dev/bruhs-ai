#!/usr/bin/env python3
"""Capture synthetic macOS workspace scenes and compare every pixel at native scale."""

import argparse
from datetime import datetime
import os
import shutil
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops

from peel_parity import INLINE_SCENES, PANEL_SCENES, REVIEW_SCENES, ROOT, VISUAL_SCENES, capture


def as_srgb(image):
    """Interpret untagged GPUI render targets as sRGB, honor tagged display captures."""
    profile = image.info.get("icc_profile")
    if profile is None:
        return image
    from PIL import ImageCms
    try:
        source = ImageCms.getOpenProfile(io.BytesIO(profile))
        return ImageCms.profileToProfile(image, source, ImageCms.createProfile("sRGB"),
                                         outputMode="RGBA")
    except (ImageCms.PyCMSError, OSError, ValueError) as error:
        raise ValueError("Cannot interpret the capture's ICC profile") from error


def max_channel_histogram(delta):
    red, green, blue, alpha = delta.split()
    maximum = ImageChops.lighter(ImageChops.lighter(red, green),
                                 ImageChops.lighter(blue, alpha))
    return maximum.histogram()


def composer_region(frame, top):
    """Fixed geometry of the two 2x fixtures. Never search for a best match."""
    if frame.size != (2560, 1800):
        raise ValueError("Composer comparison requires 1280 × 900 windows at 2x")
    # Check the top of the sign-in banner in three places. A changed layout
    # or an offline screenshot must not silently shift the measured region.
    for x in (900, 1700, 2140):
        if frame.getpixel((x, top - 1))[0] >= 32 or frame.getpixel((x, top))[0] <= 44:
            raise ValueError(f"Missing sign-in banner edge at ({x}, {top})")
    return frame.crop((792, top, 2264, top + 350))


def compare(desktop, peel, *, check_profiles=False, composer=False, review=False):
    with Image.open(desktop) as expected, Image.open(peel) as actual:
        if expected.size != actual.size:
            raise ValueError(f"Different image sizes {expected.size} and {actual.size}")
        if any(im.getcolors(16) is not None for im in (expected, actual)):
            raise ValueError("Capture appears empty")
        for im in (expected, actual):
            if im.mode != "RGBA" or im.getextrema()[3] != (255, 255):
                raise ValueError("Expected opaque RGBA window content")
        if review:
            # Same 640-point resized panel. The rest of these two windows
            # contains different synthetic conversations.
            if expected.size != (2560, 1800):
                raise ValueError("Review requires the 1280 × 900 fixture at 2x")
            region = (1280, 0, 2560, 1800)
            expected = expected.crop(region)
            actual = actual.crop(region)
            if any(im.getcolors(16) is not None for im in (expected, actual)):
                raise ValueError("Review panel appears empty")
        if composer:
            expected = composer_region(expected, 857)
            actual = composer_region(actual, 811)
        delta = ImageChops.difference(expected, actual)
        if check_profiles:
            srgb = ImageChops.difference(as_srgb(expected), as_srgb(actual))
    bins = max_channel_histogram(delta)
    total = sum(bins)
    result = {
        "size": list(delta.size),
        "pixels": total,
        "different": total - bins[0],
        "over_8": sum(bins[9:]),
        "mean_absolute_rgba": sum(i % 256 * n for i, n in enumerate(delta.histogram())) / (4 * total),
    }
    if check_profiles:
        result["srgb_over_8"] = sum(max_channel_histogram(srgb)[9:])
    return result


def check_review_numbers(directory):
    """The one-line replacement has only an old number and then only a new one."""
    with Image.open(directory / "review-open.png") as image:
        panel = image.crop((1280, 0, 2560, 1800))
        # Recorded edits have a tinted hunk heading above the first change.
        # Check a clear vertical strip beyond the short fixture text.
        base = panel.getpixel((900, 500))[0]
        heading = [panel.getpixel((900, y))[0] for y in range(296, 340)]
        if sum(value >= base + 6 for value in heading) < 42:
            raise ValueError(f"Missing review hunk heading background in {directory}")
        # Find the two baselines using colored source text, independent of
        # the line numbers. Keep the original coordinates for pixel diffs.
        for added in (False, True):
            def matches(pixel):
                r, g, b = pixel[:3]
                return (g > 120 and g - r > 35) if added else (r > 140 and r - g > 45)

            rows = [y for y in range(314, 440)
                    if any(matches(panel.getpixel((x, y))) for x in range(185, 265))]
            if len(rows) < 8:
                raise ValueError(f"Missing colored edit in {directory}")
            # The line number margin is part of the highlighted row. Sample
            # clear space beside the numbers and beyond this short edit.
            y = rows[len(rows) // 2]
            gutter = panel.getpixel((34, y))[:3]
            body = panel.getpixel((900, y))[:3]
            r, g, _ = body
            tinted = g > r if added else r > g
            if not tinted or any(abs(a - b) > 2 for a, b in zip(gutter, body)):
                raise ValueError(f"Missing review background in {directory}, added={added}, gutter={gutter}, body={body}")

            # A 20-point row at 2x, including the row with an emoji.
            # Allow a pixel of rounding at fractional text positions.
            height = sum(panel.getpixel((900, line))[:3] == body for line in range(314, 440))
            if abs(height - 40) > 1:
                raise ValueError(f"Wrong edit height in {directory}, added={added}, height={height}")

            def ink(left):
                return sum(min(panel.getpixel((x, y))[:3]) > 80
                           for y in rows for x in range(left, left + 36))

            old, new = ink(55), ink(130)
            if (old >= 15, new >= 15) != (not added, added):
                raise ValueError(f"Wrong review columns in {directory}, added={added}, ink={old}/{new}")

            # A tall fallback glyph can change the source baseline.
            # The line number has to move with it.
            left = 130 if added else 55
            bottom = max(y for y in range(rows[0] - 10, rows[-1] + 11)
                         if any(min(panel.getpixel((x, y))[:3]) > 80
                                for x in range(left, left + 36)))
            if abs(bottom - rows[-1]) > 3:
                raise ValueError(f"Misaligned review number in {directory}, added={added}")


def check_review_git(directory):
    """At 2x the first hunk has a 40px deletion and a 184px wrapped addition."""
    with Image.open(directory / "review-git.png") as image:
        panel = image.crop((1280, 0, 2560, 1800))
        # Sample empty space to the right of the longest wrapped fragment.
        # Cover the second hunk too. A shift after a wrap must fail the test.
        for start, end, added in [(296, 336, False), (336, 520, True),
                                  (612, 652, False), (652, 732, True)]:
            for y in range(start, end):
                r, g, b = panel.getpixel((1214, y))[:3]
                if not (g - r >= 5 and r > b if added else r - g >= 8 and g > b):
                    raise ValueError(f"Wrong working tree edit at y={y} in {directory}")

        def bright(x, y):
            return min(panel.getpixel((x, y))[:3]) > 80

        # A centered count spans the midpoint. Raw Git metadata starts
        # near the gutter and must not appear instead of this divider.
        ink = [x for x in range(panel.width) if any(bright(x, y) for y in range(522, 570))]
        if not ink or ink[0] > 540 or ink[-1] < 740 or abs(ink[0] + ink[-1] - panel.width) > 6:
            raise ValueError(f"Missing or off-center working tree divider in {directory}")
        for x in (250, 1030):
            if not any(panel.getpixel((x, y))[:3] != panel.getpixel((x, 524))[:3]
                       for y in range(544, 549)):
                raise ValueError(f"Missing working tree rule at x={x} in {directory}")


def check_panel_resize(directory):
    # The pointer moves 100 logical points on a display with two pixels
    # per point. Check the boundary independently of either model.
    for name, edge in (("panel-tasks", 1480), ("panel-resized", 1280)):
        with Image.open(directory / f"{name}.png") as page:
            if page.size != (2560, 1800):
                raise ValueError("Panel resize requires the 1280 × 900 fixture at 2x")
            for y in (446, 1080, 1320):
                strip = [page.getpixel((x, y))[0] for x in range(edge - 1, edge + 3)]
                if not (strip[0] < 26 <= min(strip[1:3]) and strip[3] < 26):
                    raise ValueError(f"Missing divider at x={edge} in {page.filename}")


def check_resized_chat(directory):
    # The resulting 392-point chat still has 20-point horizontal gutters,
    # an inline login action and a single row of composer actions.
    with Image.open(directory / "panel-resized.png") as page:
        for y in (884, 1280):
            reds = [page.getpixel((x, y))[0] for x in (535, 536, 1239, 1240)]
            if not (reds[0] < 26 <= min(reds[1:3]) and reds[3] < 26):
                raise ValueError(f"Wrong resized chat gutters in {page.filename}")
        r, g, b = page.getpixel((835, 910))[:3]
        if r < 160 or r < g + 50 or b > 110:
            raise ValueError(f"Missing resized sign-in action in {page.filename}")


def check_footer_alignment(desktop, peel):
    # Compare ink, independently of the button frames in the Rust test.
    _check_alignment(desktop, peel, {
        "app icon": (16, 1720, 66, 1784),
        "app caption": (70, 1720, 164, 1784),
        "app chevron": (278, 1720, 328, 1784),
        "usage icon": (345, 1720, 411, 1784),
        "settings icon": (414, 1720, 480, 1784),
    })


def check_composer_alignment(desktop, peel):
    # Compare the leading edge and top of the same glyphs at 2x. Leave
    # one logical point for antialiasing differences between renderers.
    regions = {
        "general heading": (1180, 660, 1880, 750),
        "sign-in title": (890, 878, 1460, 922),
        "sign-in detail": (890, 922, 1480, 973),
        "draft prompt": (810, 1014, 1640, 1076),
        "attachment controls": (810, 1112, 1040, 1174),
    }

    _check_alignment(desktop, peel, regions)


def _draft_prompt_bounds(mask):
    # The focused AppKit editor can blink during capture. At 2x its insertion
    # point is a solid two-point bar taller than the 29px prompt glyphs.
    # Exclude it only from the glyph origin measurement. Both full-image
    # comparisons still receive the original pixels.
    bounds = mask.getbbox()
    if bounds:
        x, y, right, bottom = bounds
        if 32 <= bottom - y <= 40 and right - x >= 4:
            bar = (x, y, x + 4, bottom)
            # Rounded ends have one antialiased pixel at each corner.
            core = mask.crop((x + 1, y, x + 3, bottom))
            stem = mask.crop((x, y + 1, x + 4, bottom - 1))
            if core.getextrema() == stem.getextrema() == (255, 255):
                mask.paste(0, bar)
                return mask.getbbox()
    return bounds


def _check_alignment(desktop, peel, regions):
    def origins(directory):
        with Image.open(directory / "redraw.png") as page:
            if page.size != (2560, 1800):
                raise ValueError("Control alignment requires the 1280 × 900 fixture at 2x")
            result = {}
            for label, rect in regions.items():
                mask = page.crop(rect).convert("L").point(lambda v: 255 if v > 100 else 0)
                bounds = _draft_prompt_bounds(mask) if label == "draft prompt" else mask.getbbox()
                if not bounds:
                    raise ValueError(f"Missing {label} in {page.filename}")
                result[label] = bounds[:2]
            return result

    expected, actual = origins(desktop), origins(peel)
    for label, ref in expected.items():
        if any(abs(a - b) > 2 for a, b in zip(ref, actual[label])):
            raise ValueError(f"Misaligned {label} in {peel.name}: {ref} vs {actual[label]}")


def check_panel_chat(directory):
    # A docked 540-point panel leaves a 492-point chat. Both clients
    # should retain 20-point gutters and keep the login action beside the text.
    for name in ("panel-launcher", "panel-tasks"):
        with Image.open(directory / f"{name}.png") as page:
            if page.size != (2560, 1800):
                raise ValueError("Panel chat requires the 1280 × 900 fixture at 2x")
            def banner(x, y):
                return page.getpixel((x, y))[0] >= 32
            if not (banner(536, 910) and banner(1439, 910)
                    and not banner(535, 910) and not banner(1440, 910)):
                raise ValueError(f"Wrong panel chat gutters in {page.filename}")
            # Allow up to two logical points for native text metrics.
            for x in (620, 870, 1340):
                if not (banner(x, 843) and banner(x, 1001)
                        and not banner(x, 834) and not banner(x, 1010)):
                    raise ValueError(f"Wrong panel sign-in height in {page.filename}")
            r, g, b = page.getpixel((1036, 911))[:3]
            if r < 160 or r < g + 50 or b > 110:
                raise ValueError(f"Missing inline sign-in action in {page.filename}")


def check_details(directory):
    # The desktop positions the popover 52 points below a 44-point toolbar.
    # Check both text rows so a blank surface or an offset card cannot pass.
    with (Image.open(directory / "show-sidebar.png") as page,
          Image.open(directory / "thread-details.png") as card):
        if page.size != (2560, 1800) or card.size != page.size:
            raise ValueError("Thread details requires the 1280 × 900 fixture at 2x")
        for point in ((1900, 210), (2200, 170)):
            if card.getpixel(point) != page.getpixel(point):
                raise ValueError("Thread details changed the surrounding workspace")
        for y in (208, 294):
            box = (2020, y, 2370, y + 46)
            delta = ImageChops.difference(page.crop(box), card.crop(box))
            if sum(max_channel_histogram(delta)[81:]) < 80:
                raise ValueError(f"Missing Thread details row in {card.filename}")


def check_rename(directory):
    # The second title in this fixed fixture sits between the first row
    # and the second project label. A full-width editor hides the age.
    with (Image.open(directory / "show-sidebar.png") as page,
          Image.open(directory / "rename.png") as edit):
        if page.size != (2560, 1800) or edit.size != page.size:
            raise ValueError("Rename requires the 1280 × 900 fixture at 2x")
        delta = ImageChops.difference(page, edit).convert("RGB")
        visible = delta.point(lambda level: 255 if level > 8 else 0)
        if not visible.crop((38, 330, 380, 370)).getbbox():
            raise ValueError("Missing inline Rename editor")
        visible.paste((0, 0, 0), (32, 322, 390, 378))
        if visible.crop((0, 0, 460, 1800)).getbbox():
            raise ValueError("Rename changed the sidebar outside the second title")


def check_snooze(directory):
    # This point is in empty workspace to the right of both surfaces.
    # The submenu must leave the page undimmed. The modal darkens controls
    # with the same color as the empty workspace.
    with (Image.open(directory / "show-sidebar.png") as page,
          Image.open(directory / "snooze-options.png") as menu,
          Image.open(directory / "snooze-custom.png") as form):
        width, height = page.size
        if menu.size != page.size or form.size != page.size:
            raise ValueError("Snooze frame dimensions changed")
        point = (width * 4 // 5, height // 6)
        for surface in (menu, form):
            if surface.getpixel(point) != page.getpixel(point):
                raise ValueError(f"Snooze changed the empty workspace in {surface.filename}")
        # An explicit first draw can capture the transparent start of a fade.
        box = (width * 2 // 5, height * 2 // 5, width * 3 // 5, height * 3 // 5)
        delta = ImageChops.difference(page.crop(box), form.crop(box))
        if not delta.convert("RGB").getbbox():
            raise ValueError(f"Missing custom Snooze form in {form.filename}")


def check_inline(directory):
    # The two frames differ by a click on the toolbar. Hiding the inline
    # card must leave the centered conversation in place.
    with (Image.open(directory / "show-sidebar.png") as shown,
          Image.open(directory / "inline-hidden.png") as hidden):
        if shown.size != (3440, 1800) or hidden.size != shown.size:
            raise ValueError("Inline details requires the 1720 × 900 fixture at 2x")
        delta = ImageChops.difference(shown, hidden)
        if delta.crop((1232, 200, 2704, 1600)).convert("RGB").getbbox():
            raise ValueError(f"Inline details moved the conversation in {directory}")
        titles = []
        # Start each search past the glyph at the left of the row. Exclude
        # the lower-contrast card fill and border when locating the title.
        for x, y in ((2908, 208), (2908, 294), (2890, 380)):
            text = delta.crop((x, y, 3270, y + 46)).getchannel("R")
            if sum(text.histogram()[81:]) < 80:
                raise ValueError(f"Missing inline details row in {shown.filename}")
            titles.append(text.point(lambda v: 255 if v > 80 else 0).getbbox()[:2])
        # The active 28-point square sits 8 points below the top edge.
        # Check direction too, so an inverted highlight cannot pass.
        box = (3232, 16, 3288, 72)
        active = ImageChops.subtract(shown.crop(box), hidden.crop(box)).getchannel("R")
        if sum(active.histogram()[24:]) < 2400:
            raise ValueError(f"Missing active details toggle in {shown.filename}")
        return titles


def check_inline_alignment(desktop, peel):
    # Allow one logical point for different font rasterizers at 2x.
    expected, actual = check_inline(desktop), check_inline(peel)
    for row, (ref, candidate) in enumerate(zip(expected, actual), 1):
        if any(abs(a - b) > 2 for a, b in zip(ref, candidate)):
            raise ValueError(f"Misaligned inline title in row {row}: {ref} vs {candidate}")


def inline_capture(run):
    desktop, peel = run / "inline-desktop", run / "inline-peel"
    desktop.mkdir()
    peel.mkdir()
    capture([
        "cargo", "run", "--locked", "-p", "bruhs-desktop", "--bin",
        "bruhs-native-performance", "--features", "visual-reference", "--",
    ], run / "inline-input.json", images=desktop, inline=True)
    subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example",
                    "appkit", "--", "--capture-inline", peel,
                    "-AppleShowScrollBars", "WhenScrolling"],
                   cwd=ROOT, check=True, timeout=600)
    check_inline_alignment(desktop, peel)
    return {f"inline/{name}": compare(desktop / f"{name}.png", peel / f"{name}.png",
                                      check_profiles=True) for name in sorted(INLINE_SCENES)}


def conversation_capture(run):
    """Render one fixed transcript in both clients and compare the windows."""
    desktop, peel = run / "conversation-desktop", run / "conversation-peel"
    desktop.mkdir()
    peel.mkdir()
    with tempfile.TemporaryDirectory(prefix="bruhs-native-perf-") as directory:
        result = subprocess.run(
            ["cargo", "run", "--locked", "-p", "bruhs-desktop", "--bin", "bruhs-native-performance",
             "--features", "visual-reference", "--", "--native-performance", "--threads", "512",
             "--warmups", "0", "--samples", "1", "--fixture-dir", directory, "--keep-input",
             "--visual-conversation"],
            cwd=ROOT, text=True, stdout=subprocess.PIPE, check=True, timeout=600)
        records = dict(line.partition(" ")[::2] for line in result.stdout.splitlines()
                       if line.startswith("NATIVE_VISUAL_RESULT "))
        scene = json.loads(records["NATIVE_VISUAL_RESULT"])
        if scene.get("scene") != "conversation" or scene.get("messages") != 4:
            raise ValueError(f"Unexpected conversation reference {scene}")
        shutil.copyfile(Path(directory) / "conversation.png", desktop / "conversation.png")
        shutil.copyfile(Path(directory) / "input.json", run / "conversation-input.json")
    subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example", "appkit",
                    "--features", "test-support", "--", "--capture-conversation", peel,
                    run / "conversation-input.json", "-AppleShowScrollBars", "WhenScrolling"],
                   cwd=ROOT, check=True, timeout=600)
    return {"conversation": compare(desktop / "conversation.png", peel / "conversation.png",
                                    check_profiles=True)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--planning-ms", type=int, help="replay the first capture's planning-ms.txt timestamp")
    parser.add_argument("--require-match", action="store_true",
                        help="return nonzero if any captured pixel differs")
    parser.add_argument("--composer", action="store_true",
                        help="also compare the live sign-in banner and composer at 2x")
    parser.add_argument("--inline", action="store_true",
                        help="also compare shown and hidden inline details with a 1720-point window")
    parser.add_argument("--review", action="store_true",
                        help="compare the recorded patch panel while open, searching and viewed")
    parser.add_argument("--conversation", action="store_true",
                        help="also compare one fixed transcript with prose, lists, code and tool activity")
    parser.add_argument("--general", action="store_true",
                        help="repeat all scenes with live general chat and both macOS scrollbar styles")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Requires a logged-in macOS desktop")
    output = ROOT / "target/peel-visual"
    output.mkdir(parents=True, exist_ok=True)
    # A fresh directory prevents a partial capture from reusing an old image.
    run = Path(tempfile.mkdtemp(dir=output, prefix="run-"))
    desktop = run / "desktop"
    peel = run / "peel"
    desktop.mkdir()
    peel.mkdir()
    snapshot = run / "input.json"
    clock = datetime.now().replace(hour=10, minute=15, second=0, microsecond=0)
    os.environ["BRUHS_VISUAL_PLAN_MS"] = str(args.planning_ms if args.planning_ms is not None else int(clock.timestamp()) * 1000)
    (run / "planning-ms.txt").write_text(os.environ["BRUHS_VISUAL_PLAN_MS"] + "\n")
    height = capture([
        "cargo", "run", "--locked", "-p", "bruhs-desktop", "--bin",
        "bruhs-native-performance", "--features", "visual-reference", "--",
    ], snapshot, images=desktop)
    # macOS Automatic can switch between overlay and permanent scrollers
    # mid-capture as the pointing device changes. The live runs cover both.
    subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example",
                    "appkit", "--features", "test-support", "--", "--capture", peel, str(height), snapshot,
                    "-AppleShowScrollBars", "WhenScrolling"],
                   cwd=ROOT, check=True, timeout=600)
    results = {}
    for name in sorted(VISUAL_SCENES):
        result = compare(desktop / f"{name}.png", peel / f"{name}.png", check_profiles=True)
        results[name] = result
    for directory in (desktop, peel):
        check_details(directory)
        check_rename(directory)
        check_snooze(directory)
    check_footer_alignment(desktop, peel)
    if args.general:
        # Keep the offline baseline. These two additional full-window runs
        # use private checkpoints and a synthetic signed-out account.
        check_panel_resize(desktop)
        check_resized_chat(desktop)
        check_panel_chat(desktop)
        for style in ("WhenScrolling", "Always"):
            directory = run / f"general-{style}"
            directory.mkdir()
            subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example",
                            "appkit", "--features", "test-support", "--", "--capture-general", directory,
                            "-AppleShowScrollBars", style], cwd=ROOT, check=True, timeout=600)
            check_panel_resize(directory)
            check_resized_chat(directory)
            check_panel_chat(directory)
            check_composer_alignment(desktop, directory)
            check_footer_alignment(desktop, directory)
            check_details(directory)
            check_rename(directory)
            check_snooze(directory)
            for name in sorted(VISUAL_SCENES | PANEL_SCENES):
                results[f"{directory.name}/{name}"] = compare(
                    desktop / f"{name}.png", directory / f"{name}.png", check_profiles=True)
    if args.review:
        subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example",
                        "appkit", "--", "--capture-review", peel,
                        "-AppleShowScrollBars", "WhenScrolling"], cwd=ROOT, check=True, timeout=600)
        for directory in (desktop, peel):
            check_review_numbers(directory)
            check_review_git(directory)
            change = compare(directory / "review-open.png", directory / "review-viewed.png",
                             review=True)
            if not change["over_8"]:
                raise ValueError(f"Review did not visibly change in {directory}")
        for name in sorted(REVIEW_SCENES):
            results[name] = compare(desktop / f"{name}.png", peel / f"{name}.png",
                                    check_profiles=True, review=True)
    if args.composer:
        live = peel / "composer.png"
        subprocess.run(["cargo", "run", "--locked", "-p", "bruhs-peel", "--example",
                        "appkit", "--", "--files", live, peel / "compact.png"],
                       cwd=ROOT, check=True, timeout=600)
        results["composer"] = compare(desktop / "redraw.png", live,
                                      check_profiles=True, composer=True)
    if args.inline:
        results.update(inline_capture(run))
    if args.conversation:
        results.update(conversation_capture(run))
    for name, result in results.items():
        print(f"{name:<22} {result['over_8'] / result['pixels']:.2%} of pixels differ by >8"
              f" ({result['srgb_over_8'] / result['pixels']:.2%} in sRGB)")
    report = run / "report.json"
    report.write_text(json.dumps(results, indent=2) + "\n")
    print(report)
    if any(case["different"] for case in results.values()):
        print("Visual mismatch")
        if args.require_match:
            sys.exit(1)


if __name__ == "__main__":
    main()
