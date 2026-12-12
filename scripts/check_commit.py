#!/usr/bin/env python3
"""Give commit subject advice locally. Opt into format errors with --strict."""

import argparse
from pathlib import Path
import re
import subprocess
import sys

HEADER = re.compile(r"([a-z]+)(?:\(([^()\n]+)\))?!?: (\S.*)")
TYPES = frozenset(
    "feat fix perf refactor test docs build ci chore style revert deps bench release".split()
)
GENERATED = ("Merge ", 'Revert "', "fixup! ", "squash! ", "amend! ")


def check(subject):
    """Return separate errors and advisory messages. History is never blocked."""
    if subject.startswith(GENERATED):
        return [], []
    errors, advice = [], []
    match = HEADER.fullmatch(subject)
    if not match:
        errors.append("use type(scope): summary, e.g. fix(core): preserve tied mail events")
    elif match[1] not in TYPES:
        errors.append("use a team type or add the missing type to the shared list")
    if len(subject) > 100:
        advice.append("consider moving details to the body (over 100 characters)")
    return errors, advice


def history(revision, count):
    lines = subprocess.check_output(
        ["git", "log", "--no-merges", f"-{count}", "--format=%h %s",
         "--end-of-options", revision, "--"],
        text=True,
    ).splitlines()
    subjects = [line.partition(" ")[2] for line in lines]
    matched = sum(HEADER.fullmatch(subject) is not None for subject in subjects)
    print(f"{matched}/{len(lines)} match the header shape")
    for line, subject in zip(lines, subjects):
        errors, advice = check(subject)
        if errors or advice:
            print(line, " | ", " / ".join(errors + advice))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("message", nargs="?", type=Path, help="commit message file or stdin")
    parser.add_argument("--history", metavar="REV", help="report only, ignore merges")
    parser.add_argument("--count", type=int, default=100)
    parser.add_argument("--strict", action="store_true", help="fail on format or type errors")
    args = parser.parse_args()
    if args.history:
        if args.count < 1:
            parser.error("--count must be positive")
        history(args.history, args.count)
        return 0
    raw = args.message.read_text(encoding="utf-8") if args.message else sys.stdin.read()
    errors, advice = check(raw.partition("\n")[0].rstrip())
    for item in errors + advice:
        print(f"Commit subject advice: {item}", file=sys.stderr)
    return int(args.strict and bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())
