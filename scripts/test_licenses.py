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

    def test_native_icon_notices(self):
        root = Path(__file__).resolve().parents[1]
        with ZipFile(root / "crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip") as archive:
            catalog = json.loads(archive.read("notices.json"))
        mobile = (root / "scripts/mobile-ios.sh").read_text()
        for name, version, license_id, path in [
            ("Primer Octicons", "19.21.1", "MIT", "packaging/licenses/octicons-LICENSE"),
            ("Simple Icons", "13.0.0", "CC0-1.0", "crates/bruhs-models/assets/app-logos/LICENSE"),
        ]:
            with self.subTest(name=name):
                entries = [e for e in catalog["entries"] if e["name"] == name]
                self.assertEqual(len(entries), 1)
                entry, = entries
                self.assertEqual(entry["bundle"], "Assets")
                self.assertEqual(entry["version"], version)
                notice, = entry["notices"]
                self.assertEqual(notice["license"], license_id)
                self.assertEqual(catalog["texts"][notice["text"]], (root / path).read_text())
                self.assertIn(path, mobile)

    def test_adapted_source_notice(self):
        # BNLE-123: keep T3 Code's MIT notice in every bundle while adapted parts ship.
        root = Path(__file__).resolve().parents[1]
        with ZipFile(root / "crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip") as archive:
            catalog = json.loads(archive.read("notices.json"))
        entry, = (e for e in catalog["entries"] if e["name"] == "T3 Code")
        self.assertEqual(entry["bundle"], "Source")
        self.assertIn("pingdotgg/t3code", entry["source"])
        notice, = entry["notices"]
        self.assertEqual(notice["license"], "MIT")
        path = "packaging/licenses/t3code-LICENSE"
        text = catalog["texts"][notice["text"]]
        self.assertIn("Copyright (c) 2026 T3 Tools Inc.", text)
        self.assertEqual(text, (root / path).read_text())
        self.assertIn(path, (root / "scripts/mobile-ios.sh").read_text())

    def test_inbox_calendar_notice(self):
        root = Path(__file__).resolve().parents[1]
        with ZipFile(root / "crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip") as archive:
            catalog = json.loads(archive.read("notices.json"))
        assets = {e["name"]: e for e in catalog["entries"] if e["bundle"] == "Assets"}
        self.assertIn("Fluent UI System Icons", assets)
        entry = assets["Fluent UI System Icons"]
        self.assertIn("microsoft/fluentui-system-icons", entry["source"])
        notice, = entry["notices"]
        self.assertEqual(notice["license"], "MIT")
        text = catalog["texts"][notice["text"]]
        self.assertIn("Copyright (c) 2020 Microsoft Corporation", text)
        self.assertEqual(text, (root / "packaging/licenses/fluentui-system-icons-LICENSE").read_text())

    def test_release_targets_are_included(self):
        root = Path(__file__).resolve().parents[1]
        with (root / "packaging/licenses/about.toml").open("rb") as handle:
            targets = set(tomllib.load(handle)["targets"])
        self.assertLessEqual({
            "aarch64-apple-darwin", "x86_64-apple-darwin",
            "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc",
        }, targets)
