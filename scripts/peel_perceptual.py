"""Evaluate a complete local Peel capture. Exact channel counts remain diagnostics."""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import uniform_filter
from skimage.color import deltaE_ciede2000, rgb2lab
from skimage.metrics import structural_similarity

from peel_parity import INLINE_SCENES, PANEL_SCENES, REVIEW_SCENES, VISUAL_SCENES
from peel_visual import as_srgb, composer_region


def lab(frame, scale):
    # Compare fixed logical coordinates. Do not register, align or mask the images.
    if frame.mode != "RGBA" or frame.getextrema()[3] != (255, 255):
        raise ValueError("Expected opaque RGBA frame")
    rgb = as_srgb(frame).convert("RGB")
    rgb = rgb.resize(tuple(round(n / scale) for n in frame.size), Image.Resampling.BOX)
    return rgb2lab(np.asarray(rgb, dtype=np.float32) / 255)


def measure(reference, candidate, scale):
    if reference.size != candidate.size or scale <= 0 or min(reference.size) < 16 * scale:
        raise ValueError("Expected matching frames of at least 16 points")
    a, b = (lab(frame, scale) for frame in (reference, candidate))
    # Use L* for structure. A second, independent check catches loss of
    # color contrast even at the same lightness.
    _, ssim = structural_similarity(a[:, :, 0], b[:, :, 0], data_range=100,
                                    gaussian_weights=True, K1=0.03, full=True)
    color = deltaE_ciede2000(a, b)
    if not (np.isfinite(ssim).all() and np.isfinite(color).all()):
        raise ValueError("Non-finite comparison")
    result = {}
    for name, values in (("delta_e", color), ("structure_loss", np.maximum(0, 1 - ssim))):
        # Every 12 pt square, including the edges. A large blank background
        # must not dilute the loss of a single glyph or selection indicator.
        patches = uniform_filter(values, size=12, mode="nearest")[6:-5, 6:-5]
        y, x = np.unravel_index(patches.argmax(), patches.shape)
        result[name] = float(values.mean())
        result["local_" + name] = float(patches[y, x])
        result[name + "_xy"] = [int(x), int(y)]
    return result

# Local calibration with repeated captures, one-level rounding and visible
# mutations at 2x and 3x. Recheck these bounds for a new display or scale.
LIMITS = {"delta_e": 0.75, "local_delta_e": 1.5,
          "structure_loss": 0.01, "local_structure_loss": 0.04}


def failures(result):
    return [key for key, limit in LIMITS.items() if result[key] > limit]


def scenes(run, ios=False):
    if ios:
        for name, scale in (("phone", 3), ("tablet", 2)):
            for mode in ("light", "dark"):
                base = run / name
                yield (f"{name}-{mode}", base / f"shipping-{mode}.png",
                       base / f"peel-{mode}.png", scale)
        return
    desktop = run / "desktop"
    for folder in ("peel", "general-WhenScrolling", "general-Always"):
        offline = folder == "peel"
        names = VISUAL_SCENES | (REVIEW_SCENES if offline else PANEL_SCENES)
        for name in sorted(names):
            key = name if offline else f"{folder}/{name}"
            yield key, desktop / f"{name}.png", run / folder / f"{name}.png", 2
    yield "composer", desktop / "redraw.png", run / "peel/composer.png", 2
    for name in sorted(INLINE_SCENES):
        yield (f"inline/{name}", run / "inline-desktop" / f"{name}.png",
               run / "inline-peel" / f"{name}.png", 2)


