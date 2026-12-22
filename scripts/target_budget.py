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
DEFAULT_EXCLUDED_RUNS = frozenset({"coverage-build"})
RUN_PREFIXES = ("checks-", "coverage-", "regressions-")
SCRATCH_PREFIXES = ("verify-", "stage-")
SCRATCH_SUFFIXES = ("-stage", "-isolated", "-verify", "-reference", "-copy")
PROTECTED_TARGET_DIRS = frozenset({
    "THIRD_PARTY_LICENSES",
    "bench",
    "check-coordinator",
    "coverage-build",
    "cranelift",
    "debug",
    "debugger",
    "doc",
    "earlier-theme-loader",
    "engineering",
    "gate",
    "llvm-cov-target",
    "mobile-device",
    "mobile-ios",
    "package",
    "peel-dev",
    "peel-visual",
    "regression-build",
    "release",
    "rls",
    "rust-analyzer",
    "rust-comments",
    "speaker-parity",
    "tmp",
})
_SKIP_WALK_DIRS = frozenset({
    ".fingerprint",
    ".git",
    "bench",
    "check-coordinator",
    "crates",
    "deploy",
    "deps",
    "docs",
    "engineering",
    "examples",
    "gate",
    "incremental",
    "mobile-expo",
    "node_modules",
    "packaging",
    "scripts",
    "site",
    "third_party",
    "tmp",
    "tools",
})
_SUBTARGET_ROOT_NAMES = frozenset({
    "check-coordinator",
    "coverage-build",
    "cranelift",
    "peel-dev",
    "regression-build",
    "rust-comments",
})
_LEFT_BOUNDARY = frozenset(" \t\"'=:;,(")
_RIGHT_BOUNDARY = frozenset(" \t\"',;:)")


def _env_positive_int(name, default):
    raw = os.environ.get(name)
    if raw is None or not raw.strip():
        return default
    value = int(raw)
    if value < 1:
        raise ValueError(f"{name} must be a positive integer")
    return value


def _env_gib(name, default):
    return _env_positive_int(name, default)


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


def _safe_iterdir(path):
    try:
        return sorted(path.iterdir())
    except OSError:
        return []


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
        for entry in _safe_iterdir(target):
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


def _is_scratch_dir(entry):
    """Return True if `entry` looks like an ad-hoc scratch/stage/sub-target directory inside `target/`."""
    name = entry.name
    if name in PROTECTED_TARGET_DIRS or name.startswith((*RUN_PREFIXES, "flycheck")):
        return False
    if name.startswith(SCRATCH_PREFIXES) or name.endswith(SCRATCH_SUFFIXES):
        return True
    try:
        if (entry / "Cargo.toml").is_file():
            return True
        if (entry / "CACHEDIR.TAG").is_file() or (entry / ".rustc_info.json").is_file():
            return True
    except OSError:
        return False
    return False


def _running_commands():
    """Return active Unix process command lines, excluding the current process."""
    if os.name == "nt":
        return []
    try:
        output = subprocess.check_output(
            ["ps", "-ax", "-o", "pid=,command="], text=True, stderr=subprocess.DEVNULL
        )
    except (OSError, subprocess.SubprocessError):
        return []
    self_pid = os.getpid()
    commands = []
    for line in output.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        parts = stripped.split(None, 1)
        if len(parts) != 2:
            continue
        try:
            pid = int(parts[0])
        except ValueError:
            continue
        if pid == self_pid:
            continue
        commands.append(parts[1])
    return commands


def _path_in_command(path, line, *, exact=False):
    """Check whether `path` appears in `line` on clean path boundaries."""
    p = Path(path)
    markers = {str(p)}
    try:
        markers.add(str(p.resolve()))
    except OSError:
        pass
    right_chars = _RIGHT_BOUNDARY if exact else (_RIGHT_BOUNDARY | {"/"})
    for marker in markers:
        if not marker:
            continue
        start = 0
        while True:
            idx = line.find(marker, start)
            if idx == -1:
                break
            end = idx + len(marker)
            left_ok = idx == 0 or line[idx - 1] in _LEFT_BOUNDARY
            right_ok = end == len(line) or line[end] in right_chars
            if left_ok and right_ok:
                return True
            start = idx + 1
    return False


