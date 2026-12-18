#!/usr/bin/env python3
"""Check desktop workflows and keyboard focus after a normal Mac application launch."""

import argparse
import json
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", action="store_true", help="Exercise saved Knowledge, People, Meetings, Life and license browsing with synthetic data")
    parser.add_argument("--boards", action="store_true", help="Exercise native whiteboard gestures and keyboard editing")
    parser.add_argument("--preview", action="store_true", help="Exercise the preview with an isolated loopback page")
    parser.add_argument("--hybrid", action="store_true", help="Require the Metal compositor in the whiteboard probe")
    options = parser.parse_args()
    if options.hybrid and (not options.boards or options.library or options.preview):
        parser.error("--hybrid needs --boards alone")
    library = options.library
    probes = [
        ("--library", "AppKit library passed"),
        ("--library-write", "AppKit library write passed"),
        ("--people-write", "AppKit People write passed"),
        ("--meeting-history", "AppKit meeting history passed"),
        ("--life-write", "AppKit Life write passed"),
        ("--licenses", "AppKit license browser passed"),
    ] if library else [("--boards", "AppKit whiteboards passed")] if options.boards else [("--preview", "AppKit preview passed")] if options.preview else [("--sharing-frontmost", "AppKit phone access passed")]
    result = subprocess.check_output(
        ["cargo", "build", "--locked", "-p", "bruhs-peel", "--example", "appkit",
         "--message-format=json-render-diagnostics"], cwd=ROOT, text=True,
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
            subprocess.run(["open", "-nW", *renderer, "--stdout", stdout, "--stderr", stderr,
                            app, "--args", option], check=True, timeout=30)
            if marker not in stdout.read_text():
                raise RuntimeError(f"{option} or key window check failed. {stderr.read_text()}")
            if options.hybrid and "Metal board attached" not in stdout.read_text():
                raise RuntimeError("Missing Metal board layer")
            print(stdout.read_text().strip())


if __name__ == "__main__":
    main()
