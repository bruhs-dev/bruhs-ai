"""A disposable development cache used only under the repository's build lock."""
import shutil
import time

from build_queue import focused
from check_coordinator import enforce_budget
from target_budget import GIB, _env_gib

CACHE_NAME = "bruhs-cargo-cache-v1"
STAMP = "last-used"
MAX_IDLE = 7 * 86400


def expire(common, now=None):
    """Only retire caches created by this wrapper. Never sweep user targets."""
    cache = common / CACHE_NAME
    stamp = cache / STAMP
    if cache.is_symlink() or stamp.is_symlink() or not stamp.is_file():
        return False
    if (time.time() if now is None else now) - stamp.stat().st_mtime < MAX_IDLE:
        return False
    target = cache / "target"
    if target.is_symlink() or any(child not in (stamp, target) for child in cache.iterdir()):
        return False
    if target.is_dir():
        shutil.rmtree(target)
    stamp.unlink()
    cache.rmdir()
    return True


def prepare(common, workspace, command, env):
    fast = command[:1] in (["scripts/check.sh"], ["./scripts/check.sh"]) and focused(command)
    if not fast and command[:2] not in (["cargo", "check"], ["cargo", "test"]):
        raise ValueError("--shared requires cargo check, cargo test or a targeted scripts/check.sh --fast")
    if any(key in env for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_BUILD_DIR",
                                  "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER")):
        raise ValueError("Shared cache conflicts with existing target or workspace wrapper settings")
    if any(arg.split("=", 1)[0] in ("--target-dir", "--config", "--manifest-path", "--build-dir")
           for arg in command):
        raise ValueError("Do not override Cargo paths with --shared")
    wrapper = workspace / "scripts/workspace-rustc"
    if not wrapper.is_file() or wrapper.is_symlink():
        raise ValueError(f"Missing workspace wrapper: {wrapper}")
    cache = common / CACHE_NAME
    stamp = cache / STAMP
    target = cache / "target"
    if cache.is_symlink() or stamp.is_symlink() or target.is_symlink() or (cache.exists() and not stamp.is_file()):
        raise ValueError(f"Refusing unmanaged or linked shared cache: {cache}")
    limit = _env_gib("BRUHS_SHARED_CACHE_GIB", 32) * GIB
    cache.mkdir(mode=0o700, exist_ok=True)
    stamp.touch()
    enforce_budget(target, limit)
    env.update(CARGO_TARGET_DIR=str(target), RUSTC_WORKSPACE_WRAPPER=str(wrapper))
    return target, limit
