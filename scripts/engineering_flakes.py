"""Compare named libtest results only within one checkout and Cargo configuration."""

from collections import Counter, defaultdict
import os
import platform
import re
import shlex
import shutil
import sys

from engineering_history import previous


def configuration(command):
    cargo = command[:command.index("--")] if "--" in command else command
    packages = sorted(cargo[i + 1] for i, arg in enumerate(cargo) if arg == "-p")
    flags = [part for package in packages for part in ("-p", package)]
    if "--workspace" in cargo:
        flags.append("--workspace")
    if "--no-default-features" in cargo:
        flags.append("--no-default-features")
    if "--features" in cargo:
        features = sorted(set(cargo[cargo.index("--features") + 1].replace(",", " ").split()))
        flags.extend(["--features", ",".join(features)])
    return flags


def parse(text, code, name=None):
    """Require a completed, internally consistent harness for every selected binary."""
    if code not in (0, 101) or re.search(
            r"^error(?!: (?:test failed, to rerun pass |\d+ targets? failed:))[:\[]|^Caused by:", text, re.M):
        return "infrastructure", []
    cases = []
    blocks = re.split(r"(?m)(?=^     Running |^   Doc-tests )", text)
    for block in blocks:
        if not block.startswith(("     Running ", "   Doc-tests ")) and len(blocks) > 1:
            continue
        header = block.partition("\n")[0].strip()
        target = header.split(" (", 1)[0] if header.startswith(("Running ", "Doc-tests ")) else ""
        if match := re.search(r"[/\\]([^/\\]+)-[0-9a-f]{16}(?:\.exe)?\)$", header):
            target += " " + match[1]
        # A test may start the same executable in a child. Count each name once
        # and reconcile it against the outer harness's final summary.
        sizes = re.findall(r"^running (\d+) tests?$", block, re.M)
        summaries = re.findall(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;",
                               block, re.M)
        if not sizes or not summaries:
            return "infrastructure", []
        state, passed, failed, ignored = summaries[-1]
        rows = re.findall(r"^test (.+?) (?:- should panic )?\.\.\. (ok|FAILED)$", block, re.M)
        unique = dict(rows)
        if (int(passed) + int(failed) + int(ignored) != int(sizes[0])
                or len(unique) != int(passed) + int(failed) or len(set(rows)) != len(unique)
                or list(unique.values()).count("FAILED") != int(failed)
                or (state == "FAILED") != bool(int(failed))):
            return "infrastructure", []
        cases.extend((target, test, "passed" if verdict == "ok" else "failed")
                     for test, verdict in unique.items())
    if (code == 101) != any(row[2] == "failed" for row in cases):
        return "infrastructure", []
    if not cases:
        return "zero_matches", []
    if len({(binary, test) for binary, test, _ in cases}) != len(cases):
        return "ambiguous", []
    if name and (len(cases) != 1 or cases[0][1] != name):
        return "ambiguous", []
    return ("failed" if code else "passed"), cases


def observe(folder, report, command, log, cases):
    if not cases:
        return
    report["platform"] = [sys.platform, platform.machine(), os.environ.get("CARGO_BUILD_TARGET", "")]
    flags = configuration(command)
    scope = command[:command.index("--")] if "--" in command else command
    target = []
    if "--lib" in scope:
        target = ["--lib"]
    for option in ("--bin", "--test"):
        if option in scope:
            target = ["--integration" if option == "--test" else option, scope[scope.index(option) + 1]]
    report.setdefault("observations", []).append(dict(flags=flags, target=target, cases=cases))
    if "first_failure" not in report and any(row[2] == "failed" for row in cases):
        path = folder / "first-failure.log"
        shutil.copyfile(log, path)
        report["first_failure"] = str(path)


def counts(report):
    for group in report.get("observations", []):
        for target, name, outcome in group["cases"]:
            yield (tuple(group["flags"]), target, name), outcome, group["target"]


def review(report, status, summary):
    if status not in ("passed", "failed", "flaky") or not report.get("observations"):
        return status, summary
    totals = defaultdict(Counter)
    targets = {}
    for key, outcome, target in counts(report):
        totals[key][outcome] += 1
        targets[key] = target
    for kind in ("repeat", "check", "gate"):
        for old in previous(kind, report["source"]):
            if (old["source"] != report["source"] or old.get("platform") != report["platform"]
                    or old["status"] not in ("passed", "failed", "flaky")):
                continue
            for key, outcome, target in counts(old):
                if key in totals:
                    totals[key][outcome] += 1
                    if target:
                        targets[key] = target
    problems = report["failures"] = []
    for key, tally in totals.items():
        if not tally["failed"]:
            continue
        flags, binary, name = key
        command = ["python3", "scripts/engineering.py", "repeat", *flags, *targets[key],
                   "--test", name, "--isolated"]
        if report.get("timeout", 900) != 900:
            command.extend(["--timeout", str(report["timeout"])])
        problems.append(dict(test=name, binary=binary, passed=tally["passed"], failed=tally["failed"],
                             reproduce=shlex.join(command)))
    if not problems:
        return status, summary
    problems.sort(key=lambda row: (not row["passed"], -row["failed"], row["test"]))
    if problems[0]["passed"]:
        status = "flaky"
    lines = [summary.partition("\n")[0][:260]]
    for row in problems[:3]:
        label = "flaky" if row["passed"] else "failed"
        detail = f"{row['test']} · {label} · {row['failed']} failed, {row['passed']} passed"
        if len("\n".join([*lines, detail, row["reproduce"]])) > 1550:
            break
        lines.extend([detail, row["reproduce"]])
    remaining = len(problems) - (len(lines) - 1) // 2
    if remaining:
        lines.append(f"{remaining} more in report.json")
    return status, "\n".join(lines)
