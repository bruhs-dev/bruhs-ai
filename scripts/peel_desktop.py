"""Watch the opt-in debug desktop without reading or replacing a user's workspace."""

from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
import sys

import peel_gallery as live


def build():
    binary = "bruhs-desktop-peel"
    rows = subprocess.check_output(
        [
            "cargo",
            "build",
            "--offline",
            "--locked",
            "-p",
            "bruhs-desktop",
            "--bin",
            binary,
            "--features",
            "bruhs-peel/live-components",
            "--message-format=json-render-diagnostics",
        ],
        text=True,
    )
    (path,) = (
        row["executable"]
        for row in map(json.loads, rows.splitlines())
        if row.get("executable") and row["target"]["name"] == binary
    )
    return Path(path)


def watch_client(child, events):
    source = live.WORKSPACE.resolve()
    try:
        for batch in events:
            if (code := child.poll()) is not None:
                return code
            if source not in {Path(name).resolve() for _, name in batch}:
                continue
            try:
                payload = live.compile_workspace(source)
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                print(
                    f"{error}. Keeping the running app. Fix the component or restart for a full build.",
                    file=sys.stderr,
                )
                continue
            child.stdin.write((payload + "\n").encode("utf-8"))
            child.stdin.flush()
    except BrokenPipeError:
        return child.poll() or 0
    finally:
        try:
            child.stdin.close()
        except BrokenPipeError:
            pass
    return 0


def run():
    from peel_watch import watch

    with closing(watch([live.WORKSPACE.parent], [live.WORKSPACE])) as events:
        next(events)
        binary = build()
        child = subprocess.Popen(
            [binary],
            stdin=subprocess.PIPE,
            env=dict(os.environ, BRUHS_PEEL_LIVE_COMPONENTS="1"),
            start_new_session=sys.platform != "win32",
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if sys.platform == "win32" else 0,
        )
        print(f"Watching {live.WORKSPACE} in the desktop app. Ctrl-C detaches the watcher.", flush=True)
        return watch_client(child, events)
