"""Generate native and web prompt data from a local Unicode 17.0 directory."""

import argparse
import hashlib
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = {
    "DerivedCoreProperties.txt": "24c7fed1195c482faaefd5c1e7eb821c5ee1fb6de07ecdbaa64b56a99da22c08",
    "emoji-variation-sequences.txt": "bb3d09ef03f206012c7532dd52dc0a21c9efddba0135ea4cf0d9201b8b9bba7e",
    "emoji-zwj-sequences.txt": "5b25441daed2322b068c5e70cda522946a4f0274df864445a1965a92e5fc5cad",
}
NOTICE = "// Copyright © 2025 Unicode, Inc. Unicode-3.0 (third_party/unicode/LICENSE)\n"


def records(directory, name):
    data = (directory / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != SOURCES[name]:
        raise ValueError(f"Expected the Unicode 17.0 edition of {name}")
    for line in data.decode().splitlines():
        row = line.partition("#")[0].strip()
        if row:
            value, prop, *_ = row.split(";")
            yield value.strip(), prop.strip()


def characters(sequence):
    return "".join(chr(int(n, 16)) for n in sequence.split())


def ranges(directory):
    intervals = [(0, 31), (127, 159), (0xFFF9, 0xFFFB)]
    for codes, prop in records(directory, "DerivedCoreProperties.txt"):
        if prop == "Default_Ignorable_Code_Point":
            ends = codes.split("..")
            intervals.append((int(ends[0], 16), int(ends[-1], 16)))
    merged = []
    for lo, hi in sorted(intervals):
        if merged and lo == merged[-1][1] + 1:
            merged[-1] = (merged[-1][0], hi)
        else:
            merged.append((lo, hi))
    return merged


def groups(directory):
    following = defaultdict(set)
    for sequence, prop in records(directory, "emoji-zwj-sequences.txt"):
        if prop == "RGI_Emoji_ZWJ_Sequence":
            parts = characters(sequence).split("\u200d")
            for left, right in zip(parts, parts[1:]):
                following[left[0]].add(right[0])
    by_suffix = defaultdict(str)
    for base, suffixes in sorted(following.items()):
        by_suffix["".join(sorted(suffixes))] += base
    return [(bases, suffixes) for suffixes, bases in by_suffix.items()]


def generate(directory):
    variations = {characters(s) for s, _ in records(directory, "emoji-variation-sequences.txt")}
    bases = "".join(sorted({s[0] for s in variations}))
    if variations != {c + v for c in bases for v in "\ufe0e\ufe0f"}:
        raise ValueError("Presentation selectors require separate tables")
    pairs = groups(directory)
    intervals = ranges(directory)
    rust = NOTICE + f'pub(super) const VARIANTS: &str = "{bases}";\n'
    rust += "pub(super) const JOINS: &[(&str, &str)] = &[\n"
    rust += "".join(f'    ("{a}", "{b}"),\n' for a, b in pairs) + "];\n"
    rust += "pub(super) fn hidden(c: char) -> bool {\n    matches!(c,\n"
    rust += "        " + "\n        | ".join(
        f"'\\u{{{a:x}}}'" if a == b else f"'\\u{{{a:x}}}'..='\\u{{{b:x}}}'"
        for a, b in intervals
    )
    rust += ")\n}\n"
    formatted = subprocess.run(
        ["rustfmt", "--edition", "2021"], input=rust, text=True, capture_output=True, check=True
    )
    yield ROOT / "crates/bruhs-models/src/logic/app_link/unicode.rs", formatted.stdout

    license_text = (ROOT / "third_party/unicode/LICENSE").read_text()
    ts = f"/*! @license\n{license_text}*/\n"
    ts += f"export const variants = new Set('{bases}');\n"
    ts += "export const joins: ReadonlyArray<readonly [string, string]> = [\n"
    ts += "".join(f"  ['{a}', '{b}'],\n" for a, b in pairs) + "];\n"
    pattern = "".join(
        f"\\u{{{a:x}}}" if a == b else f"\\u{{{a:x}}}-\\u{{{b:x}}}"
        for a, b in intervals
    )
    ts += f"export const hidden = /[{pattern}]/u;\n"
    yield ROOT / "site/src/promptUnicode.ts", ts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for path, data in generate(args.directory):
        if args.check:
            if data != path.read_text():
                raise SystemExit(f"Regenerate {path}")
        else:
            path.write_text(data)


if __name__ == "__main__":
    main()
