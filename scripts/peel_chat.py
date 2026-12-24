#!/usr/bin/env python3
"""Compare the Mac chat with GPUI in every captured turn state.

Both apps run the same synthetic turn at a wide and a compact size, with a
light theme for the opened cards. There are two sets of GPUI images:

  standard  The original fixture, whose reply does not name a model.
  matched   The same turn with the model that Peel's reply names, so the
            hidden footer has the same number of lines in both apps.

Compare a state only within one set. Read "matched" for the position of a
scrolled narrow transcript. Peel draws into sRGB, as GPUI does. Pass
--display-profile to also score it in the display's own color profile. Limits
and measurement come from peel_perceptual.py. No window comes to the front.
"""
import argparse
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from PIL import Image

from peel_parity import ROOT
from peel_perceptual import LIMITS, failures, measure
from peel_screens import add_capture_option, binaries, build, bundle, capture_env, capture_lock, capture_method

MODEL = "claude-sonnet-4-6"
MODELS = {"standard": "none", "matched": MODEL}
SIZES = {"wide": (1280, 820), "compact": (680, 720)}
SETS = {
    "live": ("auto", ["pending", "progress", "activity", "orphan", "done"]),
    "opened": ("open", ["thinking", "group", "read", "command", "failed"]),
    "cards": ("cards", ["files", "edit", "write", "question", "wrapped"]),
}
# Width, scheme and set of each run.
RUNS = [(width, scheme, name) for width in SIZES for scheme in ("dark", "light")
        for name in SETS if scheme == "dark" or name == "cards"]
# Printed by examples/appkit/transcript/matched.rs.
LATE, ATTEMPTS = "into the turn, after the reference's", 3
SANDBOX = {"BRUHS_SERVER_URL": "http://127.0.0.1:0", "BRUHS_CAPTURE_URL": "http://127.0.0.1:0"}


def scene(width, scheme, state):
    return f"{width}-{'light-' if scheme == 'light' else ''}{state}"


def reference(binary, output, model, run):
    width, scheme, name = run
    with (tempfile.TemporaryDirectory(prefix="bruhs-native-perf-") as directory,
          tempfile.TemporaryDirectory(prefix="bruhs-chat-home-") as home):
        done = subprocess.run(
            [binary, "--native-performance", "--chat", width, name, scheme, model, "--threads", "3",
             "--warmups", "0", "--samples", "1", "--fixture-dir", directory],
            cwd=home, text=True, stdout=subprocess.PIPE, check=True, timeout=120,
            env={**os.environ, **SANDBOX, "HOME": home, "CFFIXED_USER_HOME": home})
        if "CHAT_CAPTURED" not in done.stdout:
            raise ValueError(f"The GPUI reference for {run} did not finish")
        for state in SETS[name][1]:
            shutil.copyfile(Path(directory) / f"{state}.png", output / f"{scene(width, scheme, state)}.png")


def candidate(app, output, srgb, run, method):
    """Capture one set. A busy Mac can miss the second that a live state is compared at. The
    scene then fails without an image, so start it again."""
    for attempt in range(ATTEMPTS):
        text = capture(app, output, srgb, run, method)
        if text is None:
            return
        if LATE not in text or attempt + 1 == ATTEMPTS:
            raise ValueError(f"The Peel capture of {run} failed:\n{text[-2000:]}")
        print(f"The Peel capture of {run} missed a second. Trying again.", file=sys.stderr)


def capture(app, output, srgb, run, method):
    """The log of a failed capture, or nothing."""
    width, scheme, name = run
    option, states = SETS[name]
    tag = f"{width}-light" if scheme == "light" else width
    with (tempfile.TemporaryDirectory(prefix="bruhs-chat-home-") as home,
          tempfile.TemporaryDirectory(prefix="bruhs-chat-") as folder):
        log = Path(folder) / "check.log"
        log.touch()
        env = {**SANDBOX, "HOME": home, "CFFIXED_USER_HOME": home,
               "PEEL_RENDERER": "native",
               **{key: value for key, value in capture_env(method).items() if key.startswith("PEEL_CAPTURE_")}}
        subprocess.run(
            ["open", "-gnW", *[part for k, v in env.items() for part in ("--env", f"{k}={v}")],
             "--stdout", log, "--stderr", log, app, "--args", "--transcript", folder,
             f"{tag}-{option}", *(["--srgb"] if srgb else [])], check=True, timeout=120)
        text = log.read_text()
        if "passed" not in text or "panicked" in text:
            return text
        for state in states:
            shutil.copyfile(Path(folder) / f"general-{tag}-{state}.png",
                            output / f"{scene(width, scheme, state)}.png")


