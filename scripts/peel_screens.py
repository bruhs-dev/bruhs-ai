#!/usr/bin/env python3
"""Compare the Mac screens outside chat with GPUI at a wide and a compact size.

Both apps read the same synthetic records. This covers Settings, a populated
Tasks page and Review. Limits and measurement come from peel_perceptual.py.
Only the GPUI window comes to the front. Its capture takes a lock shared by
every worktree on this Mac, after the builds have finished.
"""
import argparse
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import contextlib
import fcntl
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile

from PIL import Image

from peel_parity import ROOT
from peel_perceptual import LIMITS, failures, measure

SETTINGS = [f"settings-{page}" for page in
            ("appearance", "notifications", "keyboard", "voice", "providers", "projects",
             "source-control", "worktrees", "browser", "environments", "vault")]
TASKS = ["tasks-list", "tasks-board", "tasks-detail", "tasks-date", "tasks-delete"]
REVIEW = ["review-open", "review-find", "review-viewed", "review-git"]
# Name, window size, panel width and scenes.
RUNS = {
    "wide": (1280, 900, 640, SETTINGS + TASKS),
    "compact": (800, 700, 360, SETTINGS + TASKS),
    "review": (1280, 900, 640, REVIEW),
    "review-narrow": (1280, 900, 360, REVIEW),
}
LOCK = Path.home() / ".cache/bruhs/mac-parity-capture.lock"


@contextlib.contextmanager
def capture_lock():
    """One native capture at a time, across every worktree on this Mac."""
    LOCK.parent.mkdir(parents=True, exist_ok=True)
    with LOCK.open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield


def build():
    slot = [sys.executable, "scripts/build_slot.py", "cargo", "build", "--locked"]
    subprocess.run([*slot, "-p", "bruhs-desktop", "--bin", "bruhs-native-performance",
                    "--features", "visual-reference"], cwd=ROOT, check=True)
    subprocess.run([*slot, "-p", "bruhs-peel", "--example", "appkit",
                    "--features", "test-support"], cwd=ROOT, check=True)


def binaries():
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug"
    return target / "bruhs-native-performance", target / "examples/appkit"


def bundle(binary, directory, name):
    """A signed app with its own identifier. Its defaults never mix with the real app's, and
    the system's capture service can tell it apart from other running checks."""
    app = Path(directory) / "PeelChecks.app"
    executable = app / "Contents/MacOS/PeelChecks"
    executable.parent.mkdir(parents=True)
    subprocess.run(["cp", "-c", binary, executable], check=True)
    (app / "Contents/Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": f"dev.bruhs.peel.{name}", "CFBundleExecutable": "PeelChecks",
        "CFBundleName": "PeelChecks", "CFBundlePackageType": "APPL", "CFBundleVersion": "1",
        "NSHighResolutionCapable": True}))
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True, capture_output=True)
    return app


def executable(app):
    return app / "Contents/MacOS/PeelChecks"


def capture_method(app, requested=None):
    """How Peel's images are taken. "window" is what the window server shows. "drawing" is
    AppKit's in-process drawing, whose label and button text comes out about a tenth too
    heavy. One run uses one method, and scores are only comparable within one method."""
    if requested == "drawing":
        return requested
    with tempfile.TemporaryDirectory(prefix="bruhs-window-image-") as directory:
        check = subprocess.run([executable(app), "--window-image", directory, "--srgb"], cwd=ROOT, text=True,
                               capture_output=True, timeout=60, env=capture_env("window"))
    if check.returncode == 0:
        return "window"
    reason = check.stderr.strip()[-2000:] or f"exit status {check.returncode}"
    if requested:
        raise SystemExit(f"Peel's windows cannot be captured:\n{reason}")
    print("Peel's windows cannot be captured, so this run uses AppKit's in-process drawing. "
          f"Do not compare it with window captures.\n{reason}", file=sys.stderr)
    return "drawing"


def capture_env(method):
    return {**os.environ, "PEEL_CAPTURE_BACKGROUND": "1", "PEEL_CAPTURE_WINDOW": str(int(method == "window"))}


def add_capture_option(parser):
    parser.add_argument("--capture", choices=("window", "drawing"),
                        help="how to take Peel's images. The default is the window as shown, or "
                             "AppKit's in-process drawing with a warning if that is unavailable")


def reference(binary, output, name):
    width, height, panel, names = RUNS[name]
    group = "review" if name.startswith("review") else "pages"
    with tempfile.TemporaryDirectory(prefix="bruhs-native-perf-") as directory:
        run = subprocess.run(
            [binary, "--native-performance", "--screens", str(width), str(height), str(panel), group,
             "--threads", "12", "--warmups", "0", "--samples", "1", "--fixture-dir", directory,
             "--keep-input"], cwd=ROOT, text=True, stdout=subprocess.PIPE, check=True, timeout=120)
        if "SCREENS_CAPTURED" not in run.stdout:
            raise ValueError("The GPUI reference did not finish")
        for scene in names:
            shutil.copyfile(Path(directory) / f"{scene}.png", output / f"{scene}.png")
        shutil.copyfile(Path(directory) / "input.json", output / "input.json")


