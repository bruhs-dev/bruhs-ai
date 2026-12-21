"""Coordinate overlapping local checks within one checkout. No result cache or daemon."""

from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path("target/check-coordinator")
SPARE = ROOT / "build"
GIB = 1024 ** 3


@contextmanager
def lock(path, *, wait=True):
    # OS locks are released on exit, including when an agent is killed.
    with path.open("a+b") as handle:
        while True:
            try:
                if os.name == "nt":
                    import msvcrt
                    handle.seek(0)
                    msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except (BlockingIOError, PermissionError):
                if not wait:
                    yield False
                    return
                time.sleep(0.1)
        yield True


class SourceChanged(ValueError):
    """The source changed before any check could run."""


def active_runs():
    for entry in ROOT.glob("checks-*.json"):
        directory = ROOT.parent / entry.stem
        if directory.is_dir():
            with lock(directory / "lease", wait=False) as abandoned:
                if not abandoned:
                    yield directory, json.loads(entry.read_text())
                    continue
        entry.unlink(missing_ok=True)


@contextmanager
def coordinate(report, env, paths):
    ROOT.mkdir(parents=True, mode=0o700, exist_ok=True)
    if ROOT.resolve() != ROOT.absolute():
        raise ValueError(f"Refusing linked coordinator directory {ROOT}")
    # Environment values affect test behavior. Never write them to disk.
    digest = hashlib.sha256(json.dumps([report, env], sort_keys=True).encode()).hexdigest()
    with ExitStack() as leases:
        with lock(ROOT / "registry"):
            active = list(active_runs())
            owner = next((d for d, run in active if run["key"] == digest), None)
            if owner is None:
                directory = Path(tempfile.mkdtemp(prefix="checks-", dir=ROOT.parent))
                overlaps = set()
                for _, run in active:
                    overlaps.update(paths.intersection(run["paths"]))
                if overlaps:
                    print("Also being checked: " + ", ".join(sorted(overlaps)[:6]), file=sys.stderr)
                entry = ROOT / (directory.name + ".json")
                busy = any(not run["isolated"] for _, run in active)
                spare_free = not any(run["isolated"] for _, run in active)
                focused = report["mode"] == "fast" or len(report.get("packages", [])) == 1
                isolated = report["isolated"] or (
                    busy and spare_free and focused and "CARGO_TARGET_DIR" not in env
                    and shutil.disk_usage(ROOT).free >= 32 * GIB)
                leases.enter_context(lock(directory / "lease"))
                entry.write_text(json.dumps(dict(key=digest, paths=sorted(paths), isolated=isolated)))
            else:
                (owner / f"joined-{os.getpid()}").touch()
        if owner is not None:
            print(f"Joining {owner}/report.json", file=sys.stderr, flush=True)
            start = time.monotonic()
            with lock(owner / "lease"):
                path = owner / "report.json"
                if not path.is_file():
                    raise ValueError(f"Check interrupted before publishing {path}. Run again.")
                result = json.loads(path.read_text())
            result["coordination"].update(joined=True, wait_seconds=round(time.monotonic() - start, 3))
            yield None, result
            return
        try:
            report["report"] = str(directory / "report.json")
            report["isolated"] = isolated
            report["coordination"] = dict(joined=False, overlapping_paths=sorted(overlaps), wait_seconds=0)
            yield directory, report
        finally:
            with lock(ROOT / "registry"):
                entry.unlink(missing_ok=True)
                still_active = {d.name for d, _ in active_runs()} | {directory.name}
                from target_budget import prune_runs
                prune_runs(ROOT.parent, ("checks-",), keep=10, active=still_active)


def enforce_budget(folder, limit):
    size = 0
    for base, _, files in os.walk(folder):
        for name in files:
            size += (Path(base) / name).lstat().st_size
            if size > limit:
                shutil.rmtree(folder)
                return True
    return False


