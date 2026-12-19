"""Time edit-to-build loops: append a probe function to a crate, run Cargo, restore the file.

    python3 scripts/build_timing.py                     # every scenario, 5 samples each
    python3 scripts/build_timing.py models-check -n 3 --output target/build-timing.json

Each sample first builds the unchanged tree (untimed), then appends a new public
function to the scenario's crate root, so rustc sees a real change, and times the
scenario's commands in order. The file is restored byte for byte, even when Cargo fails or the run is
interrupted by Ctrl-C or SIGTERM; if someone else edited it meanwhile, only the probe is removed.
Run on a quiet machine: the one-minute load average is recorded with every sample.
"""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import sys
import time

SCENARIOS = {
    "models-check": ("crates/bruhs-models/src/lib.rs", ["cargo", "check", "-p", "bruhs-desktop"]),
    "models-build": ("crates/bruhs-models/src/lib.rs", ["cargo", "build", "-p", "bruhs-desktop"]),
    "core-build": ("crates/bruhs-core/src/lib.rs", ["cargo", "build", "-p", "bruhs-desktop"]),
    "core-test-build": ("crates/bruhs-core/src/lib.rs", ["cargo", "test", "-p", "bruhs-core", "--no-run"]),
    # An agent that tests the crate it edited and then builds the app: with
    # unified features the second command reuses the first one's bruhs-core.
    "core-test-then-build": ("crates/bruhs-core/src/lib.rs", ["cargo", "test", "-p", "bruhs-core", "--no-run"],
                             ["cargo", "build", "-p", "bruhs-desktop"]),
}


@contextmanager
def probed(path, serial):
    """Append a uniquely named public function to `path`, restoring the original bytes afterwards."""
    path = Path(path)
    original = path.read_bytes()
    stat = path.stat()
    probe = f"\n#[doc(hidden)]\npub fn __build_timing_probe_{serial}() -> u32 {{\n    {serial}\n}}\n"
    try:
        path.write_bytes(original + probe.encode())
        yield
    finally:
        current = path.read_bytes()
        if current == original + probe.encode():
            path.write_bytes(original)
        elif probe.encode() in current:
            print(f"{path} changed during the build; removing only the probe", file=sys.stderr)
            path.write_bytes(current.replace(probe.encode(), b"", 1))
        else:
            print(f"{path} changed during the build and the probe is gone; left as is", file=sys.stderr)
        os.utime(path, ns=(stat.st_atime_ns, time.time_ns()))


def run(command, cwd):
    started = time.monotonic()
    result = subprocess.run([*command, "--locked", "-q"], cwd=cwd, stdout=subprocess.DEVNULL,
                            stderr=subprocess.PIPE, text=True, check=False)
    if result.returncode != 0:
        raise RuntimeError(f"{' '.join(command)} failed:\n{result.stderr[-4000:]}")
    return time.monotonic() - started


def summarize(samples):
    seconds = [s["seconds"] for s in samples]
    median = statistics.median(seconds)
    return {
        "median": round(median, 2),
        "min": round(min(seconds), 2),
        "max": round(max(seconds), 2),
        "spread": round((max(seconds) - min(seconds)) / median, 3) if median else 0.0,
        "load": [s["load"] for s in samples],
    }


def measure(name, count, cwd):
    relative, *commands = SCENARIOS[name]
    samples = []
    for index in range(count):
        for command in commands:
            run(command, cwd)
        load = round(os.getloadavg()[0], 1)
        with probed(Path(cwd) / relative, f"{os.getpid()}_{index}"):
            seconds = sum(run(command, cwd) for command in commands)
        samples.append({"seconds": round(seconds, 2), "load": load})
        print(f"{name} {index + 1}/{count}: {seconds:.2f}s (load {load})", file=sys.stderr)
    return {"commands": [" ".join(command) for command in commands], "edited": relative, "samples": samples, **summarize(samples)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("scenarios", nargs="*", metavar="SCENARIO", help=f"one of: {', '.join(SCENARIOS)}")
    parser.add_argument("-n", "--samples", type=int, default=5)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    if args.samples < 1:
        parser.error("--samples must be at least 1")
    unknown = sorted(set(args.scenarios) - set(SCENARIOS))
    if unknown:
        parser.error(f"unknown scenario {', '.join(unknown)}; choose from {', '.join(SCENARIOS)}")
    root = Path(__file__).resolve().parent.parent
    report = {"recorded_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
              "scenarios": {name: measure(name, args.samples, root) for name in args.scenarios or SCENARIOS}}
    text = json.dumps(report, indent=2)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(text + "\n")
    print(text)
    return 0


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    sys.exit(main())
