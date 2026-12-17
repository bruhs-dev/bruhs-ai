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
import shlex
import subprocess
import tempfile
import tomllib
import sys
import time

from engineering_history import ROOT, begin, record
from local_checks import passed_tests, workspace

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench.workbench.run import Campaign  # noqa: E402


PROBE = Path("bench/ui-replay/perf.rs")
PEEL = Path("crates/peel/src/lib.rs")
RUSTC = ["rustc", "--edition=2021", "-O", "-Ccodegen-units=1"]
GATED = ("hotpaths", "peel")


class Missing(ValueError):
    pass


class Incompatible(ValueError):
    pass


def parse(suite, text):
    if suite == "peel":
        rows = re.findall(r"^(\w+) (\d+) (\d+)$", text, re.M)
        if sorted(name for name, *_ in rows) != ["editing", "launch", "scrolling", "streaming"]:
            raise Missing("Missing or duplicate Peel workload")
        if any(int(ns) == 0 for _, ns, _ in rows):
            raise Missing("Empty Peel latency sample")
        return {f"{name} {key}": n for name, ns, calls in rows
                for key, n in [("ms", int(ns) / 1_000_000), ("allocations", int(calls))]}

    if suite == "hotpaths":
        rows = re.findall(r"^(.+?) +median +([\d.]+) ms$", text, re.M)
        values = {label + " ms": float(n) for label, n in rows}
        if len(values) != 6 or len(rows) != 6:
            raise Missing("Missing or duplicate hotpath timings")
    else:
        rows = re.findall(r"^(?:test \S+ \.\.\. )?((?:native |workspace snapshot).+?): p50 ([\d.]+) ms, p95 ([\d.]+) ms$",
                          text, re.M)
        values = {f"{label} {key} ms": float(n) for label, p50, p95 in rows
                  for key, n in [("p50", p50), ("p95", p95)]}
        if len(values) != len(rows) * 2 or not all(any(label.startswith(prefix) for label, *_ in rows)
                                                  for prefix in ("native tasks", "native inbox", "workspace snapshot")):
            raise Missing("Missing or duplicate desktop timings")
    return values


def measure_server(server, path):
    fixture = Campaign(server.resolve(), path, 60)
    try:
        start = time.perf_counter()
        fixture.start(poll_seconds=0.002)
        elapsed = (time.perf_counter() - start) * 1000
        rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(fixture.process.pid)]))
        if rss <= 0:
            raise Missing("Missing resident memory sample")
        return {"server ready ms": elapsed, "resident MiB": rss / 1024}
    finally:
        fixture.close()
        fixture.server.unlink()


def floor(metric):
    if metric.endswith("allocations"):
        return 0
    return 1 if metric.endswith("MiB") else 5 if metric == "server ready ms" else 0.05


def summarize(rows):
    if len(rows) < 3 or not rows[0] or any(not isinstance(row, dict) or row.keys() != rows[0].keys() for row in rows):
        raise Missing("Incomplete performance sample set")
    values, noisy = {}, []
    for key in rows[0]:
        samples = [row[key] for row in rows]
        if any(type(n) not in (int, float) or not math.isfinite(n) or n < 0 for n in samples):
            raise Missing(f"Invalid sample for {key}")
        samples.sort()
        center = values[key] = median(samples)
        if key.endswith("allocations"):
            unstable = samples[0] != samples[-1]
        else:
            trim = len(samples) // 5
            unstable = samples[-1 - trim] - samples[trim] > max(center * 0.10, floor(key))
        if unstable:
            noisy.append(key)
    return values, noisy


def regressions(values, baseline, percent):
    if values.keys() != baseline.keys() or not values:
        raise Missing("Metrics changed. Collect a new baseline.")
    bad = []
    for metric, value in values.items():
        old = baseline[metric]
        if not all(math.isfinite(v) and v >= 0 for v in [old, value]):
            raise Missing("Invalid performance sample")
        if value - old > max(old * percent / 100, floor(metric)):
            bad.append(f"{metric} {old:.3f} → {value:.3f}")
    return bad


def evaluate(report, prior, percent):
    values, noisy = summarize(report["samples"])
    report.update(medians=values, noisy=noisy, regressions=[])
    if prior:
        baseline, unstable = summarize(prior["samples"])
        if values.keys() != baseline.keys():
            raise Missing("Metric inventory differs from baseline")
        noisy[:] = sorted(set(noisy + unstable))
        for key in sorted(values.keys() - {"scrolling allocations"}):
            old, new = baseline[key], values[key]
            if key in noisy:
                # Only a complete separation beyond budget can establish a noisy regression.
                old = max(row[key] for row in prior["samples"])
                new = min(row[key] for row in report["samples"])
            for failure in regressions({key: new}, {key: old}, percent):
                report["regressions"].append(failure + (" (all samples)" if key in noisy else ""))
    if any(row.get("scrolling allocations", 0) for row in report["samples"]):
        report["regressions"].append("warm scrolling must allocate zero times")
    if report["regressions"]:
        return "failed"
    if noisy:
        return "noisy"
    return "passed" if prior else "baseline"


