import json
import os
from pathlib import Path
import plistlib
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from architecture import renderer_dependencies
from feature_tests import commands

ROOT = Path(__file__).resolve().parents[1]


class ClientDefaults(unittest.TestCase):
    def test_simulator_link_input_survives_worktree_removal(self):
        mobile = ROOT / "crates/bruhs-mobile"
        expected = (mobile / "ios/Simulator.entitlements").read_bytes()
        with tempfile.TemporaryDirectory() as build:
            binary = Path(build) / ("build.exe" if os.name == "nt" else "build")
            subprocess.run(["rustc", "--edition=2021", mobile / "build.rs", "-o", binary], check=True)
            with tempfile.TemporaryDirectory() as checkout:
                root = Path(checkout)
                (root / "ios").mkdir()
                (root / "ios/Simulator.entitlements").write_bytes(expected)
                output = subprocess.check_output([binary], cwd=root, text=True, env=dict(
                    os.environ, TARGET="aarch64-apple-ios-sim", OUT_DIR=build, CARGO_MANIFEST_DIR=checkout))
            args = [line.split("=", 1)[1] for line in output.splitlines()
                    if line.startswith("cargo:rustc-link-arg-bins=")]
            self.assertIn("__entitlements", args)
            linked = Path(args[-1])
            self.assertEqual(linked.parent, Path(build))
            self.assertEqual(linked.read_bytes(), expected)

    def test_normal_client_trees_use_peel_without_gpui(self):
        for client in ("bruhs-mobile", "bruhs-desktop", "bruhs-ui"):
            with self.subTest(client=client):
                tree = subprocess.check_output([
                    "cargo", "tree", "--locked", "--offline", "--target", "all", "-p", client,
                    "--edges", "normal,build,dev", "--prefix", "none", "--format", "{p}"
                ], text=True, cwd=ROOT)
                self.assertIn("peel-ui ", tree)
                self.assertEqual([], sorted(set(renderer_dependencies(tree))))

    def test_combined_graphs_reject_renderers_missing_from_individual_trees(self):
        names = ["bruhs-mobile", "bruhs-desktop"]
        packages = [dict(id=name, name=name, dependencies=[]) for name in names]

        def cargo(command, **kwargs):
            if command[1] == "metadata":
                return json.dumps(dict(packages=packages, workspace_members=names))
            self.assertIn("normal,build,dev", command)
            self.assertIn("all", command)
            if "--workspace" in command:
                return "gpui_macos v1\n"
            if all(name in command for name in names):
                return "gpui-windows v1\n"
            return "peel-ui v1\n"

        with patch.object(subprocess, "check_output", side_effect=cargo), self.assertRaises(SystemExit) as stop:
            runpy.run_path(str(ROOT / "scripts/architecture.py"), run_name="__main__")
        self.assertIn("gpui_macos", str(stop.exception))
        self.assertIn("gpui-windows", str(stop.exception))

    def test_companion_scene_and_default_actions(self):
        info = plistlib.loads((ROOT / "crates/bruhs-mobile/ios/Info.plist").read_bytes())
        scene = info["UIApplicationSceneManifest"]["UISceneConfigurations"]
        self.assertEqual("PeelSceneDelegate", scene["UIWindowSceneSessionRoleApplication"][0]["UISceneDelegateClassName"])
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--no-deps", "--locked", "--offline", "--format-version=1"], cwd=ROOT))
        plan = commands(metadata, {"bruhs-mobile", "bruhs-desktop", "bruhs-ui"})
        for variant, feature in [("bruhs-mobile-reader", "peel-reader"), ("bruhs-mobile-gpui", "gpui"),
                                 ("bruhs-desktop-gpui", "gpui"), ("bruhs-ui-gpui", "gpui")]:
            command = plan["test-" + variant]
            self.assertIn("--no-default-features", command)
            self.assertEqual(feature, command[command.index("--features") + 1])
        for name, mode in [("bruhs-mobile", "peel-actions"), ("bruhs-desktop", "peel-client")]:
            pkg = next(p for p in metadata["packages"] if p["name"] == name)
            self.assertEqual(pkg["default_run"], name)
            self.assertIn(mode, pkg["features"]["default"])
            self.assertIn("gpui", pkg["features"])
