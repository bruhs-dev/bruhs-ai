# /// script
# requires-python = ">=3.11"
# dependencies = ["watchfiles==1.1.1"]
# ///
"""Develop Peel components and verify the shared gallery."""

import argparse
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

import peel_dev

OUT = Path("target/peel-dev/gallery")
FILES = ("controls.png", "review.png", "controls.txt", "review.txt")


def build(env, *, native, tests=False):
    flags = [
        "--offline",
        "--locked",
        "-p",
        "bruhs-ui",
        "--example",
        "gallery",
        "--features",
        "peel/native" if native else "gallery-capture",
    ]
    if tests:
        subprocess.run(["cargo", "test", *flags], check=True, env=env)
    command = ["cargo", "rustc" if native else "build", *flags, "--message-format=json-render-diagnostics"]
    if native:
        from peel_gallery import NATIVE_FLAGS

        command.extend(["--", *NATIVE_FLAGS])
    rows = subprocess.check_output(command, env=env, text=True)
    (binary,) = (
        row["executable"]
        for row in map(json.loads, rows.splitlines())
        if row.get("executable") and row["target"]["name"] == "gallery"
    )
    return Path(binary)


def application(env, *, native, link=()):
    name = "bruhs-peel"
    rows = subprocess.check_output(
        [
            "cargo",
            "rustc" if link else "build",
            "--offline",
            "--locked",
            "-p",
            name,
            "--bin",
            name,
            "--features",
            "test-support",
            "--message-format=json-render-diagnostics",
            *link,
        ],
        env=env,
        text=True,
    )
    (binary,) = (
        row["executable"]
        for row in map(json.loads, rows.splitlines())
        if row.get("executable") and row["target"]["name"] == name
    )
    return Path(binary)


def compare(actual, expected):
    changed = [name for name in FILES if (actual / name).read_bytes() != (expected / name).read_bytes()]
    if changed:
        raise ValueError(f"Gallery differs from {expected} in {', '.join(changed)}")


def measure(binary, directory, env):
    result = subprocess.check_output([binary, "--check", directory], env=env, text=True, timeout=60)
    tag, elapsed = result.strip().split()
    if tag != "switches_ms" or not math.isfinite(float(elapsed)) or float(elapsed) <= 0:
        raise ValueError("Missing gallery timing")
    return float(elapsed)


def verify(args):
    if args.baseline and args.baseline.resolve() == OUT.resolve():
        raise ValueError("Keep the baseline separate from the capture directory")
    if args.budget_ms is not None and (not math.isfinite(args.budget_ms) or args.budget_ms <= 0):
        raise ValueError("Supply a positive, finite budget in milliseconds")
    with peel_dev.build_environment() as (env, _), tempfile.TemporaryDirectory() as temp:
        binary = build(env, native=False, tests=args.command == "check")
        samples = [measure(binary, OUT, env)]
        print(f"Gallery PNGs and control trees in {OUT}", flush=True)
        if args.baseline:
            compare(OUT, args.baseline)
        if args.command != "capture":
            for index in range(2):
                other = Path(temp) / str(index)
                samples.append(measure(binary, other, env))
                compare(OUT, other)
        median = statistics.median(samples)
        print(f"200 headless page switches took {median:.2f} ms (median of {len(samples)})")
        if args.budget_ms is not None and median > args.budget_ms:
            raise ValueError(f"Gallery exceeded the {args.budget_ms} ms budget")
    return 0


def cli(argv):
    if argv[:2] == ["test", "--affected"]:
        import peel_affected

        parser = argparse.ArgumentParser(prog="peel test --affected")
        parser.add_argument("--plan", action="store_true")
        parser.add_argument("--watch", action="store_true")
        parser.add_argument("paths", nargs="*")
        return peel_affected.affected(parser.parse_args(argv[2:]))
    if argv[:1] in (["dev"], ["test"]):
        args = peel_dev.options(argv[1:])
        if argv[0] == "test" and not (args.test or args.runtime):
            raise ValueError("Use peel test --test FILTER or peel test --runtime FILTER")
        return peel_dev.watch(args) if args.watch else peel_dev.run(args)
    parser = argparse.ArgumentParser(prog="peel", description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("dev", help="check a library, watch tests or run an AppKit scene")
    commands.add_parser("test", help="run focused tests or use --affected [--plan | --watch]")
    timing = commands.add_parser("latency", help="time file saves through visible native gallery changes")
    timing.add_argument(
        "--kind",
        choices=["all", "style", "view", "logic", "component", "restart"],
        default="all",
        help="all measures style, layout, logic and component saves. Use restart for a full Cargo handoff",
    )
    timing.add_argument(
        "--screen",
        choices=["controls", "chat", "tasks", "agenda"],
        default="controls",
        help="time component saves in an offline desktop screen",
    )
    timing.add_argument("--samples", type=int, default=5)
    timing.add_argument(
        "--enforce",
        action="store_true",
        help="fail at or above the provisional p95 targets or on offscreen frames",
    )
    commands.add_parser(
        "app",
        help="open the real desktop and watch workspace components",
        description=(
            "Open your normal workspace with its configured services and watch "
            "crates/bruhs-peel/src/workspace_components.rs. Ctrl-C detaches the watcher. "
            "Use 'peel gallery --screen chat' for an offline workspace."
        ),
    )
    gallery = commands.add_parser("gallery", help="open live controls and composer")
    gallery.add_argument("--screen", choices=["controls", "chat", "tasks", "agenda"], default="controls")
    gallery.add_argument(
        "--inspect", action="store_true", help="inspect control keys, roles, geometry and layout time"
    )
    gallery.add_argument("--once", action="store_true", help="open without watching files")
    for name, help_text in [
        ("check", "test, replay, capture and compare the gallery"),
        ("capture", "write headless reference PNGs and control trees"),
        ("bench", "measure 200 headless page switches across three runs"),
    ]:
        command = commands.add_parser(name, help=help_text)
        if name == "check":
            command.add_argument(
                "--native", action="store_true", help="also verify native live edits and workspace restart"
            )
        command.add_argument("--baseline", type=Path, help="compare with a saved capture directory")
        command.add_argument("--budget-ms", type=float, help="fail above this page-switch time")
    args = parser.parse_args(argv)
    if args.command == "latency":
        import peel_latency

        return peel_latency.run(args)
    if args.command == "app":
        import peel_desktop

        return peel_desktop.run()
    if args.command == "gallery":
        from peel_gallery import gallery

        if args.inspect:
            os.environ["PEEL_INSPECT"] = "1"
        return gallery(build if args.screen == "controls" else application, args.once, args.screen)
    result = verify(args)
    if args.command == "check" and args.native:
        from peel_gallery import native_check

        native_check(build, application)
    return result


def main(argv):
    try:
        live = (
            "--watch" in argv
            or argv[:1] in (["latency"], ["app"])
            or (argv[:1] == ["gallery"] and "--once" not in argv)
        )
        if live and "--help" not in argv and "-h" not in argv:
            import importlib.util

            if importlib.util.find_spec("watchfiles") is None:
                if not shutil.which("uv"):
                    raise ValueError("Live Peel commands need watchfiles or uv.")
                os.execvp("uv", ["uv", "run", "--script", __file__, *argv])
        return cli(argv)
    except KeyboardInterrupt:
        return 130
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
