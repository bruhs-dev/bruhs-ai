"""Keep Cargo target directories and check scratch runs within disk budgets."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

GIB = 1024 ** 3
LIB_SUFFIXES = (".rlib", ".rmeta", ".so", ".dylib", ".dll", ".a", ".lib")


def _env_gib(name, default):
    raw = os.environ.get(name)
    if raw is None or not raw.strip():
        return default
    value = int(raw)
    if value < 1:
        raise ValueError(f"{name} must be a positive integer")
    return value


def _tree_stats(path):
    """Return (bytes, newest_mtime) without following symlinks."""
    try:
        st = os.lstat(path)
    except OSError:
        return 0, 0.0
    if not os.path.isdir(path) or os.path.islink(path):
        return st.st_size, st.st_mtime
    total = 0
    newest = st.st_mtime
    for base, dirs, files in os.walk(path, followlinks=False):
        try:
            bmt = os.lstat(base).st_mtime
            if bmt > newest:
                newest = bmt
        except OSError:
            pass
        for name in files:
            fp = os.path.join(base, name)
            try:
                fst = os.lstat(fp)
            except OSError:
                continue
            total += fst.st_size
            if fst.st_mtime > newest:
                newest = fst.st_mtime
        for name in dirs:
            dp = os.path.join(base, name)
            try:
                dst = os.lstat(dp)
            except OSError:
                continue
            if os.path.islink(dp):
                total += dst.st_size
            if dst.st_mtime > newest:
                newest = dst.st_mtime
    return total, newest


def _remove_path(path):
    if path.is_symlink() or not path.is_dir():
        path.unlink(missing_ok=True)
    else:
        shutil.rmtree(path, ignore_errors=True)


DEFAULT_EXCLUDED_RUNS = frozenset({"coverage-build"})


def prune_runs(
    target,
    prefixes,
    *,
    keep=8,
    min_age_seconds=3600,
    active=(),
    exclude=DEFAULT_EXCLUDED_RUNS,
    now=None,
    dry_run=False,
):
    """Keep the newest `keep` directories per prefix; delete older inactive runs past `min_age_seconds`."""
    target = Path(target)
    if not target.is_dir() or target.is_symlink():
        return {"removed": 0, "bytes_freed": 0}
    now = time.time() if now is None else now
    protected = set(active) | set(exclude)
    removed = 0
    bytes_freed = 0
    for prefix in prefixes:
        candidates = []
        for entry in target.iterdir():
            if (
                not entry.name.startswith(prefix)
                or entry.name in protected
                or entry.is_symlink()
                or not entry.is_dir()
            ):
                continue
            size, newest = _tree_stats(entry)
            candidates.append((newest, size, entry))
        candidates.sort(key=lambda item: item[0], reverse=True)
        for index, (newest, size, entry) in enumerate(candidates):
            if index < keep:
                continue
            if now - newest < min_age_seconds:
                continue
            if not dry_run:
                _remove_path(entry)
            removed += 1
            bytes_freed += size
    return {"removed": removed, "bytes_freed": bytes_freed}


def _profile_dirs(target):
    """Find Cargo profile directories (e.g. target/debug, target/<triple>/debug)."""
    target = Path(target)
    if not target.is_dir() or target.is_symlink():
        return []
    found = []
    for entry in target.iterdir():
        if entry.is_symlink() or not entry.is_dir():
            continue
        if (entry / "deps").is_dir() or (entry / "incremental").is_dir():
            found.append(entry)
        else:
            for sub in entry.iterdir():
                if not sub.is_symlink() and sub.is_dir() and (
                    (sub / "deps").is_dir() or (sub / "incremental").is_dir()
                ):
                    found.append(sub)
    return found


def prune_incremental(
    target, *, max_bytes=8 * GIB, max_age_seconds=6 * 3600, min_age_seconds=1800, now=None, dry_run=False
):
    """Delete incremental sessions older than `max_age_seconds`, then oldest-first above `max_bytes`."""
    now = time.time() if now is None else now
    sessions = []
    for profile in _profile_dirs(target):
        inc = profile / "incremental"
        if not inc.is_dir() or inc.is_symlink():
            continue
        for entry in inc.iterdir():
            if entry.is_symlink():
                continue
            size, newest = _tree_stats(entry)
            sessions.append((newest, size, entry))
    removed = 0
    bytes_freed = 0
    survivors = []
    for newest, size, entry in sessions:
        if now - newest >= max_age_seconds:
            if not dry_run:
                _remove_path(entry)
            removed += 1
            bytes_freed += size
        else:
            survivors.append((newest, size, entry))
    total = sum(size for _, size, _ in survivors)
    if total > max_bytes:
        survivors.sort(key=lambda item: item[0])
        for newest, size, entry in survivors:
            if total <= max_bytes:
                break
            if now - newest < min_age_seconds:
                continue
            if not dry_run:
                _remove_path(entry)
            total -= size
            removed += 1
            bytes_freed += size
    return {"removed": removed, "bytes_freed": bytes_freed}


def _is_library_artifact(name):
    return name.endswith(LIB_SUFFIXES)


def prune_deps(
    target, *, max_bytes=25 * GIB, min_age_seconds=3600, lib_min_age_seconds=48 * 3600, now=None, dry_run=False
):
    """Trim stale test binaries and debug artifacts first, then old library hashes if still over `max_bytes`."""
    now = time.time() if now is None else now
    non_libs = []
    libs = []
    total = 0
    for profile in _profile_dirs(target):
        deps = profile / "deps"
        if not deps.is_dir() or deps.is_symlink():
            continue
        for entry in deps.iterdir():
            if entry.is_symlink():
                continue
            size, newest = _tree_stats(entry)
            total += size
            bucket = libs if (not entry.is_dir() and _is_library_artifact(entry.name)) else non_libs
            bucket.append((newest, size, entry))
    if total <= max_bytes:
        return {"removed": 0, "bytes_freed": 0}
    removed = 0
    bytes_freed = 0
    for bucket, age_floor in ((non_libs, min_age_seconds), (libs, lib_min_age_seconds)):
        if total <= max_bytes:
            break
        bucket.sort(key=lambda item: item[0])
        for newest, size, entry in bucket:
            if total <= max_bytes:
                break
            if now - newest < age_floor:
                continue
            if not dry_run:
                _remove_path(entry)
            total -= size
            removed += 1
            bytes_freed += size
    return {"removed": removed, "bytes_freed": bytes_freed}


def _cargo_busy_for(target):
    """Best-effort check whether cargo or rustc is actively referencing `target` on Unix."""
    if os.name == "nt":
        return False
    marker = str(Path(target).resolve())
    try:
        output = subprocess.check_output(["ps", "-ax", "-o", "command="], text=True, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.SubprocessError):
        return False
    for line in output.splitlines():
        if marker in line and any(tok in line for tok in ("cargo", "rustc", "/ld ")):
            return True
    return False


def _coordinator_active_runs(target):
    coord = Path(target) / "check-coordinator"
    if not coord.is_dir() or coord.is_symlink():
        return set()
    return {entry.stem for entry in coord.glob("checks-*.json")}


def prune_spare(target, *, max_bytes, dry_run=False):
    """Remove the check coordinator's spare build cache when it is idle and over `max_bytes`.

    The coordinator applies this cap when an isolated run ends, so a run that is
    killed first leaves the cache unbounded until the next isolated run.
    """
    coord = Path(target) / "check-coordinator"
    spare = coord / "build"
    if not spare.is_dir() or spare.is_symlink() or not (coord / "isolated").is_file():
        return {"removed": 0, "bytes_freed": 0}
    size, _ = _tree_stats(spare)
    if size <= max_bytes:
        return {"removed": 0, "bytes_freed": 0}
    if os.name == "nt":
        return {"removed": 0, "bytes_freed": 0, "skipped": "unsupported"}
    import fcntl
    with (coord / "isolated").open("a+b") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except (BlockingIOError, PermissionError):
            return {"removed": 0, "bytes_freed": 0, "skipped": "in_use"}
        if not dry_run:
            _remove_path(spare)
    return {"removed": 1, "bytes_freed": size}


def sweep_target(
    target,
    *,
    max_incremental_gib=None,
    max_deps_gib=None,
    keep_runs=8,
    active_runs=(),
    check_processes=False,
    now=None,
    dry_run=False,
):
    """Enforce disk budgets on one Cargo `target/` directory."""
    target = Path(target)
    if not target.is_dir() or target.is_symlink():
        return {"skipped": "missing", "bytes_freed": 0, "removed": 0}
    if os.environ.get("BRUHS_TARGET_SWEEP", "1") == "0":
        return {"skipped": "disabled", "bytes_freed": 0, "removed": 0}
    inc_gib = _env_gib("BRUHS_TARGET_INCREMENTAL_GIB", 8) if max_incremental_gib is None else max_incremental_gib
    deps_gib = _env_gib("BRUHS_TARGET_DEPS_GIB", 25) if max_deps_gib is None else max_deps_gib
    protected = set(active_runs) | _coordinator_active_runs(target)
    runs = prune_runs(target, ("checks-", "coverage-"), keep=keep_runs, active=protected, now=now, dry_run=dry_run)
    if check_processes and _cargo_busy_for(target):
        return {"skipped": "cargo_busy", "runs": runs, "bytes_freed": runs["bytes_freed"], "removed": runs["removed"]}
    inc = prune_incremental(target, max_bytes=inc_gib * GIB, now=now, dry_run=dry_run)
    deps = prune_deps(target, max_bytes=deps_gib * GIB, now=now, dry_run=dry_run)
    spare = prune_spare(target, max_bytes=_env_gib("BRUHS_CHECK_CACHE_GIB", 16) * GIB, dry_run=dry_run)
    total_freed = runs["bytes_freed"] + inc["bytes_freed"] + deps["bytes_freed"] + spare["bytes_freed"]
    total_removed = runs["removed"] + inc["removed"] + deps["removed"] + spare["removed"]
    return {
        "target": str(target),
        "runs": runs,
        "incremental": inc,
        "deps": deps,
        "spare": spare,
        "removed": total_removed,
        "bytes_freed": total_freed,
    }


def sweep_parent(parent, *, dry_run=False, simctl=False):
    """Sweep every immediate child repo with a Cargo `target/` directory under `parent`."""
    results = []
    parent = Path(parent)
    if parent.is_dir():
        for repo in sorted(parent.iterdir()):
            target = repo / "target"
            if repo.is_symlink() or not (repo / "Cargo.toml").is_file() or not target.is_dir():
                continue
            results.append(sweep_target(target, check_processes=True, dry_run=dry_run))
    simctl_ran = False
    if simctl and not dry_run and sys.platform == "darwin" and shutil.which("xcrun"):
        subprocess.run(["xcrun", "simctl", "delete", "unavailable"], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, check=False)
        simctl_ran = True
    return {"repos": results, "simctl_pruned": simctl_ran,
            "bytes_freed": sum(r.get("bytes_freed", 0) for r in results)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, help="single Cargo target directory to sweep")
    parser.add_argument("--scan-parent", type=Path, help="parent directory containing Cargo repositories")
    parser.add_argument("--simctl", action="store_true", help="also prune unavailable iOS simulators on macOS")
    parser.add_argument("--dry-run", action="store_true", help="report reclaimable space without deleting")
    args = parser.parse_args()
    if args.scan_parent:
        report = sweep_parent(args.scan_parent, dry_run=args.dry_run, simctl=args.simctl)
    else:
        report = sweep_target(args.target or Path("target"), check_processes=True, dry_run=args.dry_run)
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
