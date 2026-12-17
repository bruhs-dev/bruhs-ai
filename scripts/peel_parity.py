#!/usr/bin/env python3
"""Compare Peel with the normal desktop workspace using isolated synthetic data."""

import argparse
import hashlib
import os
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "crates/bruhs-peel/tests/fixtures/sidebar.json"
ACTIONS = {"redraw", "search-hit", "search-miss", "clear-search",
           "previous-thread-wrap", "hide-sidebar", "show-sidebar"}
VISUAL_SCENES = ACTIONS | {"tasks", "tasks-board", "task-card", "task-moved",
                          "task-detail", "task-calendar", "task-delete",
                          "agenda-find", "agenda-plan", "agenda-calendar", "agenda-meetings",
                          "thread-details", "rename", "snooze-options", "snooze-custom", "keyboard"}
REVIEW_SCENES = {"review-open", "review-find", "review-viewed", "review-git"}
PANEL_SCENES = {"panel-launcher", "panel-tasks", "panel-resized"}
INLINE_SCENES = {"show-sidebar", "inline-hidden"}


def capture(command, snapshot, images=None, *, inline=False):
    with tempfile.TemporaryDirectory(prefix="bruhs-native-perf-") as directory:
        run = subprocess.run(
            [*command, "--native-performance", "--threads", "512", "--warmups", "0",
             "--samples", "1", "--fixture-dir", directory, "--keep-input",
             *(["--visual-inline" if inline else "--visual-reference"] if images is not None else [])],
            cwd=ROOT, text=True, stdout=subprocess.PIPE, check=True, timeout=600,
        )
        data = (Path(directory) / "input.json").read_bytes()
        if images is not None:
            for name in (INLINE_SCENES if inline else VISUAL_SCENES | PANEL_SCENES | REVIEW_SCENES):
                shutil.copyfile(Path(directory) / f"{name}.png", images / f"{name}.png")
    records = {}
    tag_name = "NATIVE_PERFORMANCE_RESULT" if images is None else "NATIVE_VISUAL_RESULT"
    for line in run.stdout.splitlines():
        tag, _, payload = line.partition(" ")
        if tag in ("NATIVE_FIXTURE_INPUT", tag_name):
            records[tag] = json.loads(payload)
    source = records["NATIVE_FIXTURE_INPUT"]
    result = records[tag_name]
    if source["cfg_test"] or source["binary"] != "bruhs-native-performance":
        raise ValueError("expected the normal native desktop binary")
    if len(data) != source["input_bytes"] or hashlib.sha256(data).hexdigest() != source["input_sha256"]:
        raise ValueError("Workspace input differs from the bytes loaded by the native desktop")
    snapshot.write_bytes(data)
    if result["threads"] != 512 or set(result["rows"]) != ACTIONS:
        raise ValueError("unexpected desktop workload")
    cases = {}
    for name, samples in result["rows"].items():
        sample, = samples
        observed = sample["validation"]
        cases[name] = {key: observed[key] for key in (
            "active_thread_id", "sidebar_visible", "sidebar_query",
            "sidebar_order_ids", "sidebar_order_sha256",
        )}
    projection = {"threads": result["threads"], "cases": cases}
    if images is not None:
        if projection != json.loads(FIXTURE.read_text()):
            raise ValueError("Visual reference behavior differs from the saved desktop cases")
        sample = result["rows"]["redraw"][0]
        width = 1720 if inline else 1280
        if sample["viewport_width"] != width:
            raise ValueError(f"Reference requires room for a {width} point window")
        return int(sample["viewport_height"])
    return projection


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--record", action="store_true",
                        help="replace the saved reference after reviewing desktop changes")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="bruhs-peel-replay-") as directory:
        compare(Path(directory) / "input.json", args.record)


def compare(snapshot, record):
    reference = capture([
        "cargo", "run", "--locked", "-p", "bruhs-desktop", "--bin",
        "bruhs-native-performance", "--features", "native-performance", "--",
    ], snapshot)
    if record:
        FIXTURE.parent.mkdir(parents=True, exist_ok=True)
        FIXTURE.write_text(json.dumps(reference, indent=2, sort_keys=True) + "\n")
    elif reference != json.loads(FIXTURE.read_text()):
        raise SystemExit("Desktop behavior changed. Review before recording a new reference.")
    replay = subprocess.run(
        ["cargo", "test", "--locked", "-p", "bruhs-peel", "--lib",
         "--", "--exact", "tests::sidebar_matches_native_desktop"],
        cwd=ROOT, text=True, stdout=subprocess.PIPE,
        env={**os.environ, "BRUHS_PEEL_FIXTURE_INPUT": str(snapshot)},
    )
    print(replay.stdout, end="")
    replay.check_returncode()
    if "test result: ok. 1 passed;" not in replay.stdout:
        raise SystemExit("The Peel replay did not run")


if __name__ == "__main__":
    main()
