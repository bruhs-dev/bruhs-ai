import contextlib
from pathlib import Path
import subprocess
import tempfile
import unittest

from architecture import renderer_dependencies, violations
from changed_coverage import added_lines, changes, summarize
from rust_regressions import CASES, inject, outcome, split_source


class ArchitectureTests(unittest.TestCase):
    def test_ui_can_resolve_local_dates_without_opening_other_foundation_edges(self):
        def package(name, *deps):
            return dict(name=name, id=name, dependencies=[dict(name=d) for d in deps],
                        manifest_path=f"{name}/Cargo.toml")

        packages = [
            package("bruhs-ui", "bruhs-time", "bruhs-os"),
            package("peel-ui", "bruhs-time"),
            package("bruhs-time"),
            package("bruhs-os"),
        ]
        errors = list(violations(dict(packages=packages, workspace_members=[p["id"] for p in packages])))
        self.assertEqual([e.split(":")[0] for e in errors],
                         ["bruhs-ui -> bruhs-os", "peel-ui -> bruhs-time"])

    def test_desktop_peel_edges_must_be_optional(self):
        packages = [
            dict(name="bruhs-desktop", id="desktop", manifest_path="desktop/Cargo.toml",
                 dependencies=[dict(name="peel-ui", optional=True),
                               dict(name="bruhs-peel", optional=False)]),
            dict(name="bruhs-peel", id="views", dependencies=[]),
            dict(name="peel-ui", id="framework", dependencies=[]),
        ]
        errors = list(violations(dict(packages=packages, workspace_members=[p["id"] for p in packages])))
        self.assertEqual([e.split(":")[0] for e in errors], ["bruhs-desktop -> bruhs-peel"])

    def test_trial_checks_transitive_renderers_including_platform_backends(self):
        tree = "bruhs-ui v0.1.0\npeel-ui v0.1.0\ngpui v0.2.2\ngpui_ios v0.2.2 (*)\n"
        self.assertEqual(list(renderer_dependencies(tree)), ["gpui", "gpui_ios"])

    def test_peel_is_independent_and_trial_can_use_portable_toolkit(self):
        def package(name, *deps):
            return dict(name=name, id=name, dependencies=deps, manifest_path=f"{name}/Cargo.toml")

        packages = [
            package("peel-ui", dict(name="gpui", rename="old", kind="dev"),
                    dict(name="bruhs-models", optional=True)),
            package("bruhs-ui", dict(name="peel-ui", rename="peel")),
            package("bruhs-peel", dict(name="peel-ui"), dict(name="bruhs-models"),
                    dict(name="bruhs-ui"), dict(name="gpui", rename="platform"),
                    dict(name="bruhs-ui", uses_default_features=False)),
            package("bruhs-models"),
        ]
        errors = list(violations(dict(packages=packages, workspace_members=[p["id"] for p in packages])))
        self.assertEqual([e.split(":")[0] for e in errors],
                         ["peel-ui -> gpui", "peel-ui -> bruhs-models", "bruhs-peel -> bruhs-ui",
                          "bruhs-peel -> gpui"])

    def test_production_aliases_optional_edges_and_dev_fixtures(self):
        def package(name, *deps):
            return dict(name=name, id=name, dependencies=deps, manifest_path=f"{name}/Cargo.toml")

        packages = [
            package("bruhs-models", dict(name="tokio", rename="alias", optional=True, target="cfg(unix)"),
                    dict(name="bruhs-random", path="/random")),
            package("bruhs-random"),
            package("bruhs-core", dict(name="bruhs-mock-http", kind="dev"), dict(name="bruhs-ui")),
            package("bruhs-mock-http"),
            package("bruhs-ui", dict(name="bruhs-models")),
        ]
        errors = list(violations(dict(packages=packages, workspace_members=[p["id"] for p in packages])))
        self.assertEqual(len(errors), 2)
        self.assertIn("bruhs-models -> tokio", errors[0])
        self.assertIn("bruhs-core -> bruhs-ui", errors[1])


class MutationTests(unittest.TestCase):
    def test_all_faults_are_unique_and_preserve_the_test_oracle(self):
        root = Path(__file__).resolve().parents[1]
        for case in CASES.values():
            source = (root / case.path).read_text()
            faulty = inject(case, source)
            self.assertNotEqual(faulty, source)
            self.assertEqual(split_source(faulty)[1], split_source(source)[1])
            with self.assertRaises(ValueError):
                inject(case, source.replace(case.before, ""))
            with self.assertRaises(ValueError):
                inject(case, case.before + source)

    def test_no_credit_for_build_failures_skips_or_other_failed_tests(self):
        case = CASES["calendar"]
        with tempfile.TemporaryDirectory() as root:
            log = Path(root) / "out"
            for status, output in [(101, "error: could not compile"), (0, "test result: ok. 0 passed;"),
                                   (101, "test something_else ... FAILED\ntest result: FAILED.")]:
                log.write_text(output)
                self.assertEqual(outcome(case, status, log), "invalid")
            log.write_text(f"test {case.oracle} ... FAILED\ntest result: FAILED. 0 passed; 1 failed;")
            self.assertEqual(outcome(case, 101, log), "caught")
            log.write_text(f"test {case.oracle} ... ok\ntest result: ok. 1 passed;")
            self.assertEqual(outcome(case, 0, log), "passed")


class CoverageTests(unittest.TestCase):
    def test_deletions_multiple_hunks_and_unmapped_lines(self):
        diff = b"@@ -1 +1,0 @@\n@@ -3 +2 @@ title\n@@ -8,0 +7,3 @@"
        path = Path("src/lib.rs").resolve()
        lines = added_lines(diff)
        self.assertEqual(lines, {2, 7, 8, 9})
        files = summarize({path: lines}, [f"SF:{path}", "DA:1,8", "DA:2,0", "DA:7,1", "DA:8,0",
                                         f"SF:{path}", "DA:8,1", "SF:unrelated", "DA:9,3"])
        self.assertEqual(files["src/lib.rs"], dict(changed=4, covered=2, measured=3,
                                                   missed=[2], unmapped=[9]))

    def test_staged_unstaged_and_new_rust_files_in_one_package(self):
        with tempfile.TemporaryDirectory() as temp, contextlib.chdir(temp):
            def git(*args):
                subprocess.run(["git", "-c", "user.name=test", "-c", "user.email=test@example.test",
                                "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args],
                               check=True)
            git("init", "-q")
            root = Path("a crate")
            root.mkdir()
            source = root / "lib.rs"
            source.write_text("one\ntwo\nthree\n")
            git("add", ".")
            git("commit", "-qm", "fixture")
            source.write_text("first\ntwo\nthree\n")
            git("add", ".")
            source.write_text("first\ntwo\nlast\n")
            other = root / "new.rs"
            other.write_text("a\nb")
            Path("outside.rs").write_text("not measured")
            self.assertEqual(changes("HEAD", root), {source.resolve(): {1, 3}, other.resolve(): {1, 2}})
