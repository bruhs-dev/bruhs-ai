#!/usr/bin/env python3
"""Summarize completed paired_reply_cost or AppKit reader traces."""

import argparse
import json
import math
from pathlib import Path

PHASES = ("token", "tool", "output", "resize", "result", "done")
APPKIT = ("appkit-reader", "appkit-follow")
COUNTERS = ("paragraphs", "source_bytes", "layout_requests", "lines")


def summarize(paths, *, matched_samples=None, max_tool_ms=None):
    if max_tool_ms is not None and (not math.isfinite(max_tool_ms) or max_tool_ms <= 0):
        raise ValueError("Expected a positive finite tool budget in milliseconds")
    groups = {}
    for path in paths:
        for line in path.read_text().splitlines():
            # Serial libtest prints the test name on the first output line.
            prefix, marker, payload = line.partition("REPLY ")
            if not marker or (prefix and not (prefix.startswith("test ") and prefix.endswith(" ... "))):
                continue
            event = json.loads(payload)
            key = event["renderer"], event["count"]
            sample = event["sample"]
            trace = groups.setdefault(key, {}).setdefault(sample, {})
            phase = event["phase"]
            if phase in trace or (phase not in PHASES and not (
                    phase == "initial" and key[0] in APPKIT)):
                raise ValueError(f"Duplicate or unknown {phase} in {key} sample {sample}")
            if not math.isfinite(event["us"]) or event["us"] < 0:
                raise ValueError(f"Invalid latency in {key} sample {sample}")
            if matched_samples is not None or max_tool_ms is not None:
                required = ("lines",) if key[0].startswith("appkit-") else COUNTERS[:3]
                for name in required:
                    value = event.get(name)
                    if type(value) is not int or value < 0:
                        raise ValueError(f"Invalid {name} in {key} sample {sample} {phase}")
            trace[phase] = event
    if not groups:
        raise ValueError("No REPLY records")
    if matched_samples is not None:
        expected = {
            (renderer, count)
            for renderer in ("gpui", "session", *APPKIT)
            for count in (100, 1000, 10000)
        }
        if expected != groups.keys():
            raise ValueError(f"Missing or unexpected cases: {sorted(expected ^ groups.keys())}")
        for key, traces in groups.items():
            if len(traces) != matched_samples + 1:
                raise ValueError(f"Expected warmup and {matched_samples} samples for {key}")
    native = {(mode, n) for mode in APPKIT for n in (100, 1000, 10000)}
    if max_tool_ms is not None and not native.issubset(groups):
        raise ValueError(f"Missing native cases: {sorted(native - groups.keys())}")
    # Archived traces did not time the first display. Never mix partial
    # first-display data with a full run or budget a trace without it.
    initial = max_tool_ms is not None or any("initial" in t for g in groups.values() for t in g.values())
    report = []
    for (renderer, count), traces in sorted(groups.items()):
        if len(traces) < 3 or set(traces) != set(range(len(traces))):
            raise ValueError(f"Expected warmup and repeated samples for {renderer} {count}")
        phases = PHASES
        if initial and renderer in APPKIT:
            if any("initial" not in t for t in traces.values()):
                raise ValueError(f"Missing initial display for {renderer} {count}")
            phases = ("initial", *PHASES)
        if any(set(trace) != set(phases) for trace in traces.values()):
            raise ValueError(f"Incomplete trace for {renderer} {count}")
        del traces[0]  # First exposure is always a warmup.
        for phase in phases:
            records = [trace[phase] for trace in traces.values()]
            times = sorted(row["us"] for row in records)
            n = len(times)
            percentiles = {f"p{p}": times[math.ceil(n * p / 100) - 1] for p in (50, 95, 99)}
            counters = {}
            for name in COUNTERS:
                if name in records[0]:
                    values = [row[name] for row in records]
                    counters[name] = [min(values), max(values)]
            report.append({
                "renderer": renderer, "count": count, "phase": phase, "n": n,
                "us": {name: round(value, 3) for name, value in percentiles.items()},
                "min_max": counters,
            })
            if (max_tool_ms is not None and renderer in APPKIT
                    and phase in ("tool", "output") and percentiles["p95"] > max_tool_ms * 1000):
                raise ValueError(f"{renderer} {count} {phase} p95 exceeded {max_tool_ms} ms")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--matched-samples", type=int, metavar="N",
                        help="require all four modes at all three sizes with N measured samples")
    parser.add_argument("--max-tool-ms", type=float, metavar="MS",
                        help="check native tool and output p95 with all sizes and first display")
    parser.add_argument("log", nargs="+", type=Path)
    args = parser.parse_args()
    print(json.dumps(summarize(args.log, matched_samples=args.matched_samples,
                               max_tool_ms=args.max_tool_ms), indent=2))
