import argparse
import contextlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import check_coordinator as coordinator
import engineering_history as history
import feature_tests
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


class FeatureTests(unittest.TestCase):
    def test_changed_dependency_selects_alternative_clients_and_skips_disabled_targets(self):
        root = Path("/repo")
        members = []
        for name in ("bruhs-mobile-client", "bruhs-mobile", "other"):
            members.append(dict(name=name, id=name, features={}, targets=[], dependencies=[],
                                manifest_path=str(root / name / "Cargo.toml")))
        mobile = members[1]
        mobile["dependencies"] = [{"path": str(root / "bruhs-mobile-client"), "optional": True}]
        mobile["features"] = {"default": ["native"], "native": ["gpui"], "gpui": [],
                              "peel-reader": [], "peel-actions": ["peel-reader"]}
        mobile["targets"] = [
            {"name": "phone", "kind": ["bin"], "test": True, "required-features": ["gpui"]},
            {"name": "perf", "kind": ["bin"], "test": False, "required-features": ["profiling"]},
            {"name": "bruhs-mobile-peel", "kind": ["bin"], "test": True, "required-features": ["peel-reader"]},
        ]
        meta = dict(workspace_root=str(root), packages=members, workspace_members=[p["id"] for p in members])
        packages, _ = checks.select(meta, ["bruhs-mobile-client/src/delivery.rs"], [], True)
        plan = feature_tests.commands(meta, packages)
        self.assertEqual(list(plan), ["test-bruhs-mobile-peel", "test-bruhs-mobile-peel-actions"])
        for command, feature in zip(plan.values(), ("peel-reader", "peel-actions")):
            self.assertEqual(command[command.index("--features") + 1], feature)
            self.assertIn("--no-default-features", command)
            self.assertIn("--offline", command)
        self.assertEqual(feature_tests.commands(meta, ["other"]), {})
        args = argparse.Namespace(base=None, package=[], affected=False, test=None, test_flags=[],
                                  fast=False, plan=True, snapshot=False, isolated=False, time_links=False)
        with (patch.object(checks, "workspace", return_value={}),
              patch.object(checks, "changed_paths", return_value={"bruhs-mobile-client/src/delivery.rs"}),
              patch.object(subprocess, "check_output", return_value=json.dumps(meta))):
            changed = checks.run(args)
            self.assertEqual(changed["packages"], ["bruhs-mobile-client"])
            self.assertLessEqual(plan.keys(), changed["commands"].keys())
            args.affected = True
            self.assertEqual(checks.run(args)["packages"], ["bruhs-mobile", "bruhs-mobile-client"])


class CoordinationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.enterContext(contextlib.chdir(temp.name))

    def test_busy_default_routes_fast_request_to_bounded_cache_and_warns_on_overlap(self):
        paths = {"src/input.rs", "src/main.rs"}
        self.enterContext(patch("check_coordinator.shutil.disk_usage",
                                return_value=argparse.Namespace(free=100 * coordinator.GIB)))
        regular = dict(mode="focused", isolated=False)
        with coordinator.coordinate(regular, {}, paths):
            fast = dict(mode="fast", isolated=False)
            with coordinator.coordinate(fast, {}, {"src/input.rs"}) as (_, result):
                self.assertTrue(result["isolated"])
                self.assertEqual(result["coordination"]["overlapping_paths"], ["src/input.rs"])
        self.assertFalse(list(coordinator.ROOT.glob("checks-*.json")))
        cache = coordinator.SPARE
        cache.mkdir()
        (cache / "artifact").write_bytes(b"foo")
        self.assertFalse(coordinator.enforce_budget(cache, 3))
        self.assertTrue(coordinator.enforce_budget(cache, 2))
        self.assertFalse(cache.exists())

    def test_abandoned_lease_and_different_environments_do_not_share_results(self):
        root = coordinator.ROOT
        root.mkdir(parents=True)
        stale = Path("target/checks-old")
        stale.mkdir()
        (root / "checks-old.json").write_text("interrupted")
        request = dict(mode="focused", isolated=False)
        with coordinator.coordinate(request.copy(), {"RUSTFLAGS": "one"}, set()) as (first, _):
            self.assertFalse((root / "checks-old.json").exists())
            with coordinator.coordinate(request.copy(), {"RUSTFLAGS": "two"}, set()) as (second, _):
                self.assertIsNotNone(second)
                self.assertNotEqual(first, second)

    def test_snapshot_replans_before_retrying(self):
        passed = {"status": "passed"}
        with patch.object(checks, "run_once", side_effect=[{"replan": True}, passed]) as run:
            self.assertEqual(checks.run(None), passed)
            self.assertEqual(run.call_count, 2)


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

    def test_gate_records_noisy_and_skipped_performance_workloads(self):
        self.prepare()
        (self.directory / "perf-models.log").write_text("target/engineering/report.json\nnoisy hotpaths\n")
        (self.directory / "perf-peel.log").write_text("skipped Peel unavailable\n")
        gate.finish(self.directory)
        report = json.loads((self.directory / "report.json").read_text())
        self.assertIn("perf-models noisy hotpaths", report["optional_skips"])
        self.assertIn("perf-peel skipped Peel unavailable", report["optional_skips"])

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

    def test_replay_cannot_replace_a_failed_gate(self):
        self.prepare()
        steps = self.directory / "steps"
        steps.write_text(steps.read_text().replace("test 0 1\n", "test 101 1\n", 1))
        log = self.directory / "test.log"
        log.write_text("     Running unittests src/lib.rs (target/debug/deps/sample-0123456789abcdef)\n"
                       "running 2 tests\ntest other ... ok\ntest case ... FAILED\n"
                       "test result: FAILED. 1 passed; 1 failed; 0 ignored;\n")
        with self.assertRaises(ValueError):
            gate.finish(self.directory)
        failed = next(history.previous("gate"))
        self.assertEqual(failed["status"], "failed")
        self.assertIn("repeat --workspace --test case --isolated", failed["summary"])
        self.assertEqual(Path(failed["first_failure"]).read_bytes(), log.read_bytes())
        folder, replay = history.begin("repeat")
        history.record(folder, replay, "passed", "isolated run")
        with self.assertRaises(ValueError):
            gate.verify_release()
        self.assertEqual(json.loads((self.directory / "report.json").read_text())["status"], "failed")

    def test_feature_gate_retains_exact_failure_and_detects_mixed_results(self):
        command = ["cargo", "test", "--locked", "-p", "sample", "--no-default-features",
                   "--bin", "sample", "--features", "gpui", "--no-fail-fast"]
        for failure in (True, False):
            self.prepare()
            steps = self.directory / "steps"
            if failure:
                steps.write_text(steps.read_text().replace("feature-tests 0", "feature-tests 1"))
            log = self.directory / "variant-0.log"
            log.write_text("     Running unittests src/main.rs (target/debug/deps/sample-0123456789abcdef)\n"
                           "running 1 test\n" + ("test visual ... FAILED\n"
                           "test result: FAILED. 0 passed; 1 failed; 0 ignored;\n" if failure else
                           "test visual ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored;\n"))
            (self.directory / "variants.json").write_text(json.dumps([[command, 101 if failure else 0]]))
            (self.directory / "feature-tests.log").write_bytes(log.read_bytes())
            if failure:
                with self.assertRaises(ValueError):
                    gate.finish(self.directory)
                failed = next(history.previous("gate"))
                self.assertIn("--features gpui --bin sample --test visual", failed["summary"])
                self.assertEqual(Path(failed["first_failure"]).read_bytes(), log.read_bytes())
            else:
                gate.finish(self.directory)
                entry = next(history.previous("gate"))
                self.assertIn("visual · flaky", entry["summary"])
                self.assertEqual(entry["status"], "passed")

    def test_interrupted_retry_keeps_failed_and_unfinished_steps(self):
        self.prepare()
        path = self.directory / "report.json"
        report = json.loads(path.read_text())
        steps = self.directory / "steps"
        steps.write_text("architecture 0 1\nhakari 1 1\nfmt 0 2\n")
        self.assertEqual(gate.retry_steps(self.directory, report),
                         ["hakari", *gate.COMMON[3:], *gate.EXTRA])
        steps.write_text("fmt 0 1\n")
        with self.assertRaisesRegex(ValueError, "order"):
            gate.retry_steps(self.directory, report)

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
        (self.directory / "feature-tests.log").write_text(
            "     Running unittests src/reader.rs\ntest result: ok. 2 passed;\n"
            "     Running unittests src/actions.rs\ntest result: ok. 4 passed;\n")
        gate.finish(self.directory)
        report = json.loads((self.directory / "report.json").read_text())
        self.assertEqual(report["feature_tests_passed"], 6)
        self.assertEqual(report["tests_passed"], 9)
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

    def launch_blocking_check(self, *flags):
        (self.root / "src/lib.rs").write_text('''#[test]
fn wait_for_release() {
    let root = std::path::PathBuf::from(std::env::var_os("CONTROL").unwrap());
    std::fs::OpenOptions::new().write(true).create_new(true).open(root.join("started")).unwrap();
    for _ in 0..600 {
        if root.join("release").exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("timed out");
}
''')
        self.env["CONTROL"] = str(self.root / "target")
        args = ["--fast", "-p", "fixture", "--lib", "--test", "wait_for_release", *flags]
        command = [sys.executable, checks.__file__, "--json", *args]
        proc = subprocess.Popen(command, cwd=self.root, env=self.env, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        self.addCleanup(self.stop_child, proc)
        self.wait_for_path("target/started", proc)
        return proc, command

    def stop_child(self, proc):
        (self.root / "target/release").touch()
        proc.communicate(timeout=40)

    def wait_for_path(self, name, proc):
        for _ in range(600):
            if (self.root / name).exists():
                return
            if proc.poll() is not None:
                self.fail(str(proc.communicate()))
            time.sleep(0.05)
        self.fail(f"Timed out waiting for {name}")

    def test_identical_requests_share_only_a_live_run(self):
        owner, command = self.launch_blocking_check()
        second = subprocess.Popen(command, cwd=self.root, env=self.env, text=True,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.addCleanup(self.stop_child, second)
        for _ in range(200):
            if list(self.root.glob("target/checks-*/joined-*")) or second.poll() is not None:
                break
            time.sleep(0.03)
        (self.root / "target/release").touch()
        first, other = (json.loads(p.communicate(timeout=40)[0]) for p in (owner, second))
        self.assertEqual(first["status"], "passed", first)
        self.assertEqual(other["status"], "passed", other)
        self.assertEqual(first["report"], other["report"])
        self.assertTrue(other["coordination"]["joined"])
        rerun = self.invoke(*command[3:], expected=1)
        self.assertNotEqual(first["report"], rerun["report"])

    def test_snapshot_holds_pending_inputs_and_marks_later_live_changes(self):
        (self.root / "src/lib.rs").write_text("fn staged() {}")
        subprocess.run(["git", "add", "src/lib.rs"], cwd=self.root, env=self.env, check=True)
        (self.root / "src/main.rs").unlink()
        (self.root / "tests/unstaged.rs").write_text("fn sample() {}")
        proc, _ = self.launch_blocking_check("--snapshot")
        (self.root / "src/lib.rs").write_text("invalid Rust")
        (self.root / "target/release").touch()
        out, diagnostics = proc.communicate(timeout=40)
        result = json.loads(out)
        self.assertEqual(result["status"], "passed", diagnostics + out)
        self.assertTrue(result["checkout_changed"])
        self.assertTrue(result["snapshot"])
        self.assertEqual((self.root / "src/lib.rs").read_text(), "invalid Rust")

    def install_reader(self, body=""):
        with (self.root / "Cargo.toml").open("a") as manifest:
            manifest.write('[[bin]]\nname="phone"\npath="src/phone.rs"\nrequired-features=["reader"]\n')
        (self.root / "src/phone.rs").write_text(
            'fn main() {}\n#[test]\nfn phone_case() {\n' + body + '}\n')

    def test_required_feature_target_runs_with_defaults_off_and_filter_across_variants(self):
        self.install_reader('    assert!(!std::hint::black_box(cfg!(feature = "native")));\n')
        result = self.invoke("-p", "fixture", "--test", "phone_case")
        self.assertEqual(result["steps"]["test"]["passed"], 0)
        self.assertEqual(result["steps"]["test-phone"]["passed"], 1)
        self.assertEqual(result["tests_passed"], 1)
        self.assertIn("--no-default-features", result["commands"]["test-phone"])
        self.assertIn("reader", result["commands"]["test-phone"])
        self.assertIn("No passing", self.invoke("-p", "fixture", "--test", "missing", expected=1)["error"])

    @unittest.skipIf(os.name == "nt", "Unix cc measurement")
    def test_separates_build_and_test_and_observes_real_link(self):
        report = self.invoke("--fast", "-p", "fixture", "--lib", "--test", "real_case", "--time-links")
        step = report["steps"]["test"]
        self.assertGreater(step["cc_links"], 0)
        self.assertGreaterEqual(step["build_seconds"], step["cc_link_seconds"])
        self.assertAlmostEqual(step["build_seconds"] + step["test_seconds"], step["seconds"], delta=0.002)

    def test_nondefault_failure_cannot_hide_behind_a_passing_default(self):
        self.install_reader('    panic!("only fails in phone");\n')
        result = self.invoke("-p", "fixture", expected=1)
        self.assertEqual(result["steps"]["test"]["exit"], 0)
        self.assertNotEqual(result["steps"]["test-phone"]["exit"], 0)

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

    def test_failed_feature_check_and_isolated_repeat_share_only_the_matching_test(self):
        cli = str(Path(checks.__file__).with_name("engineering.py"))
        source = self.root / "tests/runtime.rs"
        source.write_text(source.read_text().replace("{}", '{ assert!(!std::path::Path::new("target/busy").exists()); }'))
        (self.root / "target").mkdir(exist_ok=True)
        (self.root / "target/busy").touch()

        def invoke(action, *flags):
            run = subprocess.run([sys.executable, cli, action, "-p", "fixture", "--test", "real_case", *flags],
                                 cwd=self.root, env=self.env, capture_output=True, text=True)
            self.assertEqual(run.returncode, 1, run.stdout + run.stderr)
            return json.loads((self.root / run.stdout.splitlines()[0]).read_text())

        selected = ["--no-default-features", "--features", "reader", "--integration", "runtime"]
        failure = invoke("check", "--fast", *selected)
        self.assertEqual(failure["status"], "failed")
        self.assertIn("--integration runtime", failure["failures"][0]["reproduce"])
        self.assertIn("target/busy", (self.root / failure["first_failure"]).read_text())
        replay = invoke("repeat", "--runs", "2", "--isolated", *selected)
        self.assertEqual(replay["status"], "flaky")
        self.assertEqual(replay["failures"][0]["failed"], 1)
        self.assertEqual(replay["failures"][0]["passed"], 2)