def _is_cargo_command(line):
    return any(tok in line for tok in ("cargo", "rustc", "/ld "))


def _cargo_busy_for(target, *, commands=None, exact=False):
    """Best-effort check whether cargo or rustc is actively referencing `target` on Unix."""
    if commands is None:
        if os.name == "nt":
            return False
        commands = _running_commands()
    return any(_is_cargo_command(line) and _path_in_command(target, line, exact=exact) for line in commands)


def _any_process_busy_for(path, *, commands=None):
    """Best-effort check whether any active process references `path` on Unix."""
    if commands is None:
        if os.name == "nt":
            return False
        commands = _running_commands()
    return any(_path_in_command(path, line, exact=False) for line in commands)


def _is_root_owned_profile(target, profile):
    """Return True if `profile` belongs to `target` directly rather than a nested sub-target."""
    try:
        rel = profile.resolve().relative_to(Path(target).resolve())
    except ValueError:
        return False
    cur = Path(target).resolve()
    for part in rel.parts[:-1]:
        cur = cur / part
        if part in _SUBTARGET_ROOT_NAMES or _is_scratch_dir(cur):
            return False
    return True


def _busy_profiles(target, profiles, *, commands=None):
    """Return the set of resolved profile dirs currently referenced by active cargo/rustc processes."""
    if commands is None:
        if os.name == "nt":
            return set()
        commands = _running_commands()
    root_exact_busy = _cargo_busy_for(target, commands=commands, exact=True)
    busy = set()
    for profile in profiles:
        resolved = profile.resolve()
        if _cargo_busy_for(profile, commands=commands, exact=False):
            busy.add(resolved)
        elif root_exact_busy and _is_root_owned_profile(target, profile):
            busy.add(resolved)
    return busy


def prune_scratch(
    target,
    *,
    min_age_seconds=6 * 3600,
    active=(),
    check_processes=False,
    commands=None,
    now=None,
    dry_run=False,
):
    """Remove stale, inactive ad-hoc scratch/stage/sub-target directories past `min_age_seconds`."""
    target = Path(target)
    if not target.is_dir() or target.is_symlink():
        return {"removed": 0, "bytes_freed": 0, "removed_paths": []}
    now = time.time() if now is None else now
    protected = set(active)
    if check_processes and commands is None:
        commands = _running_commands()
    removed = 0
    bytes_freed = 0
    removed_paths = []
    for entry in _safe_iterdir(target):
        if entry.is_symlink() or not entry.is_dir() or entry.name in protected:
            continue
        if not _is_scratch_dir(entry):
            continue
        if check_processes and _any_process_busy_for(entry, commands=commands):
            continue
        size, newest = _tree_stats(entry)
        if now - newest < min_age_seconds:
            continue
        if not dry_run:
            _remove_path(entry)
        removed += 1
        bytes_freed += size
        removed_paths.append(entry)
    return {"removed": removed, "bytes_freed": bytes_freed, "removed_paths": removed_paths}


def _profile_dirs(target, *, max_depth=4, skip_dirs=()):
    """Find Cargo profile directories (including nested sub-targets up to `max_depth`)."""
    target = Path(target)
    if not target.is_dir() or target.is_symlink():
        return []
    skip_resolved = {Path(p).resolve() for p in skip_dirs}
    found = []

    def walk(directory, depth):
        for entry in _safe_iterdir(directory):
            if entry.is_symlink() or not entry.is_dir():
                continue
            try:
                if entry.resolve() in skip_resolved:
                    continue
                deps = entry / "deps"
                inc = entry / "incremental"
                is_profile = (
                    (deps.is_dir() and not deps.is_symlink())
                    or (inc.is_dir() and not inc.is_symlink())
                )
            except OSError:
                continue
            if is_profile:
                found.append(entry)
            elif depth < max_depth and entry.name not in _SKIP_WALK_DIRS:
                walk(entry, depth + 1)

    walk(target, 1)
    return found


