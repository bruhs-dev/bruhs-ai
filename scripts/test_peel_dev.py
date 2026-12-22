import contextlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

import peel_appkit
import peel_dev as dev


class PeelDevTests(unittest.TestCase):
    def test_default_only_typechecks_the_view_library(self):
        self.assertEqual(
            dev.command(dev.options([])),
            ["cargo", "check", "--offline", "--locked", "-p", "bruhs-peel", "--lib"],
        )

    def test_library_and_portable_runtime_have_one_target_each(self):
        self.assertEqual(
            dev.command(dev.options(["-p", "bruhs-ui", "--test", "controls"]))[4:],
            ["-p", "bruhs-ui", "--lib", "--", "controls"],
        )
        self.assertEqual(
            dev.command(dev.options(["--runtime", "scroll"]))[4:],
            ["-p", "peel-ui", "--no-default-features", "--test", "runtime", "--", "scroll"],
        )

    def test_rejects_empty_or_option_filters_and_conflicting_targets(self):
        for args in (
            ["--test", " "],
            ["--runtime=--list"],
            ["-p", "bruhs-ui", "--runtime", "abc"],
            ["--runtime", "one", "--test", "two"],
        ):
            with self.subTest(args=args), contextlib.redirect_stderr(io.StringIO()), self.assertRaises(
                SystemExit
            ):
                dev.options(args)

    def test_test_exit_requires_a_match_and_success(self):
        for count, code, expected in [(0, 0, 1), (2, 0, 0), (1, 101, 101)]:

            def cargo(cmd, *, env, stdout):
                stdout.write(f"test result: ok. {count} passed; 0 failed;\n".encode())
                return subprocess.CompletedProcess(cmd, code)

            with patch.object(subprocess, "run", cargo), contextlib.redirect_stderr(
                io.StringIO()
            ), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(dev.execute(dev.options(["--test", "composer"]), {}), expected)

    def test_appkit_replays_only_the_selected_scene_in_a_separate_cache(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.chdir(directory), patch.object(
            sys, "platform", "darwin"
        ), contextlib.redirect_stdout(io.StringIO()), patch.object(
            subprocess, "run", return_value=Mock(returncode=0)
        ) as cargo:
            self.assertEqual(dev.run(dev.options(["--appkit", "queue"])), 0)
            root = Path.cwd() / "target/peel-dev"
            self.assertEqual(
                cargo.call_args.args[0], [sys.executable, "scripts/peel_appkit.py", "--scene", "queue"]
            )
            env = cargo.call_args.kwargs["env"]
            self.assertEqual(env["CARGO_TARGET_DIR"], str(root / "build"))
            self.assertEqual(env["BRUHS_SERVER_URL"], "http://127.0.0.1:0")
            self.assertEqual(env["BRUHS_CAPTURE_URL"], "http://127.0.0.1:0")
            self.assertEqual(env["CARGO_NET_OFFLINE"], "true")

    def test_signed_scene_uses_native_renderer_and_per_scene_capture_path(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(
            peel_appkit, "ROOT", Path(directory)
        ), contextlib.redirect_stdout(io.StringIO()):
            binary = Path(directory) / "appkit"
            binary.touch()
            result = json.dumps({"executable": str(binary), "target": {"name": "appkit"}})
            variants = {
                "calendar-conflict": ("local", "remote", "both"),
                "transcript": ("wide", "narrow", "wide-tail", "narrow-tail"),
                "composer-files": ("single", "multi", "many", "error"),
                "workspace": ("empty", "general", "project"),
            }
            for scene, marker in peel_appkit.SCENES.items():
                cases = variants.get(scene, (None,))
                calls = []

                def launch(cmd, **kwargs):
                    if cmd[0] == "open":
                        case = cases[len(calls)]
                        calls.append(cmd)
                        expected = f"{marker} {case}" if case else marker
                        Path(cmd[cmd.index("--stdout") + 1]).write_text(expected)
                        Path(cmd[cmd.index("--stderr") + 1]).write_text("")

                with patch.object(sys, "argv", ["peel_appkit.py", "--scene", scene]), patch.object(
                    subprocess, "check_output", return_value=result
                ), patch.object(subprocess, "run", launch):
                    peel_appkit.main()
                self.assertEqual(len(calls), len(cases), scene)
                folder = Path(directory) / "target/peel-dev" / scene
                for command, case in zip(calls, cases, strict=True):
                    with self.subTest(scene=scene, case=case):
                        self.assertIn("PEEL_RENDERER=native", command)
                        args = command[command.index("--args") + 1 :]
                        if scene in ("background-tasks", "steering", "launcher", "file-browser",):
                            self.assertIn("PEEL_CAPTURE_BACKGROUND=1", command)
                            self.assertIn("-g", command)
                            self.assertTrue(any(arg.startswith("HOME=") for arg in command))
                            self.assertTrue(any(arg.startswith("CFFIXED_USER_HOME=") for arg in command))
                        if scene == "reader":
                            self.assertEqual(args, ["--reader"])
                            self.assertIn(f"PEEL_REPLY_CAPTURE={folder}", command)
                        elif case:
                            self.assertEqual(args, ["--" + scene, str(folder), case])
                            self.assertIn("PEEL_CAPTURE_BACKGROUND=1", command)
                        else:
                            self.assertEqual(args, ["--" + scene, str(folder)])

    def test_library_write_rejects_a_shutdown_error_after_the_success_marker(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(
            peel_appkit, "ROOT", Path(directory)
        ), contextlib.redirect_stdout(io.StringIO()):
            binary = Path(directory) / "appkit"
            binary.touch()
            result = json.dumps({"executable": str(binary), "target": {"name": "appkit"}})

            def launch(cmd, **kwargs):
                if cmd[0] != "open":
                    return
                write = "--library-write" in cmd
                marker = "AppKit library write passed" if write else "AppKit library passed"
                Path(cmd[cmd.index("--stdout") + 1]).write_text(marker)
                error = "Could not save chat before closing: conflict" if write else ""
                Path(cmd[cmd.index("--stderr") + 1]).write_text(error)

            with patch.object(sys, "argv", ["peel_appkit.py", "--library"]), patch.object(
                subprocess, "check_output", return_value=result
            ), patch.object(subprocess, "run", launch), self.assertRaisesRegex(
                RuntimeError, "library-write failed to save on close"
            ):
                peel_appkit.main()

    def test_watch_includes_transitive_local_sources_and_ignores_unrelated_crates(self):
        def package(name, deps):
            return dict(
                name=name, manifest_path=f"{name}/Cargo.toml", dependencies=[dict(path=d) for d in deps]
            )

        data = dict(
            packages=[
                package("bruhs-peel", ["ui"]),
                package("ui", ["ui", "peel"]),
                package("peel", []),
                package("server", []),
            ]
        )
        with patch.object(subprocess, "check_output", return_value=json.dumps(data)):
            paths = dev.inputs(dev.options(["--test", "chat"]))
        self.assertIn(Path("peel/src"), paths)
        self.assertIn(Path("ui/assets"), paths)
        self.assertIn(Path("bruhs-peel/tests"), paths)
        self.assertNotIn(Path("bruhs-peel/examples"), paths)
        self.assertNotIn(Path("server/src"), paths)

    def test_watch_subscribes_before_first_build_and_recovers_after_failure(self):
        calls = []

        def events(*paths, **kwargs):
            calls.append("subscribed")
            yield set()
            yield set()
            yield {"a.rs", "b.rs"}
            yield set()

        def build(args):
            calls.append("build")
            return 1 if len(calls) == 2 else 0

        with patch.dict(sys.modules, watchfiles=Mock(watch=events)), patch.object(
            dev, "inputs", return_value=[]
        ), patch.object(dev, "run", build), contextlib.redirect_stdout(io.StringIO()):
            dev.watch(dev.options(["--watch"]))
        self.assertEqual(calls, ["subscribed", "build", "build"])
