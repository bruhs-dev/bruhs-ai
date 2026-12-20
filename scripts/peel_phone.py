#!/usr/bin/env python3
"""Drive the default iOS client against the Peel desktop's loopback host and a synthetic agent."""

import argparse
import json
import os
from pathlib import Path
import select
import shutil
import subprocess
import tempfile
import time
from urllib.parse import urlsplit

from peel_ios import ROOT, simctl
from peel_ios_pair import check
from peel_ios_visual import IOS, build


def desktop_test():
    artifacts = subprocess.check_output(
        ["cargo", "test", "--locked", "--offline", "-p", "bruhs-desktop", "--bin",
         "bruhs-desktop", "--no-run", "--message-format=json-render-diagnostics"],
        text=True, cwd=ROOT,
    )
    binary, = (row["executable"] for row in map(json.loads, artifacts.splitlines())
               if row.get("executable") and row["target"]["name"] == "bruhs-desktop")
    return binary


def read_offer(process):
    deadline = time.monotonic() + 30
    while select.select([process.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
        line = process.stdout.readline()
        if not line:
            break
        if b"PEEL_OFFER " in line:
            offer = line.split(b"PEEL_OFFER ", 1)[1].strip().decode()
            url = urlsplit(offer)
            if url.scheme != "https" or url.hostname != "localhost" or not url.port:
                raise RuntimeError("Expected a local pinned desktop offer")
            return offer
    raise RuntimeError("The desktop test did not issue a pairing offer")


def switch(uid, output, identifier, app, *, type_draft):
    simctl("terminate", uid, identifier)
    simctl("install", uid, str(app))
    flow = output / ("gpui.yaml" if type_draft else "peel.yaml")
    draft = "Leave these notes unsent"
    prepare = f"""- tapOn: "Message Bruhs"
- inputText: "{draft}"
""" if type_draft else ""
    flow.write_text(f"""appId: {identifier}
---
- launchApp
- extendedWaitUntil:
    visible: ".*Orchard planning.*"
    timeout: 20000
- tapOn: ".*Orchard planning.*"
- extendedWaitUntil:
    visible: ".*The fixture is ready.*"
    timeout: 20000
- assertVisible: ".*Check the orchard.*"
- assertVisible: "Thread model, .*next.*"
- assertNotVisible: ".*Private desktop draft.*"
{prepare}- assertVisible: "{draft}"
- waitForAnimationToEnd
""")
    check(uid, flow, "", output)


def drive(uid, binary, output, identifier, app, fallback, scenario):
    test, flow = {
        "reviews": ("paired_simulator", "peel-phone.yaml"),
        "terminal": ("paired_terminal", "peel-phone-terminal.yaml"),
        "scratch": ("paired_scratch", "peel-phone-scratch.yaml"),
        "projects": ("paired_projects", "peel-phone-projects.yaml"),
        "diff": ("paired_diff", "peel-phone-diff.yaml"),
    }[scenario]
    with subprocess.Popen(
        [binary, "--ignored", "--exact", f"phone::tests::simulator::{test}", "--nocapture"],
        cwd=ROOT / "crates/bruhs-desktop", env={**os.environ, "BRUHS_PHONE_SIMULATOR": "loopback"},
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0,
    ) as process:
        try:
            offer = read_offer(process)
            check(uid, IOS / "maestro" / flow, offer, output)
            if fallback:
                switch(uid, output, identifier, fallback, type_draft=True)
                switch(uid, output, identifier, app, type_draft=False)
            stdout, _ = process.communicate(b"done\n", timeout=30)
            if process.returncode or b"test result: ok. 1 passed;" not in stdout:
                raise RuntimeError(f"Desktop did not confirm {test} and its private draft")
        finally:
            if process.poll() is None:
                process.stdin.close()
                try:
                    process.wait(timeout=12)
                except subprocess.TimeoutExpired:
                    process.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    parser.set_defaults(scenario="reviews")
    mode.add_argument("--scratch", dest="scenario", action="store_const", const="scratch",
                      help="create and use a device-scoped scratch chat after desktop consent")
    mode.add_argument("--projects", dest="scenario", action="store_const", const="projects",
                      help="create a thread in an existing project with a separately authorized phone")
    mode.add_argument("--diff", dest="scenario", action="store_const", const="diff",
                      help="read a temporary Git working tree through an explicit diff grant")
    mode.add_argument("--terminal", dest="scenario", action="store_const", const="terminal",
                      help="send text and explicit keys to an inert desktop terminal fixture")
    mode.add_argument("--rollback", action="store_true",
                        help="install the GPUI fallback and return to Peel with an unsent phone draft")
    args = parser.parse_args()
    if not shutil.which("maestro"):
        raise SystemExit("Install Maestro and add its bin directory to PATH")
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT,
    )
    target = Path(json.loads(metadata)["target_directory"])
    output = Path(tempfile.mkdtemp(dir=target, prefix="peel-phone-"))
    print(output, flush=True)
    binary = desktop_test()
    with tempfile.TemporaryDirectory(prefix="peel-phone-app-") as tmp:
        app, identifier = build(Path(tmp), target, True, actions=True)
        fallback = None
        if args.rollback:
            fallback, reference = build(Path(tmp), target, False)
            if identifier != reference:
                raise RuntimeError("The fallback must use the same application identifier")
        uid = simctl("create", "Peel phone", "com.apple.CoreSimulator.SimDeviceType.iPhone-17",
                     "com.apple.CoreSimulator.SimRuntime.iOS-26-5")
        try:
            simctl("bootstatus", uid, "-b", timeout=240)
            simctl("install", uid, str(app))
            drive(uid, binary, output, identifier, app, fallback, args.scenario)
            if args.scenario == "scratch":
                print("Peel desktop and iOS scratch consent, folder, model and draft isolation passed")
            elif args.scenario == "projects":
                print("Peel desktop and iOS project creation, model selection and draft isolation passed")
            elif args.scenario == "diff":
                print("Peel desktop and iOS read-only Git diff and draft isolation passed")
            elif args.scenario == "terminal":
                print("Peel desktop and iOS synthetic terminal input, output and draft isolation passed")
            else:
                print("Peel desktop and iOS prompt, model, tool approval, question, draft isolation and reconnect passed")
        finally:
            simctl("delete", uid)


if __name__ == "__main__":
    main()