def prune_incremental(
    target,
    *,
    max_bytes=8 * GIB,
    max_age_seconds=6 * 3600,
    min_age_seconds=1800,
    busy_profiles=(),
    skip_dirs=(),
    now=None,
    dry_run=False,
):
    """Delete incremental sessions older than `max_age_seconds`, then oldest-first above `max_bytes`."""
    now = time.time() if now is None else now
    busy = {Path(p).resolve() for p in busy_profiles}
    sessions = []
    for profile in _profile_dirs(target, skip_dirs=skip_dirs):
        if profile.resolve() in busy:
            continue
        inc = profile / "incremental"
        if not inc.is_dir() or inc.is_symlink():
            continue
        for entry in _safe_iterdir(inc):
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
    target,
    *,
    max_bytes=25 * GIB,
    min_age_seconds=3600,
    lib_min_age_seconds=48 * 3600,
    busy_profiles=(),
    skip_dirs=(),
    now=None,
    dry_run=False,
):
    """Trim stale test binaries and debug artifacts first, then old library hashes if still over `max_bytes`."""
    now = time.time() if now is None else now
    busy = {Path(p).resolve() for p in busy_profiles}
    non_libs = []
    libs = []
    total = 0
    for profile in _profile_dirs(target, skip_dirs=skip_dirs):
        if profile.resolve() in busy:
            continue
        deps = profile / "deps"
        if not deps.is_dir() or deps.is_symlink():
            continue
        for entry in _safe_iterdir(deps):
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
    scratch_min_age_seconds=None,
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
    scratch_age = (
        _env_positive_int("BRUHS_TARGET_SCRATCH_HOURS", 6) * 3600
        if scratch_min_age_seconds is None
        else scratch_min_age_seconds
    )
    protected = set(active_runs) | _coordinator_active_runs(target)
    commands = _running_commands() if check_processes else None
    runs = prune_runs(target, RUN_PREFIXES, keep=keep_runs, active=protected, now=now, dry_run=dry_run)
    scratch_raw = prune_scratch(
        target,
        min_age_seconds=scratch_age,
        active=protected,
        check_processes=check_processes,
        commands=commands,
        now=now,
        dry_run=dry_run,
    )
    skip_dirs = scratch_raw["removed_paths"]
    scratch = {"removed": scratch_raw["removed"], "bytes_freed": scratch_raw["bytes_freed"]}
    profiles = _profile_dirs(target, skip_dirs=skip_dirs)
    busy = _busy_profiles(target, profiles, commands=commands) if check_processes else set()
    inc = prune_incremental(
        target,
        max_bytes=inc_gib * GIB,
        busy_profiles=busy,
        skip_dirs=skip_dirs,
        now=now,
        dry_run=dry_run,
    )
    deps = prune_deps(
        target,
        max_bytes=deps_gib * GIB,
        busy_profiles=busy,
        skip_dirs=skip_dirs,
        now=now,
        dry_run=dry_run,
    )
    spare = prune_spare(target, max_bytes=_env_gib("BRUHS_CHECK_CACHE_GIB", 16) * GIB, dry_run=dry_run)
    total_freed = (
        runs["bytes_freed"]
        + scratch["bytes_freed"]
        + inc["bytes_freed"]
        + deps["bytes_freed"]
        + spare["bytes_freed"]
    )
    total_removed = (
        runs["removed"]
        + scratch["removed"]
        + inc["removed"]
        + deps["removed"]
        + spare["removed"]
    )
    result = {
        "target": str(target),
        "runs": runs,
        "scratch": scratch,
        "incremental": inc,
        "deps": deps,
        "spare": spare,
        "removed": total_removed,
        "bytes_freed": total_freed,
    }
    if busy:
        result["busy_profiles"] = [str(p) for p in sorted(busy)]
    return result


def git_worktree_targets(repo_dir):
    """Discover Cargo `target/` directories across all checkouts in `git worktree list`."""
    repo_dir = Path(repo_dir)
    try:
        output = subprocess.check_output(
            ["git", "-C", str(repo_dir), "worktree", "list", "--porcelain"],
            text=True,
            stderr=subprocess.DEVNULL,
        )
    except (OSError, subprocess.SubprocessError):
        return []
    targets = []
    for line in output.splitlines():
        if not line.startswith("worktree "):
            continue
        checkout = Path(line[len("worktree "):].strip())
        try:
            target = checkout / "target"
            if (
                not checkout.is_symlink()
                and (checkout / "Cargo.toml").is_file()
                and target.is_dir()
                and not target.is_symlink()
            ):
                targets.append(target)
        except OSError:
            continue
    return targets


