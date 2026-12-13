"""Measure release workloads on this machine. Compare only against an explicit local run."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
from statistics import median
import subprocess
import sys
import time

from engineering_history import ROOT, begin, record
from local_checks import passed_tests, workspace

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench.workbench.run import Campaign  # noqa: E402


def parse(suite, text):
    if suite == "hotpaths":
        rows = re.findall(r"^(.+?) +median +([\d.]+) ms$", text, re.M)
        values = {label + " ms": float(n) for label, n in rows}
        if len(values) != 6 or len(rows) != 6:
            raise ValueError("Missing or duplicate hotpath timings")
    else:
        rows = re.findall(r"^(?:test \S+ \.\.\. )?((?:native |workspace snapshot).+?): p50 ([\d.]+) ms, p95 ([\d.]+) ms$",
                          text, re.M)
        values = {f"{label} {key} ms": float(n) for label, p50, p95 in rows
                  for key, n in [("p50", p50), ("p95", p95)]}
        if len(values) != len(rows) * 2 or not all(any(label.startswith(prefix) for label, *_ in rows)
                                                  for prefix in ("native tasks", "native inbox", "workspace snapshot")):
            raise ValueError("Missing or duplicate desktop timings")
    return values


def measure_server(server, path):
    fixture = Campaign(server.resolve(), path, 60)
    try:
        start = time.perf_counter()
        fixture.start(poll_seconds=0.002)
        elapsed = (time.perf_counter() - start) * 1000
        rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(fixture.process.pid)]))
        if rss <= 0:
            raise ValueError("Missing resident memory sample")
        return {"server ready ms": elapsed, "resident MiB": rss / 1024}
    finally:
        fixture.close()
        fixture.server.unlink()


def regressions(values, baseline, percent):
    if values.keys() != baseline.keys() or not values:
        raise ValueError("Metrics changed. Collect a new baseline.")
    bad = []
    for metric, value in values.items():
        old = baseline[metric]
        if not all(math.isfinite(v) and v >= 0 for v in [old, value]):
            raise ValueError("Invalid performance sample")
        floor = 1 if metric.endswith("MiB") else 5 if metric == "server ready ms" else 0.05
        if value - old > max(old * percent / 100, floor):
            bad.append(f"{metric} {old:.3f} → {value:.3f}")
    return bad


def run(args, folder, report):
    suite = args.suite
    identity = dict(suite=suite, host=hashlib.sha256(platform.node().encode()).hexdigest(),
                    platform=platform.platform(), machine=platform.machine(),
                    rustc=subprocess.check_output(["rustc", "-Vv"], text=True),
                    runner=hashlib.sha256(Path(__file__).read_bytes()).hexdigest())
    report.update(identity=identity, samples=[], baseline=args.baseline, max_slowdown=args.max_slowdown)
    if args.baseline:
        path = ROOT / args.baseline / "report.json"
        if not re.fullmatch(r"perf-[\w-]+", args.baseline) or not path.resolve().is_relative_to(ROOT.resolve()):
            raise ValueError("Supply a local perf run ID")
        prior = json.loads(path.read_text())
        if prior["status"] not in ("baseline", "passed") or prior["identity"] != identity:
            raise ValueError("Baseline did not pass or differs in host, toolchain, runner or workload")
    env = dict(os.environ, CARGO_TERM_COLOR="never", BRUHS_SERVER_URL="http://127.0.0.1:0",
               BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    flags = ["--offline", "--locked"]
    if suite == "server":
        subprocess.run(["cargo", "build", *flags, "--release", "-p", "bruhs-server"], check=True, env=env)
        metadata = json.loads(subprocess.check_output(["cargo", "metadata", *flags, "--no-deps",
                                                       "--format-version", "1"]))
        server = Path(metadata["target_directory"]) / "release/bruhs-server"
        report["binary"] = hashlib.sha256(server.read_bytes()).hexdigest()
    elif suite == "desktop":
        command = ["cargo", "test", *flags, "--release", "-p", "bruhs-desktop", "--bin", "bruhs-desktop",
                   "--", "native_library_action_cost", "large_action_cost", "--ignored", "--nocapture",
                   "--test-threads=1"]
    else:
        command = ["cargo", "bench", *flags, "-p", "bruhs-models", "--bench", "hotpaths"]
    for i in range(args.samples):
        if suite == "server":
            sample = measure_server(server, folder / f"sample-{i}")
        else:
            path = folder / f"{i}.log"
            with path.open("wb") as out:
                subprocess.run(command, env=env, stdout=out, stderr=subprocess.STDOUT, check=True)
            if suite == "desktop" and passed_tests(path) != 2:
                raise ValueError("Expected both native workload tests")
            sample = parse(suite, path.read_text(errors="replace"))
        if report["samples"] and sample.keys() != report["samples"][0].keys():
            raise ValueError("Workload changed between samples")
        report["samples"].append(sample)
    values = report["medians"] = {key: round(median(row[key] for row in report["samples"]), 4)
                                  for key in sample}
    bad = report["regressions"] = regressions(values, prior["medians"] if args.baseline else values,
                                              args.max_slowdown)
    if workspace() != report["source"]:
        return "stale", "Source changed during performance measurements"
    status = "failed" if bad else "passed" if args.baseline else "baseline"
    return status, f"{suite} · {args.samples} samples · " + " · ".join(
        bad or [f"{key} {value:.3f}" for key, value in values.items()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["hotpaths", "desktop", "server"])
    parser.add_argument("--samples", type=int, default=3, choices=range(3, 21))
    parser.add_argument("--baseline", help="perf-... directory name from an earlier run")
    parser.add_argument("--max-slowdown", type=float, default=20, help="percent above baseline")
    args = parser.parse_args()
    if not math.isfinite(args.max_slowdown) or args.max_slowdown < 0:
        parser.error("Supply a finite nonnegative budget")
    folder, report = begin("perf")
    try:
        status, summary = run(args, folder, report)
    except (ValueError, OSError, RuntimeError, KeyError, subprocess.SubprocessError) as error:
        status, summary = "invalid", str(error)
    record(folder, report, status, summary)
    sys.exit(int(status not in ("passed", "baseline")))
