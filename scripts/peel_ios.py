#!/usr/bin/env python3
"""Build the offline Peel UIKit probe and run it on fresh iPhone and iPad simulators."""

import argparse
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
BUNDLE = "dev.bruhs.peel.checks"
TRIPLE = "aarch64-apple-ios-sim"


def simctl(*args, timeout=90):
    return subprocess.check_output(
        ["xcrun", "simctl", *args], text=True, timeout=timeout
    ).strip()


def build(bundle):
    env = {**os.environ, "IPHONEOS_DEPLOYMENT_TARGET": "15.0"}
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "bruhs-peel", "--example", "uikit",
         "--target", TRIPLE],
        check=True, cwd=ROOT, env=env,
    )
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT
    )
    target = Path(json.loads(metadata)["target_directory"])
    bundle.mkdir()
    shutil.copy2(target / TRIPLE / "debug/examples/uikit", bundle / "PeelChecks")
    scene = {"UISceneConfigurationName": "Default Configuration",
             "UISceneDelegateClassName": "PeelSceneDelegate"}
    info = {
        "CFBundleIdentifier": BUNDLE,
        "CFBundleExecutable": "PeelChecks",
        "CFBundleName": "PeelChecks",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
        "CFBundleShortVersionString": "0.1.0",
        "MinimumOSVersion": "15.0",
        "UIDeviceFamily": [1, 2],
        "UILaunchScreen": {},
        "UIApplicationSceneManifest": {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {"UIWindowSceneSessionRoleApplication": [scene]},
        },
    }
    (bundle / "Info.plist").write_bytes(plistlib.dumps(info))
    subprocess.run(["codesign", "--force", "--sign", "-", str(bundle)], check=True)


