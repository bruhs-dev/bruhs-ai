"""Cross-worktree admission for the build wrapper. No daemon or saved command lines."""

from contextlib import contextmanager
import fcntl
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

from target_budget import GIB

# A focused request can pass ordinary waiters that arrived up to this long before it.
ADVANCE_NS = 15 * 10**9


def focused(command):
    """Only explicitly scoped development commands can share the machine."""
    check = command[:1] in (["scripts/check.sh"], ["./scripts/check.sh"])
    if check:
        args = command[1:]
    elif command[:1] == ["cargo"] and command[1:2] in (["build"], ["check"], ["test"]):
        args = command[2:]
    else:
        return False
    flags = {"--lib", "--no-default-features"}
    values = {"-p", "--package", "--features", "--bin"}
    if check:
        flags.update(("--fast", "--json", "--time-links"))
        values.update(("--integration", "--test"))
    else:
        flags.update(("--offline", "--locked", "--frozen", "--no-run", "--no-fail-fast"))
        values.update(("--test", "--example"))
    seen = []
    it = iter(args)
    for flag in it:
        if flag == "--" and not check and command[1] == "test":
            break
        if flag in values:
            value = next(it, "")
            if not value or value.startswith("-") or any(c in value for c in "*?[]"):
                return False
        elif flag not in flags:
            return False
        seen.append(flag)
    if seen.count("-p") + seen.count("--package") != 1:
        return False
    if check and not ("--fast" in seen and "--test" in seen):
        return False
    targets = {"--lib", "--bin", "--integration"} if check else {"--lib", "--bin", "--test", "--example"}
    return (not check and command[1] == "check") or bool(targets.intersection(seen))


def can_pair(workspace, cores):
    """Fail closed on unknown hosts, unavailable telemetry or Apple memory pressure."""
    if sys.platform != "darwin" or cores < 8:
        return False
    try:
        if shutil.disk_usage(workspace).free < 32 * GIB:
            return False
        output = subprocess.check_output(
            ["/usr/sbin/sysctl", "-n", "hw.memsize", "kern.memorystatus_vm_pressure_level"],
            timeout=2, stderr=subprocess.DEVNULL)
        memory, level = map(int, output.split())
        return memory >= 32 * GIB and level == 1
    except (OSError, ValueError, subprocess.SubprocessError):
        return False


def eligible(workspace, env):
    # Restrict parallelism to private, conventional targets. Explicit settings win.
    if (workspace / "target").is_symlink() or any(k in env for k in (
            "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR", "CARGO_BUILD_JOBS")):
        return False
    # Cargo also looks for path overrides in ancestor and user configuration.
    home = Path(env.get("CARGO_HOME", Path.home() / ".cargo"))
    for folder in [home, *(p / ".cargo" for p in (workspace, *workspace.parents))]:
        for name in ("config.toml", "config"):
            try:
                config = tomllib.loads((folder / name).read_text(encoding="utf-8"))
            except FileNotFoundError:
                continue
            except (OSError, ValueError):
                return False
            build = config.get("build", {})
            if ("include" in config or not isinstance(build, dict)
                    or {"target-dir", "build-dir", "jobs"} & build.keys()):
                return False
    return True


def try_lock(file, mode=fcntl.LOCK_EX):
    try:
        fcntl.flock(file, mode | fcntl.LOCK_NB)
        return True
    except BlockingIOError:
        return False


def live_tickets(directory, own):
    """A crashed wrapper leaves no reservation once its child also exits."""
    for path in directory.glob("*.ticket"):
        if not path.name.startswith(("wait-", "active-")):
            continue
        if path != own:
            with path.open("rb") as other:
                if try_lock(other):
                    path.unlink()
                    continue
        yield path


def order_key(arrival, quick):
    return arrival - (ADVANCE_NS if quick else 0)


@contextmanager
def acquire(common, workspace, quick, parallel, cores):
    """Keep the original lock for compatibility with older worktrees."""
    directory = common / "bruhs-build-queue"
    directory.mkdir(mode=0o700, exist_ok=True)
    if directory.is_symlink():
        raise ValueError("Refusing linked build queue directory")
    stat = workspace.stat()
    identity = f"{stat.st_dev}-{stat.st_ino}"
    active = directory / f"active-{identity}.ticket"
    with (directory / "registry").open("a") as registry, (common / "bruhs-build.lock").open("a") as gate:
        fcntl.flock(registry, fcntl.LOCK_EX)
        order = order_key(time.monotonic_ns(), quick)
        # An exclusive waiter must eventually drain both slots. Only skip
        # parallel requests that cannot start because their checkout is busy.
        owner = identity if parallel else "exclusive"
        with tempfile.NamedTemporaryFile(dir=directory, prefix=f"wait-{order:021d}-",
                                         suffix=f".{owner}.ticket", delete=False) as lease:
            path = Path(lease.name)
            fcntl.flock(lease, fcntl.LOCK_EX)
            try:
                while True:
                    tickets = list(live_tickets(directory, path))
                    running = {p.stem.removeprefix("active-") for p in tickets if p.name.startswith("active-")}
                    ready = (p for p in tickets if p.name.startswith("wait-")
                             and p.stem.split(".")[-1] not in running)
                    delay = 0.1
                    if len(running) < 2 and min(ready, default=None) == path:
                        # Probe the legacy lock before querying macOS. A running gate
                        # can own it for many minutes, even in an older worktree.
                        if parallel and try_lock(gate, fcntl.LOCK_SH):
                            if can_pair(workspace, cores):
                                paired = True
                                break
                            fcntl.flock(gate, fcntl.LOCK_UN)
                            delay = 1
                        if not running and try_lock(gate):
                            paired = False
                            break
                    fcntl.flock(registry, fcntl.LOCK_UN)
                    time.sleep(delay)
                    fcntl.flock(registry, fcntl.LOCK_EX)
                path = path.rename(active)
                fcntl.flock(registry, fcntl.LOCK_UN)
                yield paired, (gate.fileno(), lease.fileno())
            finally:
                fcntl.flock(registry, fcntl.LOCK_EX)
                path.unlink(missing_ok=True)