@contextmanager
def build_slot(report, env):
    isolated = report["isolated"]
    slot = "isolated" if isolated else "default"
    start = time.monotonic()
    with lock(ROOT / slot):
        report["coordination"]["wait_seconds"] = round(time.monotonic() - start, 3)
        if isolated:
            if SPARE.is_symlink():
                raise ValueError(f"Refusing linked build directory {SPARE}")
            # A run killed before its cleanup leaves the cache over budget, so check on entry too.
            report["coordination"]["cache_evicted_before"] = enforce_budget(SPARE, report["cache_gib"] * GIB)
            env["CARGO_TARGET_DIR"] = str(SPARE.absolute())
        env.setdefault("CARGO_INCREMENTAL", "0")
        try:
            yield
        finally:
            if isolated:
                report["coordination"]["cache_evicted"] = enforce_budget(SPARE, report["cache_gib"] * GIB)
            else:
                from target_budget import sweep_target
                sweep = sweep_target(
                    Path(env.get("CARGO_TARGET_DIR", ROOT.parent)),
                    keep_runs=10,
                    check_processes=True,
                )
                if sweep.get("bytes_freed"):
                    report["coordination"]["target_bytes_freed"] = sweep["bytes_freed"]


@contextmanager
def snapshot(enabled, source, workspace):
    if not enabled:
        yield Path.cwd()
        return
    with tempfile.TemporaryDirectory(prefix="snapshot-", dir=ROOT.absolute()) as tmp:
        root = Path(tmp)
        subprocess.run(["git", "clone", "--quiet", "--shared", "--no-checkout", ".", str(root)], check=True)
        index = subprocess.check_output(["git", "ls-files", "--stage", "-z"])
        subprocess.run(["git", "update-index", "-z", "--index-info"], cwd=root, input=index, check=True)
        files = subprocess.check_output(["git", "ls-files", "-co", "--exclude-standard", "-z"])
        for name in files.split(b"\0"):
            if not name:
                continue
            path = Path(os.fsdecode(name))
            if path.is_symlink() or path.resolve() != path.absolute():
                raise ValueError(f"Unsupported snapshot path {path}")
            if path.is_file():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                try:
                    shutil.copy2(path, root / path)
                except FileNotFoundError as error:
                    raise SourceChanged(f"{path} moved during snapshot") from error
        if workspace(root) != source or workspace() != source:
            raise SourceChanged("Checkout changed while copying the snapshot. Run again.")
        yield root


def run_step(command, env, cwd, log, time_links):
    timings = log.with_suffix(".links")
    if time_links:
        driver = shutil.which("cc")
        if not driver or os.name == "nt":
            raise ValueError("--time-links needs a Unix cc linker driver on PATH")
        wrapper = Path(__file__).resolve().with_name("check_linker")
        env = dict(env, PATH=str(wrapper) + os.pathsep + env["PATH"], BRUHS_REAL_CC=driver,
                   BRUHS_LINK_TIMES=str(timings.absolute()))
    start = time.monotonic()
    built = None
    blocked = False
    with log.open("wb", buffering=0) as output, subprocess.Popen(
            command, env=env, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as proc:
        for line in proc.stdout:
            output.write(line)
            if line.lstrip().startswith(b"Blocking waiting for file lock"):
                blocked = True
            if line.lstrip().startswith(b"Finished `test` profile"):
                built = time.monotonic()
    end = time.monotonic()
    step = {"seconds": round(end - start, 3), "exit": proc.returncode, "log": str(log),
            "cargo_lock_observed": blocked}
    if built is not None:
        step.update(build_seconds=round(built - start, 3), test_seconds=round(end - built, 3))
    if time_links:
        lines = timings.read_text().splitlines() if timings.exists() else []
        spans = sorted(tuple(map(float, line.split())) for line in lines)
        elapsed = 0
        previous = start
        for left, right in spans:
            elapsed += max(0, min(right, built or end) - max(left, previous))
            previous = max(previous, right)
        step.update(cc_links=len(spans), cc_link_seconds=round(elapsed, 3))
    return step