def check_controls(uid, bundle, device, layout):
    simctl("install", uid, str(bundle))
    flows = (
        (layout, []),
        ("checks", ["--checks"]),
        ("companion", ["--companion"]),
        ("paired", ["--paired"]),
        ("usage-off", ["--paired", "--grouped-directory", "--usage-off"]),
        ("connections", ["--connections"]),
        ("saved-offline", ["--saved-offline"]),
        ("cached-offline", ["--cached-offline"]),
        ("cached-denied", ["--cached-denied"]),
        ("cached-long", ["--cached-long"]),
        ("cached-switch", ["--cached-switch"]),
        ("saved-cancel", ["--saved-cancel"]),
        ("saved-denied", ["--saved-denied"]),
        ("thread-link", ["--thread-link"]),
        ("append-link", ["--append-link"]),
        ("repo-link", ["--repo-link"]),
        ("pull-link", ["--pull-link"]),
        ("pr-only", ["--pr-only"]),
        ("pr-restore", ["--pr-restore"]),
        ("pr-choose", ["--pr-choose"]),
        ("pr-pair", ["--pr-pair"]),
        ("pr-initial", ["--pr-initial"]),
        ("pair-review", ["--pair-review"]),
        ("pair-address", ["--pair-address"]),
        ("private-relay", ["--private-relay"]),
        ("invalid-link", ["--invalid-link"]),
        ("denied-link", ["--denied-link"]),
        ("replaced-link", ["--replaced-link"]),
        ("task-live", ["--task-live"]),
        ("task-board", ["--task-board"]),
        ("task-guest", ["--task-guest"]),
        ("task-pending", ["--task-pending"]),
        ("task-message", ["--task-message"]),
        ("task-proposal", ["--task-proposal"]),
        ("question", ["--question"]),
        ("question-radio", ["--question-radio"]),
        ("question-read", ["--question-read"]),
        ("approval", ["--approval"]),
        ("approval-deny", ["--approval-deny"]),
        ("approval-read", ["--approval-read"]),
        ("term-options", ["--term-options"]),
        ("term-saved", ["--term-saved"]),
        ("term-keys", ["--term-keys"]),
        ("model-current", ["--model-current"]),
        ("model-empty", ["--model-empty"]),
        ("model-failed", ["--model-failed"]),
        ("queue-offline", ["--queue-offline"]),
        ("queue-many", ["--queue-many"]),
        ("queue-retry", ["--queue-retry"]),
        ("queue-review", ["--queue-review"]),
        ("queue-reconnect", ["--queue-reconnect"]),
        ("model-busy", ["--model-busy"]),
        ("term-observe", ["--term-observe"]),
        ("term-lost", ["--term-lost"]),
        ("term-no-storage", ["--term-no-storage"]),
        ("settings", ["--paired", "--grouped-directory", "--settings"]),
        ("read-settings", ["--paired", "--grouped-directory", "--read-settings"]),
        ("offline-settings", ["--paired", "--grouped-directory", "--offline-settings"]),
        ("usage-history", ["--paired", "--grouped-directory", "--usage-history"]),
        ("usage-limits", ["--paired", "--grouped-directory", "--usage-limits"]),
        ("paired-search", ["--paired", "--grouped-directory", "--paired-search"]),
        ("paired-navigation", ["--paired", "--grouped-directory", "--paired-navigation"]),
        ("catalog-refresh", ["--paired", "--grouped-directory", "--catalog-refresh"]),
        ("field-refresh", ["--field-refresh"]),
        ("paired-pin", ["--paired", "--grouped-directory", "--paired-pin"]),
        ("paired-working", ["--paired", "--grouped-directory", "--paired-working"]),
        ("paired-projects", ["--paired", "--grouped-directory"]),
        ("paired-short-project", ["--paired", "--grouped-directory", "--short-project"]),
        ("paired-diff", ["--paired", "--diff"]),
        ("paired-diff-dense", ["--paired", "--diff", "--dense-diff"]),
        ("paired-review-return", ["--paired", "--review-return"]),
        ("paired-switch-drafts", ["--paired", "--switch-drafts"]),
        ("paired-rendering", ["--paired", "--rendering"]),
        ("message-options", ["--paired", "--message-options"]),
        ("paired-follow", ["--paired", "--follow"]),
        ("paired-live", ["--paired", "--live"]),
        ("paired-poll", ["--paired", "--poll"]),
        ("paired-details", ["--paired", "--details"]),
        ("paired-details-offline", ["--paired", "--details-offline"]),
        ("paired-recovery", ["--paired", "--recovery"]),
        ("reservation-conflict", ["--paired", "--creation", "--reservation-conflict"]),
        ("reservation-interrupt", ["--paired", "--creation", "--reservation-interrupt"]),
        ("paired-offline-resume", ["--paired", "--offline-resume"]),
        ("paired-read-only-resume", ["--paired", "--offline-resume", "--read-only-resume"]),
        ("pairing", ["--pairing"]),
        ("paired-history-reading", ["--paired", "--history", "--history-reading"]),
        ("paired-history", ["--paired", "--history"]),
        ("paired-creation", ["--paired", "--creation"]),
        ("paired-sizing", ["--paired", "--sizing", "--rotate"]),
    )
    check_flows(uid, device, flows)
    initial = simctl("ui", uid, "content_size")
    try:
        simctl("ui", uid, "content_size", "accessibility-extra-large")
        check_flows(uid, device, [
            ("saved-offline", ["--saved-offline"]),
            ("cached-offline", ["--cached-offline"]),
            ("cached-denied", ["--cached-denied"]),
            ("cached-long", ["--cached-long"]),
            ("cached-switch", ["--cached-switch"]),
            ("paired-diff-dense", ["--paired", "--diff", "--dense-diff"]),
            ("paired-follow", ["--paired", "--follow"]),
            ("paired-live", ["--paired", "--live"]),
            ("paired-poll", ["--paired", "--poll"]),
            ("paired-details", ["--paired", "--details"]),
            ("paired-details-offline", ["--paired", "--details-offline"]),
            ("paired-review-return", ["--paired", "--review-return"]),
            ("paired-switch-drafts", ["--paired", "--switch-drafts"]),
            ("paired-rendering", ["--paired", "--rendering"]),
            ("message-options", ["--paired", "--message-options"]),
            ("thread-link", ["--thread-link"]),
            ("append-link", ["--append-link"]),
            ("repo-link", ["--repo-link"]),
            ("pull-link", ["--pull-link"]),
            ("pr-only", ["--pr-only"]),
            ("pr-restore", ["--pr-restore"]),
            ("pr-choose", ["--pr-choose"]),
            ("pr-pair", ["--pr-pair"]),
            ("pr-initial", ["--pr-initial"]),
            ("pair-review", ["--pair-review"]),
            ("pair-address", ["--pair-address"]),
            ("private-relay", ["--private-relay"]),
            ("invalid-link", ["--invalid-link"]),
            ("task-board", ["--task-board"]),
            ("task-guest", ["--task-guest"]),
            ("task-pending", ["--task-pending"]),
            ("task-message", ["--task-message"]),
            ("task-proposal", ["--task-proposal"]),
            ("question", ["--question"]),
            ("approval", ["--approval"]),
            ("term-options", ["--term-options"]),
            ("term-saved", ["--term-saved"]),
            ("term-keys", ["--term-keys"]),
            ("model-current", ["--model-current"]),
            ("model-failed", ["--model-failed"]),
            ("queue-offline", ["--queue-offline"]),
            ("paired-recovery", ["--paired", "--recovery"]),
            ("reservation-conflict", ["--paired", "--creation", "--reservation-conflict"]),
            ("reservation-interrupt", ["--paired", "--creation", "--reservation-interrupt"]),
            ("paired-offline-resume", ["--paired", "--offline-resume"]),
            ("paired-read-only-resume", ["--paired", "--offline-resume", "--read-only-resume"]),
            ("queue-many", ["--queue-many"]),
            ("queue-retry", ["--queue-retry"]),
            ("paired-navigation", ["--paired", "--grouped-directory", "--paired-navigation"]),
            ("catalog-refresh", ["--paired", "--grouped-directory", "--catalog-refresh"]),
            ("field-refresh", ["--field-refresh"]),
            ("paired-pin", ["--paired", "--grouped-directory", "--paired-pin"]),
            ("paired-working", ["--paired", "--grouped-directory", "--paired-working"]),
            ("paired-history-reading", ["--paired", "--history", "--history-reading"]),
            ("paired-accessibility", ["--paired", "--sizing", "--rotate", "--accessibility-size"]),
        ])
    finally:
        simctl("ui", uid, "content_size", initial)


