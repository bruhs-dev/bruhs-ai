#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = ["watchfiles==1.1.1"]
# ///
"""Check one Peel library, run filtered tests or replay a synthetic Mac scene on save."""

import argparse
from contextlib import contextmanager
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from check_coordinator import GIB, lock
from local_checks import passed_tests
from peel_appkit import SCENES


def options(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("-p", "--package", choices=("bruhs-peel", "bruhs-ui", "peel-ui"))
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--test", metavar="FILTER", help="run matching library tests")
    mode.add_argument("--runtime", metavar="FILTER", help="run portable Peel runtime tests")
    mode.add_argument(
        "--appkit", choices=SCENES, help="replay one native scene and save PNGs under target/peel-dev"
    )
    parser.add_argument("--watch", action="store_true", help="rerun after saves, including after failures")
    args = parser.parse_args(argv)
    if args.runtime is not None and args.package not in (None, "peel-ui"):
        parser.error("--runtime selects peel-ui")
    args.package = args.package or ("peel-ui" if args.runtime else "bruhs-peel")
    if args.appkit and (sys.platform != "darwin" or args.package != "bruhs-peel"):
        parser.error("--appkit needs bruhs-peel on macOS")
    for value in (args.runtime, args.test):
        if value is not None and (not value.strip() or value.startswith("-")):
            parser.error("Supply a nonempty test filter without a leading dash")
    return args


def command(args):
    flags = ["--offline", "--locked", "-p", args.package]
    if args.appkit:
        return [sys.executable, "scripts/peel_appkit.py", "--scene", args.appkit]
    if args.runtime:
        return ["cargo", "test", *flags, "--no-default-features", "--test", "runtime", "--", args.runtime]
    if args.test:
        return ["cargo", "test", *flags, "--lib", "--", args.test]
    return ["cargo", "check", *flags, "--lib"]


def execute(args, env):
    cmd = command(args)
    if args.test or args.runtime:
        with tempfile.TemporaryDirectory(prefix="peel-dev-") as folder:
            log = Path(folder) / "test.log"
            with log.open("wb") as output:
                result = subprocess.run(cmd, env=env, stdout=output)
            print(log.read_text(errors="replace"), end="")
            if not result.returncode and not passed_tests(log):
                print("No passing tests. Check the filter.", file=sys.stderr)
                return 1
            return result.returncode
    return subprocess.run(cmd, env=env).returncode


def trim_cache(cache, limit=8 * GIB):
    """Count Cargo hard links once and retire old incremental data before a cold build."""
    seen = set()
    total = 0
    sizes = {}
    incremental = cache / "debug/incremental"
    for base, _, files in os.walk(cache):
        directory = Path(base)
        under = directory.relative_to(cache).parts
        bucket = incremental / under[2] if under[:2] == ("debug", "incremental") and len(under) > 2 else None
        for name in files:
            stat = (directory / name).lstat()
            ident = (stat.st_dev, stat.st_ino)
            if ident in seen:
                continue
            seen.add(ident)
            total += stat.st_size
            if bucket:
                sizes[bucket] = sizes.get(bucket, 0) + stat.st_size
    if total <= limit:
        return
    for folder in sorted(sizes, key=lambda p: p.stat().st_mtime_ns):
        shutil.rmtree(folder)
        total -= sizes[folder]
        if total <= limit * 0.9:
            return
    if total > limit:
        shutil.rmtree(cache)
        print("Cleared Peel build cache above 8 GiB. Next run will rebuild.", file=sys.stderr)


def maintain_cache(root, cache):
    # Check once a minute across watchers sharing the same build lock.
    stamp = root / "cache-checked"
    try:
        age = time.time() - stamp.stat().st_mtime
        if 0 <= age < 60:
            return
    except FileNotFoundError:
        pass
    trim_cache(cache)
    stamp.touch()


@contextmanager
def build_environment():
    root = Path("target/peel-dev")
    root.mkdir(parents=True, exist_ok=True)
    cache = root / "build"
    if root.resolve() != root.absolute() or cache.is_symlink():
        raise ValueError(f"Refusing linked build directory {cache}")
    env = dict(
        os.environ,
        CARGO_TERM_COLOR="never",
        CARGO_NET_OFFLINE="true",
        CARGO_TARGET_DIR=str(cache.absolute()),
        BRUHS_SERVER_URL="http://127.0.0.1:0",
        BRUHS_CAPTURE_URL="http://127.0.0.1:0",
    )
    start = time.monotonic()
    with lock(root / "lock"):
        waited = time.monotonic() - start
        try:
            yield env, waited
        finally:
            maintain_cache(root, cache)


def run(args):
    start = time.monotonic()
    with build_environment() as (env, waited):
        result = execute(args, env)
    print(
        f"Peel {'failed' if result else 'finished'} in {time.monotonic() - start:.2f}s "
        f"(waited {waited:.2f}s for the build directory)",
        flush=True,
    )
    return result


def inputs(args):
    data = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"]
        )
    )
    packages = {Path(p["manifest_path"]).parent: p for p in data["packages"]}
    first = next(path for path, p in packages.items() if p["name"] == args.package)
    paths = [Path("Cargo.toml"), Path("Cargo.lock"), Path("rust-toolchain.toml"), Path(".cargo")]
    pending = [first]
    seen = set()
    while pending:
        root = pending.pop()
        if root in seen:
            continue
        seen.add(root)
        paths.extend(root / name for name in ("Cargo.toml", "build.rs", "src", "assets"))
        for dep in packages[root]["dependencies"]:
            if dep.get("path") and Path(dep["path"]) in packages:
                pending.append(Path(dep["path"]))
    if args.package == "bruhs-peel":
        paths.extend([Path("crates/bruhs-desktop/assets"), Path("crates/bruhs-desktop/tests/fixtures")])
    if args.appkit:
        paths.append(first / "examples")
    if args.test or args.runtime:
        paths.append(first / "tests")
    return paths


def watch(args):
    try:
        from watchfiles import watch as changes
    except ImportError:
        sys.exit("For --watch, run uv run --script scripts/peel_dev.py with the same arguments.")
    paths = [path for path in inputs(args) if path.exists()]
    # Subscribe before building so a save during compilation triggers another run.
    events = changes(*paths, debounce=200, step=50, rust_timeout=200, yield_on_timeout=True)
    next(events)
    while True:
        run(args)
        print("Watching Peel sources. Ctrl-C to stop.", flush=True)
        for batch in events:
            if batch:
                break
        else:
            return


if __name__ == "__main__":
    os.chdir(Path(__file__).resolve().parents[1])
    try:
        args = options(sys.argv[1:])
        sys.exit(watch(args) if args.watch else run(args))
    except KeyboardInterrupt:
        sys.exit(130)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