def candidate(app, output, name, snapshot, method):
    width, height, panel, _ = RUNS[name]
    binary = executable(app)
    # Draw into sRGB, like the GPUI renderer. Eight-bit display colors would shift by a step.
    scroll = ["--srgb", "-AppleShowScrollBars", "WhenScrolling"]
    if name.startswith("review"):
        command = [binary, "--capture-review", output, "--diff-only", *(["--narrow"] if panel == 360 else []), *scroll]
    else:
        # Nothing is saved for a theme that never changed. Spell out the desktop default,
        # and resolve it to the dark colors that the GPUI fixture always draws.
        records = output.parent / f"{name}-records.json"
        records.write_text(json.dumps(
            {**json.loads(Path(snapshot).read_text()), "appearance": {"scheme": "system"}}))
        command = [binary, "--capture", output, str(height), records,
                   "--screens", str(width), str(height), "-AppleInterfaceStyle", "Dark", *scroll]
    # The window acts as key without taking focus, so these runs need no lock.
    subprocess.run(command, cwd=ROOT, check=True, timeout=120, env=capture_env(method))


def score(run, name):
    width, height, panel, names = RUNS[name]
    results = {}
    for scene in names:
        paths = [run / side / name / f"{scene}.png" for side in ("desktop", "peel")]
        missing = [path for path in paths if not path.exists()]
        if missing:
            results[f"{name}/{scene}"] = {"failed": ["missing"], "missing": [str(p) for p in missing]}
            continue
        with Image.open(paths[0]) as a, Image.open(paths[1]) as b:
            if a.size != b.size or a.size != (width * 2, height * 2):
                raise ValueError(f"Unexpected {name}/{scene} size {a.size} and {b.size}")
            if name.startswith("review"):
                # The conversations beside the panel differ between the fixtures.
                box = ((width - panel) * 2, 0, width * 2, height * 2)
                a, b = a.crop(box), b.crop(box)
            if any(im.getcolors(16) for im in (a, b)):
                raise ValueError(f"Empty capture of {name}/{scene}")
            metrics = measure(a, b, 2)
        results[f"{name}/{scene}"] = dict(metrics, failed=failures(metrics))
    return results


def report(run, names, method):
    results = {}
    with ProcessPoolExecutor() as pool:
        for scored in pool.map(score, [run] * len(names), names):
            results.update(scored)
    for scene, case in results.items():
        if "missing" in case:
            print(f"{scene:<34} MISSING")
            continue
        print(f"{scene:<34} {'FAIL' if case['failed'] else 'PASS'}"
              f"  ΔE00 {case['delta_e']:.3f} local {case['local_delta_e']:.2f} at {case['delta_e_xy']}"
              f"  SSIM loss {case['structure_loss']:.4f} local {case['local_structure_loss']:.3f}"
              f" at {case['structure_loss_xy']}")
    failed = sum(bool(case["failed"]) for case in results.values())
    output = run / "screens.json"
    output.write_text(json.dumps({"capture": method, "limits": LIMITS, "failed": failed,
                                  "scenes": results}, indent=2) + "\n")
    print(f"{failed}/{len(results)} scenes outside perceptual limits, from Peel's {method}. See {output}")
    return failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", action="append", choices=RUNS, help="capture only this run")
    parser.add_argument("--reuse-reference", type=Path, metavar="CAPTURE",
                        help="compare against the GPUI images and records of an earlier capture")
    add_capture_option(parser)
    parser.add_argument("--no-build", action="store_true", help="use the binaries already built")
    parser.add_argument("--require-match", action="store_true",
                        help="return nonzero when a scene is outside the limits")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Requires a logged-in macOS desktop")
    names = args.run or list(RUNS)
    if not args.no_build:
        build()
    desktop, peel = binaries()
    parent = ROOT / "target/peel-screens"
    parent.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(dir=parent, prefix="run-"))
    for name in names:
        for side in ("desktop", "peel"):
            (run / side / name).mkdir(parents=True)
        expected = run / "desktop" / name
        if args.reuse_reference:
            shutil.copytree(args.reuse_reference / "desktop" / name, expected, dirs_exist_ok=True)
        else:
            with capture_lock():
                reference(desktop, expected, name)
    with tempfile.TemporaryDirectory(prefix="bruhs-screens-app-") as directory, ThreadPoolExecutor(len(names)) as pool:
        app = bundle(peel, directory, "screenchecks")
        method = capture_method(app, args.capture)
        captures = [pool.submit(candidate, app, run / "peel" / name, name,
                                run / "desktop" / name / "input.json", method) for name in names]
        for capture in captures:
            capture.result()
    failed = report(run, names, method)
    if failed and args.require_match:
        sys.exit(1)


if __name__ == "__main__":
    main()
