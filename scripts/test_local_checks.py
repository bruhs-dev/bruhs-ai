import contextlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import gate_evidence as gate
import local_checks as checks


class SelectionTests(unittest.TestCase):
    def setUp(self):
        def member(name, deps):
            return {"name": name, "id": name, "manifest_path": f"/repo/crates/{name}/Cargo.toml",
                    "dependencies": [{"path": f"/repo/crates/{d}", "rename": "alias"} for d in deps]}
        self.meta = {"workspace_root": "/repo", "workspace_members": ["model", "core", "api", "other"],
                     "packages": [member("api", ["core"]), member("core", ["model"]),
                                  member("model", []), member("other", [])]}

    def test_expands_transitive_dependents_and_reports_outside_paths(self):
        paths = ["crates/model/src/new.rs", "site/new.ts"]
        self.assertEqual(checks.select(self.meta, paths, [], False), (["model"], ["site/new.ts"]))
        self.assertEqual(checks.select(self.meta, paths, [], True),
                         (["api", "core", "model"], ["site/new.ts"]))
        self.assertEqual(checks.select(self.meta, [], ["core"], True), (["api", "core"], []))

    def test_shared_inputs_and_removed_packages_select_every_member(self):
        for path in ["Cargo.lock", "third_party/demo/src/lib.rs", "crates/deleted/Cargo.toml"]:
            self.assertEqual(checks.select(self.meta, [path], [], False)[0],
                             sorted(self.meta["workspace_members"]))

    def test_missing_packages_are_errors(self):
        for paths, names in [(["site/file"], []), ([], ["missing"])]:
            with self.assertRaises(ValueError):
                checks.select(self.meta, paths, names, False)


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.enterContext(contextlib.chdir(temp.name))
        self.enterContext(patch.object(gate, "toolchain", return_value={"rustc": "pinned"}))
        self.git("init", "-q")
        Path(".gitignore").write_text("target/\n")
        self.source = Path("a b")
        self.source.write_text("original")
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")
        self.directory = gate.GATE / "run.test"
        self.directory.mkdir(parents=True)

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=fixture", "-c", "user.email=t@example.test",
                        "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args], check=True)

    def prepare(self, mode="full"):
        gate.begin(self.directory, mode)
        steps = gate.COMMON + (gate.EXTRA if mode == "full" else [])
        (self.directory / "steps").write_text("".join(f"{name} 0 1\n" for name in steps))
        (self.directory / "test.log").write_text("test result: ok. 3 passed; 0 failed; 0 ignored\n")
        (self.directory / "mobile-targets.log").write_text("Skipping Android target check (fixture).\n")

    def test_rejects_stale_dirty_and_interrupted_runs(self):
        self.prepare()
        gate.finish(self.directory)
        gate.verify_release()
        self.source.write_text("edited")
        with self.assertRaises(ValueError):
            gate.verify_release()
        self.git("commit", "-qam", "changed")
        with self.assertRaises(ValueError):
            gate.verify_release()
        self.prepare()
        gate.finish(self.directory)
        gate.verify_release()
        other = gate.GATE / "run.next"
        other.mkdir()
        gate.begin(other, "full")
        with self.assertRaises((KeyError, ValueError)):
            gate.verify_release()

    def test_quick_never_authorizes_a_release(self):
        self.prepare("quick")
        gate.finish(self.directory)
        with self.assertRaises(FileNotFoundError):
            gate.verify_release()

    def test_failed_missing_and_empty_test_runs_fail_closed(self):
        for file, value in [("test.log", "test result: ok. 0 passed; 0 failed; 2 ignored\n"),
                            ("steps", "fmt 0 0\n"), ("steps", "fmt 1 0\n")]:
            self.prepare()
            (self.directory / file).write_text(value)
            with self.assertRaises(ValueError):
                gate.finish(self.directory)
            with self.assertRaises(ValueError):
                gate.verify_release()

    def test_staged_unstaged_and_untracked_changes_are_bound_to_their_bytes(self):
        self.source.write_text("staged")
        self.git("add", "a b")
        self.source.write_text("first")
        new = Path("extra.rs")
        new.write_text("one")
        self.assertEqual(checks.changed_paths("HEAD"), {"a b", "extra.rs"})
        first = checks.workspace()
        self.source.write_text("other")
        self.assertNotEqual(first, checks.workspace())
        self.prepare()
        new.write_text("two")
        with self.assertRaises(ValueError):
            gate.finish(self.directory)
        self.prepare()
        gate.finish(self.directory)
        with self.assertRaises(ValueError):
            gate.verify_release()

    def test_only_the_outer_summary_counts_for_each_cargo_target(self):
        log = self.directory / "test.log"
        log.write_text(
            "     Running unittests src/lib.rs (target/debug/deps/lib)\n"
            "test result: ok. 1 passed; 0 failed; 20 filtered out\n"
            "test result: ok. 21 passed; 0 failed; 0 filtered out\n"
            "     Running tests/sample.rs (target/debug/deps/sample)\n"
            "test result: ok. 1 passed; 0 failed; 0 filtered out\n"
            "test result: ok. 1 passed; 0 failed; 0 filtered out\n"
            "   Doc-tests sample\n"
            "test result: ok. 2 passed; 0 failed; 0 filtered out\n"
        )
        self.assertEqual(checks.passed_tests(log), 24)
        log.write_text("test result: ok. 1 passed;\ntest result: FAILED. 0 passed; 1 failed;\n")
        self.assertEqual(checks.passed_tests(log), 0)

    def test_manifest_tracks_step_order_and_optional_skips(self):
        self.prepare()
        gate.finish(self.directory)
        report = json.loads((self.directory / "report.json").read_text())
        self.assertEqual(report["tests_passed"], 3)
        self.assertEqual(report["optional_skips"], ["Skipping Android target check (fixture)."])
        script = Path(__file__).with_name("gate.sh").read_text()
        self.assertEqual([line.split()[1] for line in script.splitlines() if line.lstrip().startswith("step ")],
                         gate.COMMON + gate.EXTRA)


class FocusedCommandTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = root = Path(temp.name)
        self.env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"),
                        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        (root / ".gitignore").write_text("target/\n")
        (root / "Cargo.toml").write_text(
            '[package]\nname="fixture"\nversion="1.0.0"\nedition="2021"\n'
            '[features]\ndefault=["native"]\nnative=[]\nreader=[]\n')
        (root / "src").mkdir()
        (root / "src/lib.rs").write_text("#[test]\nfn real_case() {}\n")
        (root / "src/main.rs").write_text("fn main() {}\n#[test]\nfn binary_case() {}\n")
        (root / "tests").mkdir()
        (root / "tests/runtime.rs").write_text(
            '#[cfg(all(feature = "reader", not(feature = "native")))]\n#[test]\nfn real_case() {}\n')
        for command in [["git", "init", "-q"], ["cargo", "generate-lockfile", "--offline"],
                        ["git", "add", "."], ["git", "-c", "user.name=test", "-c",
                         "user.email=test@example.test", "commit", "-qm", "fixture"]]:
            subprocess.run(command, cwd=root, env=self.env, check=True)

    def invoke(self, *args, expected=0):
        run = subprocess.run([sys.executable, checks.__file__, "--json", *args], env=self.env,
                             cwd=self.root, text=True, capture_output=True)
        self.assertEqual(run.returncode, expected, run.stdout + run.stderr)
        return json.loads(run.stdout)

    def test_cargo_success_with_zero_matching_tests_is_a_failure(self):
        # Use real libtest output. A typo in a filter still exits zero in Cargo.
        for extra in ([], ["--fast", "--lib"]):
            for name, expected, count in [("typo", 1, 0), ("real_case", 0, 1)]:
                result = self.invoke("-p", "fixture", "--test", name, *extra, expected=expected)
                self.assertIn("test", result["steps"], result)
                step = result["steps"]["test"]
                self.assertEqual(step["exit"], 0)
                self.assertEqual(step["passed"], count)
                if not extra:
                    self.assertEqual(list(result["steps"]), ["architecture", "fmt", "rust-comments", "clippy", "test"])

    def test_regular_checks_stop_at_new_implementation_comments(self):
        (self.root / "tests/new.rs").write_text("// TODO add case\n")
        result = self.invoke("-p", "fixture", expected=1)
        step = result["steps"]["rust-comments"]
        self.assertEqual(step["exit"], 1)
        self.assertIn("tests/new.rs:1:", (self.root / step["log"]).read_text())
        self.assertNotIn("clippy", result["steps"])

    def test_fast_builds_only_the_selected_target_with_requested_features(self):
        # Neither --all-targets Clippy nor a package-wide cargo test can pass this fixture.
        (self.root / "tests/unrelated.rs").write_text('compile_error!("wrong target");\n')
        args = ["--fast", "-p", "fixture", "--no-default-features", "--features", "reader",
                "--integration", "runtime", "--test", "real_case"]
        plan = self.invoke(*args, "--plan")
        self.assertEqual(plan["status"], "plan")
        self.assertEqual(plan["steps"], {})
        self.assertEqual(plan["commands"], {"test": [
            "cargo", "test", "--offline", "--locked", "-p", "fixture", "--no-default-features",
            "--features", "reader", "--test", "runtime", "--no-fail-fast", "--", "real_case"]})
        result = self.invoke(*args)
        self.assertEqual(result["mode"], "fast")
        self.assertEqual(result["skipped"], ["architecture", "fmt", "rust-comments", "clippy"])
        self.assertEqual(result["commands"], plan["commands"])
        self.assertEqual(list(result["steps"]), ["test"])
        self.assertEqual(result["steps"]["test"]["passed"], 1)
        self.assertEqual(result, json.loads((self.root / result["report"]).read_text()))

    def test_fast_rejects_ambiguous_scope_and_options_that_would_change_focused_checks(self):
        base = ["--fast", "-p", "fixture", "--test", "real_case"]
        for args in (["--fast"], ["--fast", "-p", "fixture"], ["--fast", "--test", "real_case"],
                     [*base, "--affected"], [*base, "--changed"], [*base, "-p", "fixture"],
                     [*base, "--integration", "*"], [*base, "--features=--all-features"],
                     ["-p", "fixture", "--lib"], ["-p", "fixture", "--no-default-features"]):
            with self.subTest(args=args):
                self.assertIn("error", self.invoke(*args, "--plan", expected=1))
        self.assertFalse((self.root / "target").exists())

    def test_fast_fails_on_test_failure_or_changed_source(self):
        args = ["--fast", "-p", "fixture", "--lib", "--test", "real_case"]
        source = self.root / "src/lib.rs"
        source.write_text('#[test]\nfn real_case() { panic!("failed"); }\n')
        result = self.invoke(*args, expected=1)
        self.assertNotEqual(result["steps"]["test"]["exit"], 0)
        source.write_text('#[test]\nfn real_case() { std::fs::write("changed", "edit").unwrap(); }\n')
        result = self.invoke(*args, expected=1)
        self.assertEqual(result["steps"]["test"]["passed"], 1)
        self.assertIn("Workspace changed", result["error"])

    def test_history_runs_the_requested_binary_and_labels_fast_evidence(self):
        run = subprocess.run([sys.executable, str(Path(checks.__file__).with_name("engineering.py")),
                              "check", "--fast", "-p", "fixture", "--bin", "fixture", "--test", "binary_case"],
                             cwd=self.root, env=self.env, text=True, capture_output=True)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        report = json.loads((self.root / run.stdout.splitlines()[0]).read_text())
        self.assertIn("Fast test only", report["summary"])
        self.assertIn("1 test passed (cargo test took", report["summary"])
        self.assertEqual(report["checks"]["steps"]["test"]["passed"], 1)
        self.assertIn("--bin", report["checks"]["commands"]["test"])