def _discover_parent_targets(parent):
    """Return (targets, errors) for immediate child Cargo repos under `parent`."""
    parent = Path(parent)
    targets = []
    errors = []
    try:
        if not parent.is_dir():
            return targets, errors
        entries = sorted(parent.iterdir())
    except OSError as exc:
        return [], [{"parent": str(parent), "error": str(exc)}]
    for repo in entries:
        try:
            target = repo / "target"
            if repo.is_symlink() or not (repo / "Cargo.toml").is_file() or not target.is_dir() or target.is_symlink():
                continue
            targets.append(target)
        except OSError as exc:
            errors.append({"repo": str(repo), "error": str(exc)})
    return targets, errors


def _dedupe_targets(targets):
    seen = set()
    unique = []
    for target in targets:
        path = Path(target)
        try:
            key = path.resolve()
        except OSError:
            key = path
        if key in seen:
            continue
        seen.add(key)
        unique.append(path)
    return unique


def sweep_targets(targets, *, dry_run=False, simctl=False, errors=(), now=None):
    """Sweep a deduplicated collection of Cargo `target/` directories."""
    results = []
    for target in _dedupe_targets(targets):
        results.append(sweep_target(target, check_processes=True, now=now, dry_run=dry_run))
    simctl_ran = False
    if simctl and not dry_run and sys.platform == "darwin" and shutil.which("xcrun"):
        subprocess.run(
            ["xcrun", "simctl", "delete", "unavailable"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        simctl_ran = True
    report = {
        "repos": results,
        "simctl_pruned": simctl_ran,
        "bytes_freed": sum(r.get("bytes_freed", 0) for r in results),
    }
    if errors:
        report["errors"] = list(errors)
    return report


def sweep_parent(parent, *, worktrees=False, dry_run=False, simctl=False, now=None):
    """Sweep every immediate child repo with a Cargo `target/` directory under one or more parents."""
    parents = [parent] if isinstance(parent, (str, os.PathLike)) else list(parent)
    targets = []
    errors = []
    for root in parents:
        found, parent_errors = _discover_parent_targets(root)
        targets.extend(found)
        errors.extend(parent_errors)
    if worktrees:
        for target in list(targets):
            targets.extend(git_worktree_targets(target.parent))
    return sweep_targets(targets, dry_run=dry_run, simctl=simctl, errors=errors, now=now)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, help="single Cargo target directory to sweep")
    parser.add_argument(
        "--scan-parent",
        action="append",
        type=Path,
        default=[],
        help="parent directory containing Cargo repositories (repeatable)",
    )
    parser.add_argument(
        "--worktrees",
        action="store_true",
        help="also discover and sweep git worktree checkouts",
    )
    parser.add_argument("--simctl", action="store_true", help="also prune unavailable iOS simulators on macOS")
    parser.add_argument("--dry-run", action="store_true", help="report reclaimable space without deleting")
    args = parser.parse_args()
    if args.scan_parent or args.worktrees:
        targets = []
        errors = []
        for parent in args.scan_parent:
            found, parent_errors = _discover_parent_targets(parent)
            targets.extend(found)
            errors.extend(parent_errors)
        if args.target:
            targets.append(args.target)
        if args.worktrees:
            seeds = [t.parent for t in targets]
            if not seeds:
                seeds = [Path.cwd(), Path(__file__).resolve().parents[1]]
            for seed in seeds:
                wt_targets = git_worktree_targets(seed)
                if wt_targets:
                    targets.extend(wt_targets)
                    if not args.scan_parent and not args.target:
                        break
        report = sweep_targets(targets, dry_run=args.dry_run, simctl=args.simctl, errors=errors)
    else:
        report = sweep_target(args.target or Path("target"), check_processes=True, dry_run=args.dry_run)
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
