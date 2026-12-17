#!/usr/bin/env python3
"""Compare the actual shipping and Peel companion launches on disposable iOS simulators."""

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import tempfile
import time

from PIL import Image, ImageChops, ImageStat

import peel_ios
from peel_ios import ROOT, TRIPLE, simctl
from peel_visual import compare

IOS = ROOT / "crates/bruhs-mobile/ios"


def verify_entitlements(binary):
    # CoreSimulator reads this embedded section. Ad hoc signing alone is insufficient.
    commands = subprocess.check_output(["xcrun", "otool", "-l", binary], text=True)
    section = re.search(
        r"sectname __entitlements\s+segname __TEXT\s+addr \S+\s+size (\S+)\s+offset (\d+)",
        commands,
    )
    if not section:
        raise ValueError(f"{binary.name} has no simulated entitlements")
    size, offset = (int(value, 0) for value in section.groups())
    with binary.open("rb") as handle:
        handle.seek(offset)
        actual = plistlib.loads(handle.read(size))
    if actual != plistlib.loads((IOS / "Simulator.entitlements").read_bytes()):
        raise ValueError(f"{binary.name} does not match the simulator Keychain group")


def build(directory, target, reader, *, actions=False):
    info = plistlib.loads((IOS / "Info.plist").read_bytes())
    binary = "bruhs-mobile"
    features = [] if reader and actions else [
        "--no-default-features", "--features", "peel-reader" if reader else "gpui"
    ]
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "bruhs-mobile", *features, "--bin", binary,
         "--target", TRIPLE], cwd=ROOT, check=True,
        env={**os.environ, "IPHONEOS_DEPLOYMENT_TARGET": info["MinimumOSVersion"]},
    )
    app = directory / ("bruhs-mobile-peel.app" if reader else "bruhs-mobile.app")
    app.mkdir()
    if not reader:
        scenes = info["UIApplicationSceneManifest"]["UISceneConfigurations"]
        scenes["UIWindowSceneSessionRoleApplication"][0]["UISceneDelegateClassName"] = "GPUIIosSceneDelegate"
    executable = app / info["CFBundleExecutable"]
    shutil.copy2(target / TRIPLE / "debug" / binary, executable)
    (app / "Info.plist").write_bytes(plistlib.dumps(info))
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
    verify_entitlements(executable)
    return app, info["CFBundleIdentifier"]


def capture(uid, bundle, output, label):
    simctl("ui", uid, "appearance", "light")
    app, identifier = bundle
    simctl("install", uid, str(app))
    nonce = str(time.time_ns())
    data = Path(simctl("get_app_container", uid, identifier, "data"))
    launch = subprocess.check_output(
        ["xcrun", "simctl", "launch", uid, identifier],
        env={**os.environ, "SIMCTL_CHILD_BRUHS_SMOKE_ID": nonce}, text=True, timeout=90,
    )
    pid = int(launch.strip().split(":")[-1])
    if label == "shipping":
        marker = data / "tmp" / f"bruhs-frame-{nonce}"
        for _ in range(120):
            if marker.is_file():
                break
            time.sleep(0.5)
        else:
            raise RuntimeError("Shipping companion did not reach its first frame")
    stable_frame(uid, pid, output / f"{label}-light.png")
    simctl("ui", uid, "appearance", "dark")
    stable_frame(uid, pid, output / f"{label}-dark.png")
    simctl("terminate", uid, identifier)


def stable_frame(uid, pid, path):
    time.sleep(2)
    previous = None
    for _ in range(15):
        os.kill(pid, 0)
        simctl("io", uid, "screenshot", str(path))
        with Image.open(path) as frame:
            rgb = frame.convert("RGB")
        width, height = rgb.size
        # Ignore the status bar and home indicator only when checking for blank frames.
        body = rgb.crop((0, round(height * 0.08), width, round(height * 0.96)))
        if (previous is not None and max(ImageStat.Stat(body).stddev) > 1
                and not ImageChops.difference(rgb, previous).getbbox()):
            os.kill(pid, 0)
            # Simulator screenshots may be RGB. Compare opaque RGBA consistently.
            rgb.convert("RGBA").save(path)
            return
        previous = rgb
        time.sleep(1)
    raise RuntimeError(f"{path.name} never reached a stable, nonblank frame")


def compare_launch(output, device, runtime, shipping, reader, checks=None):
    # Install the replacement over the reference on an empty device. No existing
    # device, pairing, simulator container or account is used.
    uid = simctl("create", "Peel first launch", device, runtime)
    try:
        simctl("bootstatus", uid, "-b", timeout=240)
        simctl("status_bar", uid, "override", "--time", "9:41")
        capture(uid, shipping, output, "shipping")
        capture(uid, reader, output, "peel")
        modes = ("light", "dark")
        # Require the actual content background to track the OS.
        for mode in modes:
            with Image.open(output / f"peel-{mode}.png") as frame:
                background = frame.convert("L").getpixel((1, frame.height // 2))
            if (background < 128) != (mode == "dark"):
                raise RuntimeError(f"Peel did not adopt {mode} appearance")
        if checks:
            bundle, layout = checks
            peel_ios.check_controls(uid, bundle, device, layout)
        return {
            mode: compare(output / f"shipping-{mode}.png", output / f"peel-{mode}.png")
            for mode in modes
        }
    finally:
        subprocess.run(["xcrun", "simctl", "shutdown", uid], check=False)
        simctl("delete", uid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", default="com.apple.CoreSimulator.SimRuntime.iOS-26-5")
    parser.add_argument("--phone", default="com.apple.CoreSimulator.SimDeviceType.iPhone-17")
    parser.add_argument("--tablet", default="com.apple.CoreSimulator.SimDeviceType.iPad-Pro-11-inch-M5-12GB")
    parser.add_argument("--require-match", action="store_true")
    parser.add_argument("--check-controls", action="store_true",
                        help="Also exercise the separate UIKit probe on each disposable device")
    args = parser.parse_args()
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT,
    )
    target = Path(json.loads(metadata)["target_directory"])
    target.mkdir(exist_ok=True, parents=True)
    run = Path(tempfile.mkdtemp(dir=target, prefix="peel-ios-launch-"))
    print(run, flush=True)
    results = {}
    with tempfile.TemporaryDirectory(prefix="peel-companions-") as directory:
        shipping = build(Path(directory), target, False)
        reader = build(Path(directory), target, True)
        probe = Path(directory) / "PeelChecks.app"
        if args.check_controls:
            peel_ios.build(probe)
        for name, device in (("phone", args.phone), ("tablet", args.tablet)):
            (run / name).mkdir()
            layout = "compact" if name == "phone" else "wide"
            checks = (probe, layout) if args.check_controls else None
            appearances = compare_launch(run / name, device, args.runtime, shipping, reader, checks)
            for mode, result in appearances.items():
                key = f"{name}-{mode}"
                results[key] = {"device": device, "runtime": args.runtime, **result}
                print(f"{key} {result['over_8'] / result['pixels']:.2%} of pixels differ by >8", flush=True)
            (run / "report.json").write_text(json.dumps(results, indent=2) + "\n")
    if args.require_match and any(result["different"] for result in results.values()):
        raise SystemExit("Visual mismatch")


if __name__ == "__main__":
    main()