def fingerprint(suite):
    def sha(data):
        return hashlib.sha256(data).hexdigest()

    identity = dict(suite=suite, host=sha(platform.node().encode()), platform=platform.platform(),
                    machine=platform.machine(), processor=platform.processor(), cpus=os.cpu_count(),
                    rustc=subprocess.check_output(["rustc", "-Vv"], text=True),
                    runner=sha(Path(__file__).read_bytes()))
    if suite == "peel":
        return dict(identity, flags=RUSTC, workload=sha(PROBE.read_bytes()))
    # Record build settings without copying toolchain paths or private flags into the report.
    home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    configs = [root / name for root in [home, *(p / ".cargo" for p in [Path.cwd(), *Path.cwd().parents])]
               for name in ("config", "config.toml")]
    profiles = tomllib.loads(Path("Cargo.toml").read_text()).get("profile", {})
    settings = dict(profile={p: profiles.get(p) for p in ("release", "bench")},
                    configs=[sha(p.read_bytes()) for p in configs if p.is_file()],
                    flags={k: v for k, v in os.environ.items() if k.startswith(
                        ("RUST", "CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_", "CARGO_ENCODED_RUSTFLAGS",
                         "CC", "CFLAGS", "CXX", "LDFLAGS", "MACOSX_DEPLOYMENT_TARGET"))})
    identity.update(cargo=subprocess.check_output(["cargo", "-V"], text=True),
                    build=sha(json.dumps(settings, sort_keys=True).encode()))
    if suite == "hotpaths":
        identity["workload"] = sha(Path("crates/bruhs-models/benches/hotpaths.rs").read_bytes())
    return identity


def load_baseline(name, identity):
    path = ROOT / name / "report.json"
    if not re.fullmatch(r"perf-[\w-]+", name) or not path.resolve().is_relative_to(ROOT.resolve()):
        raise ValueError("Supply a local perf run ID")
    if not path.is_file():
        raise Missing(f"Baseline {name} is missing")
    prior = json.loads(path.read_text())
    if not isinstance(prior, dict) or not {"status", "identity", "samples", "sample_count", "medians"} <= prior.keys():
        raise Missing("Incomplete baseline report")
    if prior["status"] not in ("baseline", "passed") or prior["identity"] != identity:
        raise Incompatible("Baseline differs in host, toolchain, build, runner or workload, or did not pass")
    if (not isinstance(prior["samples"], list) or len(prior["samples"]) != prior["sample_count"]
            or summarize(prior["samples"]) != (prior["medians"], [])):
        raise Missing("Incomplete or unstable baseline evidence")
    return prior