def check_flows(uid, device, flows):
    # The console bridge can lose the final line of a short-lived process.
    # Use fresh paths for each launch so a previous success cannot count.
    data = Path(simctl("get_app_container", uid, BUNDLE, "data"))
    for expected, args in flows:
        with tempfile.TemporaryDirectory(dir=data / "tmp") as tmp:
            out, err = Path(tmp) / "stdout", Path(tmp) / "stderr"
            launch = simctl("launch", f"--stdout={out}", f"--stderr={err}", uid, BUNDLE, *args)
            pid = int(launch.rsplit(":", 1)[-1])
            deadline = time.monotonic() + 60
            while True:
                try:
                    os.kill(pid, 0)
                except ProcessLookupError:
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError(f"{device} did not exit after {expected} checks")
                time.sleep(0.1)
            lines = out.read_text(errors="replace").splitlines() if out.exists() else []
            if err.exists():
                print(err.read_text(errors="replace"), end="", file=sys.stderr)
            if f"PEEL_UIKIT_PASS {expected}" not in lines:
                raise RuntimeError(f"{device} did not finish its {expected} checks")
            print(f"{device} passed ({expected})", flush=True)


def run(bundle, device, layout, runtime):
    # Always allocate a new device. Never install into or reset an existing simulator.
    uid = simctl("create", "Peel UI checks", device, runtime)
    try:
        simctl("bootstatus", uid, "-b", timeout=240)
        check_controls(uid, bundle, device, layout)
    finally:
        subprocess.run(["xcrun", "simctl", "shutdown", uid], check=False)
        simctl("delete", uid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime", default="com.apple.CoreSimulator.SimRuntime.iOS-26-5")
    parser.add_argument("--phone", default="com.apple.CoreSimulator.SimDeviceType.iPhone-17")
    parser.add_argument("--tablet", default="com.apple.CoreSimulator.SimDeviceType.iPad-Pro-11-inch-M5-12GB")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="peel-uikit-") as tmp:
        bundle = Path(tmp) / "PeelChecks.app"
        build(bundle)
        run(bundle, args.phone, "compact", args.runtime)
        run(bundle, args.tablet, "wide", args.runtime)


if __name__ == "__main__":
    main()