def score(job):
    expected, actual, size = job
    with Image.open(expected) as a, Image.open(actual) as b:
        if a.size != b.size or a.size != (size[0] * 2, size[1] * 2):
            raise ValueError(f"Unexpected {actual} size {a.size} and {b.size}")
        if any(im.getcolors(16) for im in (a, b)):
            raise ValueError(f"Empty capture in {actual}")
        metrics = measure(a, b, 2)
    return dict(metrics, failed=failures(metrics))


def report(run, sets, profiles, method):
    names = [(width, scene(width, scheme, state)) for width, scheme, name in RUNS for state in SETS[name][1]]
    jobs = [(kind, profile, width, name) for kind in sets for profile in profiles for width, name in names]
    with ProcessPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        scored = list(pool.map(score, [
            (run / "desktop" / kind / f"{name}.png", run / "peel" / profile / f"{name}.png", SIZES[width])
            for kind, profile, width, name in jobs]))
    results = {}
    for (kind, profile, _, name), case in zip(jobs, scored):
        results.setdefault(kind, {}).setdefault(profile, {})[name] = case
    for kind, by_profile in results.items():
        for profile, cases in by_profile.items():
            print(f"== {kind} GPUI fixture, Peel in {profile}")
            for name, case in cases.items():
                print(f"{name:<24} {len(case['failed'])} outside"
                      f"  ΔE00 {case['delta_e']:.3f} local {case['local_delta_e']:.2f} at {case['delta_e_xy']}"
                      f"  SSIM loss {case['structure_loss']:.4f} local {case['local_structure_loss']:.3f}"
                      f" at {case['structure_loss_xy']}")
    failed = sum(bool(case["failed"]) for kinds in results.values() for cases in kinds.values()
                 for case in cases.values())
    output = run / "chat.json"
    output.write_text(json.dumps({"capture": method, "limits": LIMITS, "failed": failed,
                                  "sets": results}, indent=2) + "\n")
    print(f"{failed}/{len(jobs)} comparisons outside perceptual limits, from Peel's {method}. See {output}")
    return failed


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--set", action="append", choices=MODELS, help="compare with only this set of GPUI images")
    parser.add_argument("--reuse-reference", type=Path, metavar="CAPTURE",
                        help="compare against the GPUI images of an earlier capture")
    add_capture_option(parser)
    parser.add_argument("--display-profile", action="store_true",
                        help="also draw Peel in the display's own color profile")
    parser.add_argument("--no-build", action="store_true", help="use the binaries already built")
    parser.add_argument("--require-match", action="store_true",
                        help="return nonzero when a state is outside the limits")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("Requires a logged-in macOS desktop")
    if not args.no_build:
        build()
    desktop, peel = binaries()
    parent = ROOT / "target/peel-chat"
    parent.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(dir=parent, prefix="run-"))
    sets = args.set or list(MODELS)
    profiles = {"sRGB": True, **({"display": False} if args.display_profile else {})}
    for kind in sets:
        output = run / "desktop" / kind
        if args.reuse_reference:
            shutil.copytree(args.reuse_reference / "desktop" / kind, output)
            continue
        output.mkdir(parents=True)
        with capture_lock():
            for case in RUNS:
                reference(desktop, output, MODELS[kind], case)
    with tempfile.TemporaryDirectory(prefix="bruhs-chat-app-") as directory, ThreadPoolExecutor(4) as pool:
        app = bundle(peel, directory, "chatchecks")
        method = capture_method(app, args.capture)
        for profile in profiles:
            (run / "peel" / profile).mkdir(parents=True)
        jobs = [(app, run / "peel" / profile, srgb, case, method)
                for profile, srgb in profiles.items() for case in RUNS]
        # Two live states are captured within one second, so nothing runs beside them.
        for job in jobs:
            if job[3][2] == "live":
                candidate(*job)
        captures = [pool.submit(candidate, *job) for job in jobs if job[3][2] != "live"]
        for capture in captures:
            capture.result()
    failed = report(run, sets, profiles, method)
    if failed and args.require_match:
        sys.exit(1)


if __name__ == "__main__":
    main()
