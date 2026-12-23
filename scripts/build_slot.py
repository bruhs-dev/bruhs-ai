"""Queue heavy builds across worktrees. Opt into bounded overlap with --adaptive.

    python3 scripts/build_slot.py --adaptive cargo test -p bruhs-peel --lib --test dock -- dock::

Only focused development commands with private targets may overlap. Other builds
keep the original exclusive lock. Wrap only the build, not subsequent app runs.
"""

import os
from pathlib import Path
import subprocess
import sys
import time

import build_cache
import build_queue
from check_coordinator import enforce_budget
from target_budget import GIB, _env_gib, prune_incremental

HELD = "BRUHS_BUILD_SLOT"


def settings(env, cores):
    """Leave a third of the cores for the desktop, unless the caller chose a job count."""
    return {"CARGO_BUILD_JOBS": str(max(1, cores * 2 // 3)), "CARGO_INCREMENTAL": "1", **env, HELD: "1"}


def git_path(option):
    return Path(subprocess.check_output(["git", "rev-parse", "--path-format=absolute", option], text=True).strip())


def main(command):
    options = set()
    while command and command[0] in ("--shared", "--adaptive"):
        options.add(command[0])
        command = command[1:]
    use_cache = "--shared" in options
    if not command:
        sys.exit("usage: scripts/build_slot.py [--adaptive] [--shared] COMMAND [ARG ...]")
    if HELD in os.environ:
        if use_cache:
            sys.exit("Choose --shared on the outer build slot only.")
        return subprocess.call(command)
    common, workspace = git_path("--git-common-dir"), git_path("--show-toplevel")
    start = time.monotonic()
    cores = os.cpu_count() or 1
    quick = "--adaptive" in options and build_queue.focused(command)
    parallel = (quick and not use_cache and Path.cwd() == workspace
                and build_queue.eligible(workspace, os.environ))
    with build_queue.acquire(common, workspace, quick, parallel, cores) as (paired, locks):
        env = settings(os.environ, cores // 2 if paired else cores)
        mode = "adaptive" if paired else "exclusive"
        print(f"Build slot acquired after {time.monotonic() - start:.1f}s "
              f"({mode}, jobs={env['CARGO_BUILD_JOBS']})", file=sys.stderr, flush=True)
        target = Path(env.get("CARGO_TARGET_DIR", workspace / "target"))
        if not paired and build_cache.expire(common):
            print("Removed idle shared build cache.", file=sys.stderr)
        if use_cache:
            try:
                target, budget = build_cache.prepare(common, workspace, command, env)
            except ValueError as error:
                sys.exit(str(error))
        # The command keeps both reservations if the wrapper is killed.
        code = subprocess.call(command, env=env, pass_fds=locks)
        limit = int(_env_gib("BRUHS_TARGET_INCREMENTAL_GIB", 8) * GIB)
        prune_incremental(target, max_bytes=limit)
        if use_cache and enforce_budget(target, budget):
            print("Removed oversized shared build cache.", file=sys.stderr)
        return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
