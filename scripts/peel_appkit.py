#!/usr/bin/env python3
"""Check desktop workflows and keyboard focus after a normal Mac application launch."""

import argparse
from datetime import datetime
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SCENES = {
    "steering": "AppKit steering delivery and draft recovery passed",
    "launcher": "AppKit panel launcher passed",
    "file-browser": "AppKit project file browser passed",
    "background-tasks": "AppKit background task controls passed",
    "thread-find": "AppKit per-thread Find and focus passed",
    "queue": "AppKit queue, Return, edit, row remove and draft recovery passed",
    "composer": "AppKit composer focus and drops passed",
    "reader": "AppKit live Markdown, selection, position, focus, tool and completion passed",
    "fields": "AppKit field colors, selection and undo passed",
    "dock": "AppKit dock passed",
    "task-details": "AppKit Task details passed",
    "task-planning": "AppKit Task planning passed",
    "workbench": "AppKit Workbench and scheduling passed",
    "api": "AppKit API client passed",
    "meeting-speakers": "AppKit Meeting speakers passed",
    "notes": "AppKit Linked notes passed",
    "people": "AppKit People passed",
    "plugins": "AppKit Plugins passed",
    "devices": "AppKit Devices passed",
    "transcript": "AppKit live transcript passed",
    "composer-files": "AppKit draft attachments passed",
    "workspace": "AppKit Workspace passed",
    "database": "AppKit Databases passed",
    "crew": "AppKit Crew and Rooms passed",
    "board-library": "AppKit board library passed",
    "board-proposals": "AppKit board proposals passed",
    "board-reject": "AppKit board proposals rejected",
    "provider-setup": "AppKit Provider setup passed",
    "project-settings": "AppKit Project settings passed",
    "automations": "AppKit scheduled tasks passed",
    "creation": "AppKit palette creation passed",
    "capture": "AppKit global capture passed",
    "move-in": "AppKit Move in passed",
    "prediction": "AppKit next prompt passed",
    "maintenance": "AppKit Maintenance settings passed",
    "notifications": "AppKit Notifications passed",
    "terminal-workspace": "AppKit Terminal workspace passed",
    "appearance": "AppKit Appearance settings passed",
    "zoom": "AppKit workspace zoom passed",
    "usage-limits": "AppKit Usage limits passed",
    "diagnostics": "AppKit Diagnostics passed",
    "shortcuts": "AppKit Shortcuts passed",
    "vault": "AppKit Vault settings passed",
    "environments": "AppKit Environments settings passed",
    "backup": "AppKit Backup settings passed",
    "meeting-dock": "AppKit meeting dock passed",
    "meetings": "AppKit Meetings settings passed",
    "thread-import": "AppKit thread import passed",
    "calendar-conflict": "AppKit Calendar conflicts passed",
    "search-details": "AppKit selected search records passed",
    "calendar-card": "AppKit Calendar event previews passed",
    "calendar-sources": "AppKit Calendar sources passed",
    "local-inbox": "AppKit local Inbox passed",
    "inbox": "AppKit saved Inbox passed",
    "inbox-split": "AppKit split mail passed",
    "knowledge": "AppKit Knowledge backlinks passed",
}