def build_peel(folder, report):
    library, binary = folder / "libpeel.rlib", folder / "probe"
    report["build"] = [
        [*RUSTC, "--crate-name=peel", "--crate-type=rlib", str(PEEL), "-o", str(library)],
        [*RUSTC, str(PROBE), "--extern", f"peel={library}", "-o", str(binary)],
    ]
    with (folder / "build.log").open("wb") as log:
        for command in report["build"]:
            subprocess.run(command, check=True, stdout=log, stderr=subprocess.STDOUT)
    library.unlink()
    report["binary"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    return [str(binary)]


def measure(suite, count, folder, report, env):
    flags = ["--offline", "--locked"]
    if suite == "server":
        command = ["cargo", "build", *flags, "--release", "-p", "bruhs-server"]
        subprocess.run(command, check=True, env=env)
        metadata = json.loads(subprocess.check_output(["cargo", "metadata", *flags, "--no-deps",
                                                       "--format-version", "1"]))
        server = Path(metadata["target_directory"]) / "release/bruhs-server"
        report["binary"] = hashlib.sha256(server.read_bytes()).hexdigest()
    elif suite == "desktop":
        command = ["cargo", "test", *flags, "--release", "-p", "bruhs-desktop", "--bin", "bruhs-desktop",
                   "--no-default-features", "--features", "gpui",
                   "--", "native_library_action_cost", "large_action_cost", "--ignored", "--nocapture",
                   "--test-threads=1"]
    elif suite == "peel":
        command = build_peel(folder, report)
    else:
        command = ["cargo", "bench", *flags, "-p", "bruhs-models", "--bench", "hotpaths"]
    report["command"] = command
    for i in range(count):
        if suite == "server":
            sample = measure_server(server, folder / f"sample-{i}")
        else:
            sample = capture(command, suite, folder / f"{i}.log", env)
        report["samples"].append(sample)


def capture(command, suite, path, env):
    with path.open("wb") as out:
        subprocess.run(command, env=env, stdout=out, stderr=subprocess.STDOUT, check=True)
    if suite == "desktop" and passed_tests(path) != 2:
        raise Missing("Expected both native workload tests")
    return parse(suite, path.read_text(errors="replace"))


def prove(folder, report, env):
    command = [*report["command"], "--seed-slowdown"]
    seed = report["proof"] = dict(command=command, samples=[])
    for i in range(len(report["samples"])):
        seed["samples"].append(capture(command, "peel", folder / f"seed-{i}.log", env))
    outcome = evaluate(seed, report, report["max_slowdown"])
    if outcome != "failed" or not any(r.startswith("editing ms ") for r in seed["regressions"]):
        return "failed", "Seeded editing slowdown was not detected"
    return "proved", "Caught seeded slowdown · " + " · ".join(seed["regressions"])


def run(args, folder, report):
    suite = args.suite
    pin = ROOT / f"budget-{suite}"
    if args.gate and pin.exists():
        args.baseline = pin.read_text().strip()
        if not args.baseline:
            raise Missing("Empty performance baseline pin")
    report.update(samples=[], baseline=args.baseline, max_slowdown=args.max_slowdown, sample_count=args.samples)
    if args.gate and not args.baseline:
        report["reproduce"] = f"python3 scripts/engineering_perf.py {suite} --samples {args.samples}"
    if args.baseline:
        report["reproduce"] = shlex.join(["python3", "scripts/engineering_perf.py", suite,
                                          "--samples", str(args.samples), "--baseline", args.baseline,
                                          "--max-slowdown", str(args.max_slowdown)])
    if suite == "peel" and not PEEL.is_file():
        if (args.gate and not args.baseline and not PEEL.parents[1].exists()
                and "crates/peel" not in Path("Cargo.toml").read_text()):
            return "skipped", "Skipping Peel measurements (framework absent from this checkout)."
        raise Missing(f"Required workload source missing: {PEEL}")
    identity = report["identity"] = fingerprint(suite)
    prior = load_baseline(args.baseline, identity) if args.baseline else None
    env = dict(os.environ, CARGO_TERM_COLOR="never", BRUHS_SERVER_URL="http://127.0.0.1:0",
               BRUHS_CAPTURE_URL="http://127.0.0.1:0")
    measure(suite, args.samples, folder, report, env)
    status = evaluate(report, prior, args.max_slowdown)
    detail = report["regressions"] or [f"{key} {value:g}" for key, value in report["medians"].items()]
    summary = f"{suite} · {args.samples} samples · " + " · ".join(detail)
    if report["noisy"]:
        summary += " · noisy: " + ", ".join(report["noisy"])
    if args.prove and status != "failed":
        status, summary = prove(folder, report, env)
    if workspace() != report["source"]:
        return "stale", "Source changed during performance measurements"
    if args.pin and status == "passed":
        if prior["sample_count"] < 5:
            raise Missing("Pinning needs at least five samples in both runs")
        if regressions(prior["medians"], report["medians"], args.max_slowdown):
            return "noisy", "Confirmation much faster than baseline. Recheck on a quiet host before pinning."
        with tempfile.NamedTemporaryFile(mode="w", dir=ROOT, delete=False) as f:
            f.write(args.baseline + "\n")
        os.replace(f.name, pin)
        summary += f" · pinned {args.baseline}"
    return status, summary


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["hotpaths", "desktop", "server", "peel"])
    parser.add_argument("--samples", type=int, default=5, choices=range(3, 21))
    parser.add_argument("--baseline", help="perf-... directory name from an earlier run")
    parser.add_argument("--max-slowdown", type=float, default=20, help="percent above baseline")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--prove", action="store_true", help="inject a 50 ms editing delay into the Peel probe")
    modes.add_argument("--pin", action="store_true", help="adopt a confirmed baseline for the full gate")
    modes.add_argument("--gate", action="store_true", help="use the pinned local baseline when present")
    args = parser.parse_args(argv)
    if not math.isfinite(args.max_slowdown) or args.max_slowdown < 0:
        parser.error("Supply a finite nonnegative budget")
    if args.prove and (args.suite != "peel" or args.baseline):
        parser.error("Use peel --prove without a baseline")
    if (args.pin or args.gate) and (args.suite not in GATED or args.max_slowdown != 20 or args.samples < 5):
        parser.error("Gate budgets require hotpaths or peel, five or more samples and the default 20% budget")
    if (args.pin and not args.baseline) or (args.gate and args.baseline):
        parser.error("Supply --baseline with --pin only, not with --gate")
    folder, report = begin("perf")
    report.update(suite=args.suite, gate=args.gate, pin=args.pin,
                  reproduce=shlex.join(["python3", "scripts/engineering_perf.py", *argv]))
    try:
        status, summary = run(args, folder, report)
    except (Missing, Incompatible) as error:
        status, summary = ("missing" if isinstance(error, Missing) else "incompatible"), str(error)
    except (ValueError, OSError, RuntimeError, TypeError, KeyError, subprocess.SubprocessError) as error:
        status, summary = "invalid", str(error)
    record(folder, report, status, summary)
    return int(status not in ("passed", "baseline", "proved", "skipped") and not (args.gate and status == "noisy"))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