def evaluate(run, ios=False, repeat=None):
    # Incomplete runs and missing scenes must never pass.
    report = json.loads((run / "report.json").read_text())
    expected = list(scenes(run, ios))
    if set(report) != {scene[0] for scene in expected}:
        raise ValueError("Expected the complete capture suite")
    if repeat is not None:
        if ios or run.samefile(repeat):
            raise ValueError("Expected two independent Mac captures")
        for fixture in ("input.json", "inline-input.json", "planning-ms.txt"):
            if (run / fixture).read_bytes() != (repeat / fixture).read_bytes():
                raise ValueError(f"Peel inputs differ: {fixture}")
        other = json.loads((repeat / "report.json").read_text())
        if set(other) != set(report):
            raise ValueError("Expected the complete second capture suite")
    results = {}
    for name, left, right, scale in expected:
        if repeat is not None:
            left, right = right, repeat / right.relative_to(run)
            if left.samefile(right):
                raise ValueError(f"Reused Peel image for {name}")
            if other[name]["size"] != report[name]["size"]:
                raise ValueError(f"Capture geometry changed for {name}")
        previous = report[name]
        if ios and previous["device"].split(".")[-1] != (
                "iPhone-17" if scale == 3 else "iPad-Pro-11-inch-M5-12GB"):
            raise ValueError("Uncalibrated device scale")
        with Image.open(left) as a, Image.open(right) as b:
            if a.size != b.size:
                raise ValueError(f"Different frame sizes for {name}")
            if name in REVIEW_SCENES:
                # Same fixed panel and composer crops as the exact diagnostics.
                if a.size != (2560, 1800):
                    raise ValueError("Unexpected review size")
                a, b = (im.crop((1280, 0, 2560, 1800)) for im in (a, b))
            elif name == "composer":
                a, b = composer_region(a, 811 if repeat is not None else 857), composer_region(b, 811)
            if list(a.size) != previous["size"] or any(im.getcolors(16) for im in (a, b)):
                raise ValueError(f"Unexpected or empty capture for {name}")
            metrics = measure(a, b, scale)
        failed = failures(metrics)
        results[name] = dict(metrics, failed=failed, scale=scale)
        print(f"{name:<43} {'FAIL' if failed else 'PASS'}  "
              f"local ΔE00 {metrics['local_delta_e']:.2f}  "
              f"local SSIM loss {metrics['local_structure_loss']:.3f}", flush=True)
    return results


def repeat_reference(run, other):
    if run.samefile(other):
        raise ValueError("Expected two independent captures")
    if (run / "input.json").read_bytes() != (other / "input.json").read_bytes():
        raise ValueError("Reference inputs differ")
    results = {}
    for name in sorted(VISUAL_SCENES | PANEL_SCENES | REVIEW_SCENES):
        left, right = (root / "desktop" / f"{name}.png" for root in (run, other))
        if left.samefile(right):
            raise ValueError(f"Reused reference image for {name}")
        with Image.open(left) as a, Image.open(right) as b:
            if a.size != (2560, 1800) or any(im.getcolors(16) for im in (a, b)):
                raise ValueError(f"Unexpected or empty reference for {name}")
            metrics = measure(a, b, 2)
        results[name] = dict(metrics, failed=failures(metrics), scale=2)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path, help="capture directory containing report.json")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--repeat-reference", type=Path, metavar="SECOND_RUN",
                      help="check two independent 1280 × 900 GPUI reference runs")
    mode.add_argument("--repeat-peel", type=Path, metavar="SECOND_RUN",
                      help="check stability across two complete Mac Peel captures")
    mode.add_argument("--ios", action="store_true", help="iPhone 17 and iPad Pro 11 launch suite")
    args = parser.parse_args()
    if args.repeat_reference:
        results = repeat_reference(args.run, args.repeat_reference)
        output = args.run / "reference-stability.json"
    elif args.repeat_peel:
        results = evaluate(args.run, repeat=args.repeat_peel)
        output = args.run / "peel-stability.json"
    else:
        results = evaluate(args.run, args.ios)
        output = args.run / "perceptual.json"
    count = sum(bool(case["failed"]) for case in results.values())
    output.write_text(json.dumps({"limits": LIMITS, "failed": count, "scenes": results},
                                 indent=2, allow_nan=False) + "\n")
    print(f"{count}/{len(results)} scenes outside perceptual limits. See {output}")
    if count:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
