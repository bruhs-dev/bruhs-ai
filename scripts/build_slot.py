"""Run one heavy build at a time across every worktree of this repository.

    python3 scripts/build_slot.py cargo test -p bruhs-peel --lib --no-run

Two builds side by side compete for memory, and limiting each to one job leaves
most cores idle. This queues them, gives the running one most of the cores and turns
on incremental compilation. Old incremental sessions are trimmed after each build
(`BRUHS_TARGET_INCREMENTAL_GIB`, default 8 GiB).
Wrap only the build. Tests, simulators and app runs that follow don't need the slot.
A command started inside the slot runs directly, so scripts can nest.
"""

import fcntl
import os
from pathlib import Path
import subprocess
import sys
import time

from target_budget import GIB, _env_gib, prune_incremental

HELD = "BRUHS_BUILD_SLOT"


def settings(env, cores):
    """Leave a third of the cores for the desktop, unless the caller chose a job count."""
    return {"CARGO_BUILD_JOBS": str(max(1, cores * 2 // 3)), "CARGO_INCREMENTAL": "1", **env, HELD: "1"}


def git_path(option):
    return Path(subprocess.check_output(["git", "rev-parse", "--path-format=absolute", option], text=True).strip())


def main(command):
    if not command:
        sys.exit("usage: scripts/build_slot.py COMMAND [ARG ...]")
    if HELD in os.environ:
        return subprocess.call(command)
    shared, target = git_path("--git-common-dir"), git_path("--show-toplevel") / "target"
    start = time.monotonic()
    with (shared / "bruhs-build.lock").open("a") as gate:
        fcntl.flock(gate, fcntl.LOCK_EX)
        print(f"Build slot acquired after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
        # The build inherits the lock, so killing only this wrapper doesn't admit a second build.
        code = subprocess.call(command, env=settings(os.environ, os.cpu_count() or 1), pass_fds=(gate.fileno(),))
        limit = int(_env_gib("BRUHS_TARGET_INCREMENTAL_GIB", 8) * GIB)
        prune_incremental(Path(os.environ.get("CARGO_TARGET_DIR", target)), max_bytes=limit)
        return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
