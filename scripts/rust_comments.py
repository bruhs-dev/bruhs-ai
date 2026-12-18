"""Reject added implementation comments in first-party Rust, including tests."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys

from changed_coverage import added_lines
from local_checks import changed_paths, git

ROOT = Path(__file__).resolve().parents[1]


def baseline(base):
    if base:
        return git("rev-parse", "--verify", "--end-of-options", base + "^{commit}").decode().strip()
    if git("rev-parse", "--is-shallow-repository").strip() == b"true":
        raise ValueError("Fetch history or supply --base with a locally available revision.")
    adoption = git("log", "-1", "--format=%H", "--diff-filter=A", "--", "scripts/rust_comments.py").strip()
    parents = git("log", "-1", "--format=%P", adoption.decode() or "HEAD").split()
    return parents[0].decode() if parents else None


def renamed_from(revision):
    """Map each staged or committed renamed path to its path at `revision`, so moved comments stay old."""
    fields = git("diff", "--find-renames", "--name-status", "--diff-filter=R", "-z", revision, "--").split(b"\0")
    return {os.fsdecode(new): old for status, old, new in zip(fields[::3], fields[1::3], fields[2::3])
            if status.startswith(b"R")}


def sources(revision, scopes):
    tracked = set(git("ls-tree", "-rz", "--name-only", revision).split(b"\0")) if revision else set()
    renamed = renamed_from(revision) if revision else {}
    paths = changed_paths(revision) if revision else {
        os.fsdecode(p) for p in git("ls-files", "-co", "--exclude-standard", "-z").split(b"\0") if p}
    for name in sorted(paths):
        path = Path(name)
        if (path.suffix != ".rs" or path.parts[0] == "third_party" or "target" in path.parts
                or not path.is_file() or path.is_symlink()
                or (scopes and not any(path.is_relative_to(folder) for folder in scopes))):
            continue
        before = None
        if os.fsencode(name) in tracked:
            before = git("cat-file", "blob", f"{revision}:{name}").decode()
        elif name in renamed:
            before = git("cat-file", "blob", f"{revision}:{os.fsdecode(renamed[name])}").decode()
        yield path, before, path.read_text(encoding="utf-8")


def parse(files):
    requests = []
    for path, before, after in files:
        for source in (before, after):
            if source is not None:
                requests.append(json.dumps([str(path.absolute()), source], ensure_ascii=False))
    if not requests:
        return
    command = ["cargo", "run", "--quiet", "--offline", "--locked", "--manifest-path",
               str(ROOT / "tools/rust-comments/Cargo.toml")]
    if not os.environ.get("CARGO_TARGET_DIR"):
        command.extend(["--target-dir", str(ROOT / "target/rust-comments")])
    result = subprocess.run(command, input=("\n".join(requests) + "\n").encode(),
                            stdout=subprocess.PIPE, check=True, cwd=ROOT)
    rows = iter(result.stdout.splitlines())
    for path, before, _ in files:
        old = json.loads(next(rows)) if before is not None else []
        new = json.loads(next(rows))
        if isinstance(new, str):
            raise ValueError(f"{path}: Rust tokenization failed ({new}). Fix the syntax and retry.")
        yield path, [] if isinstance(old, str) else old, new


def suggestion(path, text):
    if text.startswith("// SAFETY:"):
        return "Put a concrete SAFETY justification immediately before the unsafe operation."
    if text.startswith(("///", "//!", "/**", "/*!")):
        return "Document the public API or give the private item a name that states its purpose."
    if "TODO" in text or "FIXME" in text:
        return "Track remaining work in an issue and cover the missing case with a test."
    if "test" in path.stem or "tests" in path.parts:
        return "Give this case a descriptive test name or use a named fixture and assertion."
    return "Remove dead code, extract a named helper or express the invariant with an assertion."


def violations(revision, files):
    parsed = list(parse(files))
    # A comment removed from one changed file and added to another moved with its code.
    moved = Counter()
    for _, old, new in parsed:
        moved += Counter(text for _, _, text in old) - Counter(text for _, _, text in new)
    for path, old, new in parsed:
        if not new:
            continue
        existing = Counter(text for _, _, text in old)
        added = None
        if old:
            if Counter(text for _, _, text in new) <= existing:
                continue
            added = added_lines(git("--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv",
                                    "--no-renames", "-U0", revision, "--", str(path)))
        changed = []
        for start, end, text in new:
            first = start if added is None else next((n for n in range(start, end + 1) if n in added), None)
            if first is None:
                existing[text] -= 1
            else:
                changed.append((first, text))
        for line, text in changed:
            if existing[text] > 0:
                existing[text] -= 1
            elif moved[text] > 0:
                moved[text] -= 1
            else:
                yield f"{path}:{line}: new Rust implementation comment. {suggestion(path, text)}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", help="compare against this commit, including working tree changes")
    parser.add_argument("--scope", action="append", type=Path, help="limit to a workspace package directory")
    args = parser.parse_args()
    try:
        revision = baseline(args.base)
        files = list(sources(revision, args.scope))
        errors = list(violations(revision, files))
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        print(f"Cannot check Rust comments: {error}", file=sys.stderr)
        return 2
    for error in errors:
        print(error, file=sys.stderr)
    print(f"Rust comments: {len(files)} changed files, {len(errors)} violations, base {revision or 'empty tree'}")
    return int(bool(errors))


if __name__ == "__main__":
    sys.exit(main())
