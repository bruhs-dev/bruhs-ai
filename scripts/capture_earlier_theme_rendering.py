"""Record what the earlier theme loader rendered for themes in the earlier format.

The desktop's migration test (crates/bruhs-desktop/src/views/workspace/appearance/
migration_tests.rs) checks that a theme saved in the earlier format renders the
same colors after migration. Its expected values are the earlier loader's own
output, on purpose: the point is to keep users' saved themes looking as they did,
so the earlier behavior is the specification, even where it was odd.

This script builds the desktop at the last commit with the earlier loader, adds a
test there that loads each theme and writes the ramps and role colors it rendered,
and runs it. It never builds in or edits the current checkout.

    python3 scripts/capture_earlier_theme_rendering.py cases.json --out rendered.json
    python3 scripts/capture_earlier_theme_rendering.py cases.json --append
    python3 scripts/capture_earlier_theme_rendering.py --check

cases.json is a JSON array of {"label": ..., "file": <earlier theme file>}.
--append adds the cases and their rendering to the two fixture files.
--check renders every fixture file again and compares it with the fixture.
The first build takes a while; later runs reuse target/earlier-theme-loader.
"""

import argparse
import json
import os
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

EARLIER_LOADER_COMMIT = "3ec63e7d42cab230c888a9933d0263fe1ae43ae7"
APPEARANCE = Path("crates/bruhs-desktop/src/views/workspace/appearance")
FIXTURES = Path("crates/bruhs-desktop/tests/fixtures/themes")
FILES = FIXTURES / "legacy_files.json"
RENDERED = FIXTURES / "legacy_rendered.json"

CAPTURE_TEST = """
#[cfg(test)]
mod capture_what_the_earlier_loader_rendered {
    use super::{InstalledTheme, ThemeMode, Value};

    #[test]
    fn capture() {
        let Ok(input) = std::env::var("CAPTURE_IN") else {
            return;
        };
        let output = std::env::var("CAPTURE_OUT").unwrap();
        let cases: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(input).unwrap()).unwrap();
        let mut rendered = Vec::new();
        for case in cases {
            let theme = InstalledTheme::parse(&case["file"].to_string()).unwrap();
            let mut modes = serde_json::Map::new();
            for (mode, key) in [(ThemeMode::Light, "light"), (ThemeMode::Dark, "dark")] {
                if let Some(p) = theme.installed_palette(mode) {
                    modes.insert(
                        key.into(),
                        serde_json::json!({
                            "surface": p.palette.surface,
                            "text": p.palette.text,
                            "accent": p.palette.accent,
                            "roles": &*p.roles,
                        }),
                    );
                }
            }
            rendered.push(serde_json::json!({"label": case["label"], "rendered": modes}));
        }
        std::fs::write(output, serde_json::to_string_pretty(&rendered).unwrap()).unwrap();
    }
}
"""


def root():
    out = subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True,
                         capture_output=True, text=True)
    return Path(out.stdout.strip())


def earlier_tree(repo, work):
    source = work / "source"
    stamp = source / ".earlier-loader-commit"
    if stamp.exists() and stamp.read_text() == EARLIER_LOADER_COMMIT:
        return source
    source.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryFile() as archive:
        subprocess.run(["git", "-C", str(repo), "archive", EARLIER_LOADER_COMMIT],
                       check=True, stdout=archive)
        archive.seek(0)
        with tarfile.open(fileobj=archive) as tar:
            tar.extractall(source, filter="data")
    library = source / APPEARANCE / "library.rs"
    library.write_text(library.read_text() + CAPTURE_TEST)
    stamp.write_text(EARLIER_LOADER_COMMIT)
    return source


def render(repo, cases):
    work = repo / "target" / "earlier-theme-loader"
    source = earlier_tree(repo, work)
    with tempfile.TemporaryDirectory() as scratch:
        given, taken = Path(scratch, "cases.json"), Path(scratch, "rendered.json")
        given.write_text(json.dumps(cases))
        env = dict(os.environ, CAPTURE_IN=str(given), CAPTURE_OUT=str(taken),
                   CARGO_TARGET_DIR=str(work / "target"))
        subprocess.run(["cargo", "test", "-p", "bruhs-desktop", "--features", "gpui",
                        "--bin", "bruhs-desktop", "--",
                        "capture_what_the_earlier_loader_rendered"],
                       cwd=source, env=env, check=True)
        return json.loads(taken.read_text())


def append(path, entries):
    text = path.read_text()
    before = json.loads(text)
    head = text.rstrip()
    if not head.endswith("]"):
        raise ValueError(f"{path} is not a JSON array")
    added = ",\n".join(
        "\n".join("  " + line for line in json.dumps(entry, indent=2, ensure_ascii=False)
                  .splitlines())
        for entry in entries)
    out = head[:-1].rstrip() + ",\n" + added + "\n]\n"
    if json.loads(out) != before + entries:
        raise ValueError(f"appending to {path} changed what was there")
    path.write_text(out)


def same(expected, actual):
    for mode in ("light", "dark"):
        if expected.get(mode) != actual.get(mode):
            return False
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("cases", nargs="?", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--append", action="store_true")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    repo = root()
    if args.check:
        cases = json.loads((repo / FILES).read_text())
        expected = json.loads((repo / RENDERED).read_text())
        actual = render(repo, cases)
        differ = [e["label"] for e, a in zip(expected, actual) if not same(e["rendered"],
                                                                           a["rendered"])]
        if len(expected) != len(actual) or differ:
            print("differs: " + ", ".join(differ or ["count"]), file=sys.stderr)
            return 1
        print(f"{len(actual)} fixtures render as recorded")
        return 0
    if args.cases is None or args.append == bool(args.out):
        parser.error("give cases.json and one of --out or --append")
    cases = json.loads(args.cases.read_text())
    rendered = render(repo, cases)
    if args.out:
        args.out.write_text(json.dumps(rendered, indent=2, ensure_ascii=False) + "\n")
    else:
        append(repo / FILES, cases)
        append(repo / RENDERED, rendered)
    return 0


if __name__ == "__main__":
    sys.exit(main())
