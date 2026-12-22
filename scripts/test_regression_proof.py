import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest

from regression_proof import classify, mirror


ENGINEERING = Path(__file__).with_name("engineering.py").resolve()
OLD = """pub fn allowed(n: u8) -> bool {
    n < 10
}

#[cfg(test)]
mod tests {
    fn sample() -> u8 { 10 }
}
"""
FIXED = OLD.replace("n < 10", "n <= 10").replace("    fn sample", """    #[test]
    fn boundary() {
        assert!(super::allowed(sample()), "ten should pass");
    }
    fn sample""")


class VerdictTests(unittest.TestCase):
    def test_rejects_wrong_counts_names_failures_and_compiler_errors(self):
        log = """running 1 test
test boundary ... FAILED

---- boundary stdout ----
ten should pass
thread 'boundary' panicked at src/lib.rs:12:3:
wrong panic

failures:
    boundary

test result: FAILED. 0 passed; 1 failed; 0 ignored; 5 filtered out; finished in 0.01s
"""
        self.assertEqual(classify(log, 101, "boundary", "ten should pass"), ("inconclusive", 1))
        self.assertEqual(classify(log, 101, "boundary", "wrong panic"), ("expected_failure", 1))
        for text in ("", log + log, log.replace("boundary", "other"), log + "error[E0308]: bad type\n",
                     log.replace("0 passed", "1 passed"), log.replace("running 1 test", "running 2 tests")):
            self.assertEqual(classify(text, 101, "boundary", "wrong panic")[0], "inconclusive")


class ProofTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        (self.root / ".gitignore").write_text("target/\n")
        (self.root / "Cargo.toml").write_text('[package]\nname="fixture"\nversion="0.1.0"\nedition="2021"\n')
        (self.root / "src").mkdir()
        self.source = self.root / "src/lib.rs"
        self.source.write_text(OLD)
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True)
        self.git("init", "-q")
        self.commit()
        self.base = self.git("rev-parse", "HEAD").strip()
        self.source.write_text(FIXED)

    def git(self, *args):
        return subprocess.check_output(["git", "-c", "user.name=test", "-c", "user.email=t@example.test",
                                        "-c", "commit.gpgsign=false", *args], cwd=self.root, env=self.env, text=True)

    def commit(self):
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")

    def prove(self, *extra, status="passed", name="tests::boundary", path="src/lib.rs", expect="ten should pass"):
        command = [sys.executable, str(ENGINEERING), "prove", "-p", "fixture", "--test", name,
                   "--test-file", path, "--expect", expect, *extra]
        original = self.source.read_bytes(), self.git("status", "--porcelain"), self.git("write-tree")
        run = subprocess.run(command, cwd=self.root, env=self.env, capture_output=True, text=True, timeout=90)
        self.assertEqual(run.returncode, int(status != "passed"), run.stdout + run.stderr)
        self.assertEqual(original, (self.source.read_bytes(), self.git("status", "--porcelain"), self.git("write-tree")))
        report = json.loads((self.root / run.stdout.splitlines()[0]).read_text())
        self.assertEqual(report["status"], status, report)
        return report

    def test_pending_fix_transplants_only_the_test_and_checks_a_mutation(self):
        self.git("add", "src/lib.rs")
        self.source.write_text(FIXED + "\n")
        report = self.prove("--mutate", "src/lib.rs:2")
        self.assertEqual(report["base"], self.base)
        self.assertFalse(report["source"]["clean"])
        self.assertEqual([report[k]["outcome"] for k in ("before", "after", "mutation")],
                         ["expected_failure", "passed", "expected_failure"])
        self.assertEqual([report[k]["count"] for k in ("before", "after", "mutation")], [1, 1, 1])
        self.assertIn("--exact", report["command"])
        with sqlite3.connect(self.root / "target/engineering/history.sqlite3") as db:
            self.assertEqual(db.execute("SELECT kind, status FROM runs").fetchone(), ("prove", "passed"))

    def test_committed_replay_ignores_unrelated_checkout_and_rejects_ineffective_test(self):
        self.source.write_text(FIXED.replace("allowed(sample())", "allowed(9)"))
        self.commit()
        fixed = self.git("rev-parse", "HEAD").strip()
        self.source.write_text("invalid live edits")
        report = self.prove("--base", self.base, "--fixed", fixed, status="ineffective")
        self.assertEqual(report["source"]["commit"], fixed)
        self.assertTrue(report["source"]["clean"])
        self.assertEqual(report["before"]["outcome"], "passed")
        self.assertEqual(report["after"]["outcome"], "passed")

    def test_replaces_an_existing_weak_test_and_does_not_accept_a_surviving_mutation(self):
        self.source.write_text(FIXED.replace("n <= 10", "n < 10").replace("allowed(sample())", "allowed(9)"))
        self.commit()
        self.source.write_text("pub fn other(n: u8) -> bool { n < 10 }\n" + FIXED)
        report = self.prove("--mutate", "src/lib.rs:1", status="survived")
        self.assertEqual(report["before"]["outcome"], "expected_failure")
        self.assertEqual(report["mutation"]["outcome"], "passed")

    def test_new_integration_test_and_wrong_failure(self):
        (self.root / "tests").mkdir()
        path = "tests/check.rs"
        (self.root / path).write_text('''#[test]
fn exact() { assert!(fixture::allowed(10), "ten should pass"); }
#[test]
fn exact_other() { panic!(); }
''')
        self.prove("--integration", "check", name="exact", path=path)
        report = self.prove("--integration", "check", name="exact", path=path,
                            expect="some other failure", status="inconclusive")
        self.assertEqual(report["before"]["outcome"], "inconclusive")

    def test_compilation_missing_test_timeout_and_path_escape_are_inconclusive(self):
        self.source.write_text(FIXED.replace("n <= 10", "missing_argument"))
        self.assertEqual(self.prove(status="inconclusive")["after"]["count"], 0)
        self.source.write_text(FIXED)
        self.prove(name="tests::absent", status="inconclusive")
        self.prove(path="../src/lib.rs", status="inconclusive")
        self.source.write_text(FIXED.replace("assert!", "std::thread::sleep(std::time::Duration::from_secs(20)); assert!"))
        self.assertTrue(self.prove("--timeout", "1", status="inconclusive")["before"]["timed_out"])

    def test_warm_folder_rebuilds_the_changed_side_and_reuses_the_rest(self):
        (self.root / "dep/src").mkdir(parents=True)
        (self.root / "dep/Cargo.toml").write_text('[package]\nname="dep"\nversion="0.1.0"\nedition="2021"\n')
        (self.root / "dep/src/lib.rs").write_text("pub const LIMIT: u8 = 10;\n")
        with (self.root / "Cargo.toml").open("a") as manifest:
            manifest.write('[dependencies]\ndep = { path = "dep" }\n')
        old, fixed = (text.replace("10\n}\n", "dep::LIMIT\n}\n", 1) for text in (OLD, FIXED))
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root, check=True)
        self.source.write_text(old)
        self.commit()
        self.source.write_text(fixed)
        # An edit older than the last build must still replace the original code.
        os.utime(self.source, (1_000_000_000, 1_000_000_000))
        for run in range(3):
            report = self.prove(*(["--cold"] if run == 2 else []))
            self.assertEqual([report[k]["outcome"] for k in ("before", "after")], ["expected_failure", "passed"])
            self.assertEqual(report["warm"], run != 2)
            logs = [(self.root / report[k]["log"]).read_text() for k in ("before", "after")]
            self.assertEqual(["Compiling dep " in log for log in logs], [[True, False], [False, False], [True, True]][run])
            self.assertTrue(all("Compiling fixture " in log for log in logs))


class MirrorTests(unittest.TestCase):
    def test_copies_only_changes_with_new_timestamps(self):
        with tempfile.TemporaryDirectory() as tmp:
            source, tree = Path(tmp, "source"), Path(tmp, "tree")
            (source / "kept").mkdir(parents=True)
            (tree / "file").mkdir(parents=True)
            (tree / "gone").mkdir()
            for path, text in [(source / "same", "a"), (source / "edited", "new"), (source / "kept/run", "x"),
                               (source / "file", "f"), (tree / "same", "a"), (tree / "edited", "old"),
                               (tree / "file/inner", "i"), (tree / "gone/file", "g")]:
                path.write_text(text)
                os.utime(path, (1_000_000_000, 1_000_000_000))
            (source / "kept/run").chmod(0o755)
            (source / "link").symlink_to("same")
            (tree / "link").symlink_to("edited")
            mirror(source, tree)
            files = {str(p.relative_to(tree)) for p in tree.rglob("*")}
            self.assertEqual(files, {"same", "edited", "kept", "kept/run", "file", "link"})
            self.assertEqual((tree / "edited").read_text(), "new")
            self.assertEqual(os.readlink(tree / "link"), "same")
            self.assertTrue(os.access(tree / "kept/run", os.X_OK))
            self.assertEqual((tree / "same").stat().st_mtime, 1_000_000_000)
            for name in ("edited", "kept/run", "file"):
                self.assertGreater((tree / name).stat().st_mtime, 1_500_000_000)
