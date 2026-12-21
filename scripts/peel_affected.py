"""Choose focused Peel tests from changed workspace paths."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import peel_dev as dev
from local_checks import changed_paths


def select(paths):
    suites = set()
    for path in paths:
        name = Path(os.path.relpath(path)).as_posix()
        if name == "peel" or name.startswith(("scripts/peel_", "scripts/test_peel_")):
            suites.add("tooling")
        elif name.startswith("crates/bruhs-ui/examples/gallery/"):
            suites.add("gallery")
            if name.endswith("/inspect.rs"):
                suites.add("preview")
        elif name.startswith(
            (
                "crates/bruhs-peel/src/preview",
                "crates/bruhs-peel/src/workspace_components",
                "crates/bruhs-peel/src/workspace_parts",
                "crates/bruhs-peel/src/workspace_views",
            )
        ):
            suites.add("preview")
        elif name.startswith("crates/bruhs-peel/src/chat/"):
            suites.update(["chat", "preview"])
        elif name.startswith("crates/bruhs-peel/src/dock/"):
            suites.update(["dock", "preview"])
        elif name.startswith("crates/bruhs-peel/"):
            suites.add("app")
        elif name.startswith(("crates/bruhs-ui/", "crates/bruhs-desktop/assets/")):
            suites.update(["ui", "gallery", "app"])
        elif name in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml") or name.startswith(
            ("crates/peel/", ".cargo/", "crates/bruhs-models/", "crates/bruhs-time/", "crates/bruhs-os/")
        ):
            suites.update(["runtime", "ui", "gallery", "app"])
        elif name.startswith("crates/"):
            suites.add("app")
    if "app" in suites:
        suites.difference_update(["chat", "dock", "preview"])
    return sorted(suites)


def command(suite):
    if suite == "tooling":
        return [sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-p", "test_peel_*.py"]
    base = ["cargo", "test", "--offline", "--locked", "-p"]
    if suite == "gallery":
        return base + ["bruhs-ui", "--example", "gallery", "--features", "gallery-capture"]
    if suite == "runtime":
        return base + ["peel-ui", "--no-default-features"]
    if suite == "ui":
        return base + ["bruhs-ui", "--lib"]
    cmd = base + ["bruhs-peel", "--features", "test-support", "--lib"]
    if suite != "app":
        cmd += ["--", suite + "::"]
    return cmd


def run(paths, plan=False):
    selected = select(paths)
    if not selected:
        print("No affected Peel suites.")
        return 0
    print("Selected Peel suites:", ", ".join(selected), flush=True)
    failed = False
    for suite in selected:
        cmd = command(suite)
        print(" ".join(cmd), flush=True)
        if plan:
            continue
        if suite == "tooling":
            failed |= subprocess.run(cmd).returncode != 0
            continue
        with dev.build_environment() as (env, _), tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "suite.log"
            with log.open("wb") as stream:
                result = subprocess.run(cmd, env=env, stdout=stream, stderr=subprocess.STDOUT)
            count = dev.passed_tests(log)
            if result.returncode or not count:
                print(log.read_text(errors="replace"))
                failed = True
            print(f"{suite}   {count} tests passed", flush=True)
    return int(failed)


def affected(args):
    if not args.watch:
        return run(args.paths or changed_paths("HEAD"), args.plan)
    from watchfiles import watch

    if args.paths or args.plan:
        raise ValueError("--watch selects the saved files automatically")
    inputs = dev.inputs(dev.options(["--test", "watch"]))
    inputs += [
        Path("scripts"),
        Path("peel"),
        Path("crates/bruhs-ui/examples/gallery"),
        Path("crates/bruhs-peel/examples"),
        Path("crates/peel/tests"),
    ]
    events = watch(*(p for p in inputs if p.exists()), yield_on_timeout=True, rust_timeout=250)
    next(events)
    run(changed_paths("HEAD"))
    print("Watching for affected Peel tests.", flush=True)
    for batch in events:
        if batch:
            run([os.path.relpath(name) for _, name in batch])
