#!/usr/bin/env python3
"""Run local native sidebar trials on macOS. No account or network is needed."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tempfile
import time

QUERIES = {"search-hit": "quartz", "search-miss": "no-native-title-matches-this-query",
           "clear-search": ""}
COUNTERS = ("thread_cpu_ms", "process_cpu_ms", "physical_footprint_bytes", "energy_nj",
            "gpu_utilisation_delta_raw")


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def record(output, name):
    values = [json.loads(line[len(name) + 1:]) for line in output.splitlines()
              if line.startswith(name + " ")]
    require(len(values) == 1, f"expected one {name} record")
    return values[0]


def measure(rows, action, threads, samples, warmups):
    require(action in QUERIES and samples > 0, "invalid trial")
    require(len(rows) == samples + warmups, "incomplete sample set")
    metrics = {}
    for i, row in enumerate(rows):
        require(row["iteration"] == i and row["warmup"] == (i < warmups), "invalid iteration")
        require([row["viewport_width"], row["viewport_height"], row["scale_factor"]]
                == [1280, 900, 2], "requires a 1280 x 900 content area at 2x")
        count = {"search-hit": 1, "search-miss": 0, "clear-search": threads}[action]
        if "validation" in row:
            v = row["validation"]
            require(v["sidebar_query"] == QUERIES[action] and v["sidebar_visible"]
                    and v["sidebar_order_ids"] == count and row["frames"],
                    "wrong GPUI state or no draw")
        else:
            require(row["rows"] == count and row["action"] == action, "wrong Peel state")
        if i < warmups:
            continue
        values = {key: row["cpu"][key] for key in COUNTERS}
        for key in ("dispatch_ms", "handler_to_following_callback_ms"):
            values[key] = row[key]
        for key, value in values.items():
            if key in ("thread_cpu_ms", "process_cpu_ms", "dispatch_ms",
                       "handler_to_following_callback_ms"):
                require(value is not None, f"missing {key}")
            if value is not None:
                require(math.isfinite(value) and value >= 0, f"invalid {key}")
            metrics.setdefault(key, []).append(value)
    return {key: (None if None in values or not any(values) else
                  sorted(values)[math.ceil(samples * .95) - 1]) for key, values in metrics.items()}


def launch(cmd, log):
    start = time.time_ns()
    with log.open("x") as f:
        subprocess.run(cmd, stdout=f, check=True, timeout=420)
    return start, log.read_text()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def trial(args, threads, repeat, saved):
    folder = args.out / f"{threads}-{repeat}"
    folder.mkdir()
    report = {}
    for name in (("gpui", "peel") if repeat % 2 else ("peel", "gpui")):
        if name == "gpui":
            with tempfile.TemporaryDirectory(prefix="bruhs-native-perf-") as root:
                start, output = launch([args.gpui, "--native-performance", "--cpu",
                    "--threads", str(threads), "--samples", str(args.samples),
                    "--warmups", str(args.warmups), "--fixture-dir", root, "--keep-input"],
                    folder / "gpui.log")
                data = (Path(root) / "input.json").read_bytes()
            source = record(output, "NATIVE_FIXTURE_INPUT")
            require(not source["cfg_test"] and source["input_sha256"] == sha(data)
                    and source["input_bytes"] == len(data), "bad fixture")
            if saved.exists():
                require(data == saved.read_bytes(), "input changed between trials")
            else:
                saved.write_bytes(data)
            result = record(output, "NATIVE_PERFORMANCE_RESULT")
            require(result["family"] == "cpu" and result["blocked_services"]
                    and all(result["blocked_services"].values()),
                    "missing service isolation")
            rows = result["rows"]
            epoch = rows["redraw"][0]["unix_start_ns"]
        else:
            start, output = launch([args.peel, "--native-sidebar", saved, str(args.samples),
                                    str(args.warmups)], folder / "peel.log")
            result = record(output, "PEEL_NATIVE_RESULT")
            epoch = result["rows"][0]["unix_start_ns"]
            rows = {key: [row for row in result["rows"] if row["action"] == key]
                    for key in QUERIES}
        require(result["threads"] == threads and epoch >= start, "wrong size or clock")
        report[name] = {"launch_to_first_handler_ms": (epoch - start) / 1e6,
            "input_sha256": sha(saved.read_bytes()),
            "p95": {key: measure(rows[key], key, threads, args.samples, args.warmups)
                    for key in QUERIES}}
        print(threads, repeat, name, "validated", flush=True)
    (folder / "report.json").write_text(json.dumps(report, indent=2))
    return report


def artifacts(path, gpui):
    binary = None
    saw_gpui = False
    for line in path.read_text().splitlines():
        entry = json.loads(line)
        if entry["reason"] != "compiler-artifact":
            continue
        if entry["target"]["name"] == "gpui":
            saw_gpui = True
            require(gpui and "test-support" not in entry["features"], "invalid GPUI artifact")
        if entry["target"]["name"] == ("bruhs-native-performance" if gpui else "appkit"):
            profile = entry["profile"]
            require(not profile["test"] and not profile["debug_assertions"]
                    and profile["opt_level"] == "3", "expected optimized release profile")
            require(binary is None, "ambiguous binary")
            binary = Path(entry["executable"])
    require(saw_gpui == gpui, "wrong renderer")
    require(binary and binary.is_file(), "missing linked artifact")
    return binary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gpui", type=Path, help="Cargo JSON build output")
    parser.add_argument("peel", type=Path, help="Cargo JSON build output")
    parser.add_argument("out", type=Path)
    parser.add_argument("--samples", type=int, default=21)
    parser.add_argument("--warmups", type=int, default=3)
    parser.add_argument("--repeats", type=int, default=2)
    parser.add_argument("--sizes", nargs="+", type=int, default=[100, 512, 2048])
    args = parser.parse_args()
    require(1 <= args.samples <= 100 and 0 <= args.warmups <= 10 and args.repeats >= 1
            and all(2 <= n <= 2048 for n in args.sizes), "unsupported run configuration")
    args.gpui = artifacts(args.gpui, True)
    args.peel = artifacts(args.peel, False)
    args.out.mkdir()
    info = {name: {"sha256": sha(path.read_bytes()), "bytes": path.stat().st_size}
            for name, path in [("gpui", args.gpui), ("peel", args.peel)]}
    (args.out / "config.json").write_text(json.dumps({
        "samples": args.samples, "warmups": args.warmups,
        "sizes": args.sizes, "repeats": args.repeats,
    }, indent=2))
    (args.out / "binaries.json").write_text(json.dumps(info, indent=2))
    for n in args.sizes:
        for i in range(1, args.repeats + 1):
            trial(args, n, i, args.out / f"input-{n}.json")


if __name__ == "__main__":
    main()
