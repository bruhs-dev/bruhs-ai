"""Run one heavy build at a time across every worktree of this repository.

    python3 scripts/build_slot.py cargo test -p bruhs-peel --lib --no-run

Two builds side by side compete for memory, and limiting each to one job leaves
most cores idle. This queues them and gives the running one most of the cores.
Wrap only the build. Tests, simulators and app runs that follow don't need the slot.
A command started inside the slot runs directly, so scripts can nest.
"""

import fcntl
import os
from pathlib import Path
import subprocess
import sys
import time

HELD = "BRUHS_BUILD_SLOT"


def settings(env, cores):
    """Leave a third of the cores for the desktop, unless the caller chose a job count."""
    return {"CARGO_BUILD_JOBS": str(max(1, cores * 2 // 3)), **env, HELD: "1"}


def main(command):
    if not command:
        sys.exit("usage: scripts/build_slot.py COMMAND [ARG ...]")
    if HELD in os.environ:
        return subprocess.call(command)
    shared = subprocess.check_output(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], text=True).strip()
    start = time.monotonic()
    with (Path(shared) / "bruhs-build.lock").open("a") as gate:
        fcntl.flock(gate, fcntl.LOCK_EX)
        print(f"Build slot acquired after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
        # The build inherits the lock, so killing only this wrapper doesn't admit a second build.
        return subprocess.call(command, env=settings(os.environ, os.cpu_count() or 1), pass_fds=(gate.fileno(),))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
