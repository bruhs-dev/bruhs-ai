"""Generate native and web prompt data from a local Unicode 17.0 directory."""

import argparse
import hashlib
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = {
    "DerivedCoreProperties.txt": "24c7fed1195c482faaefd5c1e7eb821c5ee1fb6de07ecdbaa64b56a99da22c08",
    "DerivedCombiningClass.txt": "191463abfbd202703c6fd6776a92a23ac44ec65e0476a7f95aa91ca492cef29b",
    "DerivedGeneralCategory.txt": "d62e5bab70ca74f099343f71224fa051cb1fdd61a1ab45c0488c44cfc0b6102e",
    "DerivedJoiningType.txt": "f39ebe974825d6736aee15582250307aa532b2cfab3caf3f86bd23fddc9c5c4d",
    "IndicSyllabicCategory.txt": "3fc122f4cf58b0c19268d5f810263b04ab4e1e67743386ec0e0ada9c76aec5be",
    "PropertyValueAliases.txt": "64e9a5f76f7a1e8b5a47d6a1f9a26522a251208f5276bdfa1559dac7cf2e827a",
    "ScriptExtensions.txt": "ec2107e58825a1586acee8e0911ce18260394ac8b87e535ca325f1ccbeb06bc6",
    "Scripts.txt": "9f5e50d3abaee7d6ce09480f325c706f485ae3240912527e651954d2d6b035bf",
    "emoji-sequences.txt": "12cc8267dc33cbd11ed32bcf6fc5dc2ad9c7a77bae1bdfba2f41b1b9b3ead8dd",
    "emoji-variation-sequences.txt": "bb3d09ef03f206012c7532dd52dc0a21c9efddba0135ea4cf0d9201b8b9bba7e",
    "emoji-zwj-sequences.txt": "5b25441daed2322b068c5e70cda522946a4f0274df864445a1965a92e5fc5cad",
}
NOTICE = "// Copyright © 2025 Unicode, Inc. Unicode-3.0 (third_party/unicode/LICENSE)\n"
LAST = 0x10FFFF