def compare_controls(directory, candidate):
    import numpy as np
    from PIL import Image
    from peel_perceptual import LIMITS, failures, measure

    cases = {}
    for mode in ("light", "dark"):
        base = directory / mode
        scale = float((base / "scale.txt").read_text())
        for state in ("day", "week", "saved"):
            with Image.open(base / f"{state}-appkit.png") as native, Image.open(base / f"{state}-{candidate}.png") as cpu:
                metrics = measure(native, cpu, scale)
                changed = np.any(np.asarray(native) != np.asarray(cpu), axis=2)
                name = f"{mode}/{state}"
                failed = failures(metrics)
                cases[name] = dict(metrics, scale=scale, failures=failed, changed_pixels=int(changed.sum()))
                print(name, "failed " + ", ".join(failed) if failed else "passed")
    report = directory / ("report.json" if candidate == "cpu" else "drawn-report.json")
    report.write_text(json.dumps(dict(limits=LIMITS, cases=cases), indent=2) + "\n")
    passed = sum(not case["failures"] for case in cases.values())
    print(f"{passed}/{len(cases)} pairs within visual limits. See {report}")
    return passed == len(cases)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--scene", choices=SCENES, help="Replay one native scene for Peel development")
    mode.add_argument("--media", action="store_true", help="Check inline images, audio, video, PDF, widget isolation, Find and sent and question file previews")
    mode.add_argument("--credentials", action="store_true", help="Check secure entry, keyboard navigation and long credential reviews")
    mode.add_argument("--branch", action="store_true", help="Check branch menu accessibility, paste routing and pull requests")
    mode.add_argument("--reader", action="store_true", help="Check live Markdown selection, reading position and tail following")
    mode.add_argument("--library", action="store_true", help="Exercise saved Knowledge, People, Meetings, Life and license browsing with synthetic data")
    mode.add_argument("--boards", action="store_true", help="Exercise native whiteboard gestures and keyboard editing")
    mode.add_argument("--fields", type=Path, metavar="CAPTURES", help="Check custom fields, focus and undo with native and drawn buttons")
    mode.add_argument("--dock", nargs="?", const=True, type=Path, metavar="CAPTURES", help="Exercise the workspace with native and drawn buttons and optionally save composer captures")
    mode.add_argument("--preview", action="store_true", help="Exercise the preview with an isolated loopback page")
    mode.add_argument("--reference", type=Path, help="Compare CPU and native Bruhs controls and save paired PNGs")
    parser.add_argument("--hybrid", action="store_true", help="Require the Metal compositor in the whiteboard probe")
    parser.add_argument("--require-match", action="store_true", help="Fail when a control pair exceeds the perceptual limits")
    options = parser.parse_args()
    if options.require_match and not options.reference:
        parser.error("--require-match needs --reference")
    if options.hybrid and not options.boards:
        parser.error("--hybrid needs --boards")
    library = options.library
    background_library = library and os.environ.get("PEEL_CAPTURE_BACKGROUND") == "1"
    probes = [
        ("--library", "AppKit library passed"),
        ("--library-write", "AppKit library write passed"),
        ("--people-write", "AppKit People write passed"),
        ("--meeting-history", "AppKit meeting history passed"),
        ("--life-write", "AppKit Life write passed"),
        ("--licenses", "AppKit license browser passed"),
    ] if library else [("--boards", "AppKit whiteboards passed")] if options.boards else [("--preview", "AppKit preview passed")] if options.preview else [("--sharing-frontmost", "AppKit phone access passed")]
    if options.reader:
        probes = [(f"--{mode}{scene}", SCENES["reader"])
                  for scene in ("", "-edit", "-inline") for mode in ("reader", "follow")]
        probes.append(("--reader-choice", "AppKit streaming choice, keyboard focus and reading position passed"))
    if options.media:
        probes = [("--media", "audio resized, video decoded and closed, PDF rendered"),
                  ("--widgets", "AppKit sandboxed Counter saved its state, resized and closed"),
                  ("--attachments", "AppKit sent and question file previews passed"),
                  ("--question", "AppKit questions, number keys, focused custom answer, stale choice, navigation and draft passed")]
    if options.credentials:
        probes = [("--secret", "AppKit credential card passed"),
                  ("--secret-compact", "AppKit compact credential review passed")]
    if options.branch:
        probes = [("--branch", "AppKit branch chip, switcher, Edit paste routing and # pull requests passed")]
    features = []
    if options.fields:
        probes = [(name, SCENES["fields"])
                  for name in ("--fields", "--drawn-fields")]
    if options.dock:
        probes = [("--dock", SCENES["dock"]), ("--drawn-dock", SCENES["dock"])]
    if options.scene:
        probes = [("--" + options.scene, SCENES[options.scene])]
        if options.scene == "calendar-conflict":
            probes = [("--calendar-conflict", f"AppKit Calendar conflicts passed {case}") for case in ("local", "remote", "both")]
        if options.scene == "transcript":
            probes = [("--transcript", f"AppKit live transcript passed {case}") for case in ("wide", "narrow", "wide-tail", "narrow-tail")]
        if options.scene == "composer-files":
            probes = [("--composer-files", f"AppKit draft attachments passed {case}") for case in ("single", "multi", "many", "error")]
        if options.scene == "workspace":
            probes = [("--workspace", f"AppKit Workspace passed {case}") for case in ("empty", "general", "project")]
        folder = ROOT / "target/peel-dev" / options.scene
        folder.mkdir(parents=True, exist_ok=True)
        print(f"Captures in {folder}", flush=True)
    if options.scene in ("calendar-card", "calendar-conflict"):
        features = ["--features", "test-support"]
    if options.reference:
        features = ["--features", "test-support"]
        probes = [(f"--{host}-{mode}", "AppKit reference controls passed")
                  for host in ("reference", "drawn") for mode in ("light", "dark")]
    result = subprocess.check_output(
        ["cargo", "build", "--locked", "-p", "bruhs-peel", "--example", "appkit",
         *features, "--message-format=json-render-diagnostics"], cwd=ROOT, text=True,
    )
    executable, = (row["executable"] for row in map(json.loads, result.splitlines())
                   if row.get("executable") and row["target"]["name"] == "appkit")
    with tempfile.TemporaryDirectory(prefix="peel-appkit-") as directory:
        root = Path(directory)
        app = root / "PeelChecks.app"
        contents = app / "Contents"
        binary = contents / "MacOS" / "PeelChecks"
        binary.parent.mkdir(parents=True)
        shutil.copy2(executable, binary)
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "dev.bruhs.peel.localchecks",
            "CFBundleExecutable": binary.name,
            "CFBundleName": binary.name,
            "CFBundlePackageType": "APPL",
            "CFBundleVersion": "1",
            "NSHighResolutionCapable": True,
        }))
        subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
        for option, marker in probes:
            stdout, stderr = root / f"{option}.out", root / f"{option}.err"
            renderer = ["--env", "PEEL_RENDERER=hybrid"] if options.hybrid else []
            if options.reader:
                renderer = ["--env", "BRUHS_REPLY_SAMPLES=0"]
            if options.reference or options.dock or options.fields:
                backend = "reference" if option.startswith("--drawn-") else "native"
                renderer = ["--env", f"PEEL_RENDERER={backend}"]
            args = [str(options.reference.resolve() / option.rsplit("-", 1)[1])] if options.reference else []
            if options.branch or options.credentials or (options.media and option != "--question"):
                args = [str(root)]
            captures = options.fields or options.dock
            if isinstance(captures, Path):
                args = [str(captures.resolve() / backend)]
            action = option.replace("--drawn-", "--") if captures else option
            if options.scene:
                renderer = ["--env", "PEEL_RENDERER=native"]
                if options.scene == "reader":
                    renderer.extend(["--env", "BRUHS_REPLY_SAMPLES=0", "--env", f"PEEL_REPLY_CAPTURE={folder}"])
                else:
                    args = [str(folder)]
            if options.scene in ("workspace", "composer-files", "transcript", "calendar-conflict"):
                args.append(marker.split()[-1])
            if library or options.scene in ("background-tasks", "steering", "launcher", "file-browser", "workspace", "board-library", "board-proposals", "board-reject", "composer-files", "transcript", "calendar-conflict", "search-details"):
                renderer.extend(["--env", f"HOME={root}", "--env", f"CFFIXED_USER_HOME={root}"])
            if options.scene in ("calendar-card", "calendar-conflict"):
                clock = datetime.now().replace(hour=10, minute=15, second=0, microsecond=0)
                renderer.extend(["--env", f"BRUHS_VISUAL_PLAN_MS={int(clock.timestamp()) * 1000}"])
            if background_library or options.scene in ("background-tasks", "steering", "launcher", "file-browser", "workspace", "board-library", "board-proposals", "board-reject", "composer-files", "transcript", "task-details", "task-planning", "workbench", "notes", "people", "plugins", "devices", "api", "database", "crew", "project-settings", "provider-setup", "automations", "creation", "inbox", "inbox-split", "knowledge", "capture", "calendar-card", "calendar-conflict", "search-details", "calendar-sources", "local-inbox", "thread-import", "move-in", "prediction", "maintenance", "notifications", "terminal-workspace", "shortcuts", "diagnostics", "usage-limits", "appearance", "zoom", "vault", "environments", "backup", "meetings", "meeting-dock", "meeting-speakers"):
                renderer.extend(["-g", "--env", "PEEL_CAPTURE_BACKGROUND=1"])
            subprocess.run(["open", "-nW", *renderer, "--stdout", stdout, "--stderr", stderr,
                            app, "--args", action, *args], check=True, timeout=60 if options.dock or options.scene == "dock" else 30)
            if (library or options.scene == "task-details") and "Could not save chat before closing:" in stderr.read_text():
                raise RuntimeError(f"{action} failed to save on close. {stderr.read_text()}")
            if marker not in stdout.read_text():
                raise RuntimeError(f"{option} or key window check failed. {stderr.read_text()}")
            if options.hybrid and "Metal board attached" not in stdout.read_text():
                raise RuntimeError("Missing Metal board layer")
            print(stdout.read_text().strip())
    if options.reference:
        outcomes = [compare_controls(options.reference, host) for host in ("cpu", "drawn")]
        if options.require_match and not all(outcomes):
            raise SystemExit(1)


if __name__ == "__main__":
    main()
