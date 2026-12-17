"""Check source-build Settings notices after Cargo dependency updates."""

import json
from pathlib import Path
import tomllib
import unittest
from zipfile import ZipFile


class EmbeddedNoticesTests(unittest.TestCase):
    def test_rust_notice_versions_are_locked(self):
        root = Path(__file__).resolve().parents[1]
        with (root / "Cargo.lock").open("rb") as handle:
            locked = {(p["name"], p["version"]) for p in tomllib.load(handle)["package"]}
        with ZipFile(root / "crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip") as archive:
            catalog = json.loads(archive.read("notices.json"))
        notices = {(e["name"], e["version"]) for e in catalog["entries"] if e["bundle"] == "Rust"}
        self.assertTrue(notices)
        self.assertFalse(notices - locked, f"Refresh with scripts/third-party-licenses.sh. Stale entries {sorted(notices - locked)}")
        # All three release packages ship this same catalog. Checking versions
        # alone cannot catch generating it only for the maintainer's host.
        platforms = {"gpui_linux", "gpui_macos", "gpui_windows"}
        self.assertFalse(platforms - {name for name, _ in notices})

    def test_prompt_unicode_notice(self):
        root = Path(__file__).resolve().parents[1]
        with ZipFile(root / "crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip") as archive:
            catalog = json.loads(archive.read("notices.json"))
        entry, = (e for e in catalog["entries"] if e["name"] == "Unicode Character Database and Emoji")
        self.assertEqual(entry["version"], "17.0.0")
        notice, = entry["notices"]
        self.assertEqual(notice["license"], "Unicode-3.0")
        self.assertEqual(catalog["texts"][notice["text"]], (root / "third_party/unicode/LICENSE").read_text())

    def test_release_targets_are_included(self):
        root = Path(__file__).resolve().parents[1]
        with (root / "packaging/licenses/about.toml").open("rb") as handle:
            targets = set(tomllib.load(handle)["targets"])
        self.assertLessEqual({
            "aarch64-apple-darwin", "x86_64-apple-darwin",
            "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc",
        }, targets)