def rows(directory, name):
    data = (directory / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != SOURCES[name]:
        raise ValueError(f"Expected the Unicode 17.0 edition of {name}")
    for line in data.decode().splitlines():
        row = line.partition("#")[0].strip()
        if row:
            yield [field.strip() for field in row.split(";")]


def records(directory, name):
    for value, prop, *_ in rows(directory, name):
        yield value, prop


def code_points(codes):
    ends = codes.split("..")
    return int(ends[0], 16), int(ends[-1], 16)


def characters(sequence):
    return "".join(chr(int(n, 16)) for n in sequence.split())


def merge(intervals):
    merged = []
    for lo, hi in sorted(intervals):
        if merged and lo <= merged[-1][1] + 1:
            merged[-1] = (merged[-1][0], max(hi, merged[-1][1]))
        else:
            merged.append((lo, hi))
    return merged


def where(directory, name, accept):
    return merge(code_points(codes) for codes, prop in records(directory, name) if accept(prop))


def ranges(directory):
    intervals = [(0, 31), (127, 159), (0xFFF9, 0xFFFB)]
    intervals += where(directory, "DerivedCoreProperties.txt", lambda p: p == "Default_Ignorable_Code_Point")
    return merge(intervals)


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


def flags(directory):
    sequences = [
        characters(sequence)
        for sequence, prop in records(directory, "emoji-sequences.txt")
        if prop == "RGI_Emoji_Tag_Sequence"
    ]
    for sequence in sequences:
        if sequence[-1] != "\U000e007f" or not all("\U000e0020" <= c < "\U000e007f" for c in sequence[1:-1]):
            raise ValueError("Tag sequences require a new matching rule")
    return sequences


def points(intervals):
    return {p for lo, hi in intervals for p in range(lo, hi + 1)}


def joining(directory):
    categories = [(code_points(codes), prop) for codes, prop in records(directory, "DerivedGeneralCategory.txt")]
    nonspacing = merge(r for r, prop in categories if prop == "Mn")
    classed = points(where(directory, "DerivedCombiningClass.txt", lambda p: p != "0"))
    return {
        "JOINING_LEFT": where(directory, "DerivedJoiningType.txt", lambda p: p in ("D", "L")),
        "JOINING_RIGHT": where(directory, "DerivedJoiningType.txt", lambda p: p in ("D", "R")),
        "TRANSPARENT": where(directory, "DerivedJoiningType.txt", lambda p: p == "T"),
        "LETTERS": merge(r for r, prop in categories if prop in ("Lu", "Ll", "Lt", "Lm", "Lo")),
        "MARKS": nonspacing,
        "ATTACHED_MARKS": merge((p, p) for p in points(nonspacing) & classed),
        "VIRAMAS": where(directory, "DerivedCombiningClass.txt", lambda p: p == "9"),
        "DEPENDENT_VOWELS": where(directory, "IndicSyllabicCategory.txt", lambda p: p == "Vowel_Dependent"),
    }


def scripts(directory):
    short = {}
    for fields in rows(directory, "PropertyValueAliases.txt"):
        if fields[0] == "sc":
            short[fields[2]] = fields[1]
    names = sorted(set(short.values()))
    ids = {name: index for index, name in enumerate(names)}
    sets = [(ids["Zyyy"],), (ids["Zinh"],), (ids["Zzzz"],)]
    point_sets = [2] * (LAST + 1)

    def index(members):
        members = tuple(sorted(ids[m] for m in members))
        if members not in sets:
            sets.append(members)
        return sets.index(members)

    for codes, name in records(directory, "Scripts.txt"):
        lo, hi = code_points(codes)
        point_sets[lo:hi + 1] = [index([short[name]])] * (hi - lo + 1)
    for codes, members in records(directory, "ScriptExtensions.txt"):
        lo, hi = code_points(codes)
        point_sets[lo:hi + 1] = [index(members.split())] * (hi - lo + 1)
    starts, runs = [], []
    for point, value in enumerate(point_sets):
        if not runs or runs[-1] != value:
            starts.append(point)
            runs.append(value)
    if max(len(names), len(sets)) > 0xFFFF or len(names) > 0xFF:
        raise ValueError("Script tables require wider integers")
    return starts, runs, sets


def bounds(intervals):
    return [n for lo, hi in intervals for n in (lo, hi + 1)]


def rust_list(name, kind, values, hexadecimal=True):
    items = ", ".join(f"0x{v:x}" if hexadecimal else str(v) for v in values)
    return f"pub(super) const {name}: &[{kind}] = &[{items}];\n"


def ts_list(name, values):
    return f"export const {name}: readonly number[] = [{','.join(str(v) for v in values)}];\n"


def escape(text):
    return "".join(f"\\u{{{ord(c):x}}}" for c in text)


def camel(name):
    head, *tail = name.lower().split("_")
    return head + "".join(word.title() for word in tail)


def generate(directory):
    variations = {characters(s) for s, _ in records(directory, "emoji-variation-sequences.txt")}
    bases = "".join(sorted({s[0] for s in variations}))
    if variations != {c + v for c in bases for v in "\ufe0e\ufe0f"}:
        raise ValueError("Presentation selectors require separate tables")
    pairs = groups(directory)
    intervals = ranges(directory)
    tags = flags(directory)
    classes = joining(directory)
    starts, runs, sets = scripts(directory)
    rust = NOTICE + f'pub(super) const VARIANTS: &str = "{bases}";\n'
    rust += "pub(super) const JOINS: &[(&str, &str)] = &[\n"
    rust += "".join(f'    ("{a}", "{b}"),\n' for a, b in pairs) + "];\n"
    rust += "pub(super) const FLAGS: &[&str] = &[\n"
    rust += "".join(f'    "{escape(tag)}",\n' for tag in tags) + "];\n"
    for name, values in classes.items():
        rust += rust_list(name, "u32", bounds(values))
    rust += rust_list("SCRIPT_STARTS", "u32", starts)
    rust += rust_list("SCRIPT_RUNS", "u16", runs, hexadecimal=False)
    rust += "pub(super) const SCRIPT_SETS: &[&[u8]] = &[\n"
    rust += "".join(f"    &[{', '.join(str(s) for s in members)}],\n" for members in sets) + "];\n"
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
    ts += "export const flags: readonly string[] = [\n"
    ts += "".join(f"  '{escape(tag)}',\n" for tag in tags) + "];\n"
    for name, values in classes.items():
        ts += ts_list(camel(name), bounds(values))
    ts += ts_list("scriptStarts", starts)
    ts += ts_list("scriptRuns", runs)
    ts += "export const scriptSets: ReadonlyArray<readonly number[]> = [\n"
    ts += "".join(f"  [{','.join(str(s) for s in members)}],\n" for members in sets) + "];\n"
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
