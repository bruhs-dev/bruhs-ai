"""Exercise probe selection and lock contention without invoking Cargo."""

import importlib.util
import os
from pathlib import Path
import tempfile
import unittest


@unittest.skipUnless(os.name == "posix", "the SSE study uses POSIX file locks")
class ProbeArtifactTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).resolve().parents[1] / "sse-encoding-probe/probe_artifacts.py"
        spec = importlib.util.spec_from_file_location("probe_artifacts", path)
        cls.probe = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.probe)

    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.target = Path(root.name).resolve() / "other target"
        self.manifest = self.target.parent / "Cargo.toml"
        self.binary = self.target / "aarch64-apple-darwin/release/sse-encoding-probe"
        self.binary.parent.mkdir(parents=True)
        self.binary.touch(mode=0o755)
        self.message = dict(
            reason="compiler-artifact", executable=str(self.binary),
            manifest_path=str(self.manifest), profile={"test": False}, features=[],
            target={"name": "sse-encoding-probe", "kind": ["bin"]},
        )

    def test_target_triple_and_mode_come_from_build_messages(self):
        timing = self.message
        allocation = dict(timing, features=["count-allocations"])
        other = dict(timing, manifest_path=str(self.target / "unrelated/Cargo.toml"))
        select = self.probe.probe_binary
        self.assertEqual(select([other, timing], self.manifest, "timing"), self.binary)
        self.assertEqual(select([allocation], self.manifest, "allocations"), self.binary)
        for messages in [[allocation], [other], [timing, timing]]:
            with self.assertRaises(ValueError):
                select(messages, self.manifest, "timing")

    def test_hold_all_profile_locks_and_release_after_failure(self):
        import fcntl
        paths = {
            directory / mode / name
            for directory in (self.target, self.binary.parent.parent, self.target / "wasm32-unknown-unknown")
            for mode in ("debug", "release")
            for name in (".cargo-build-lock", ".cargo-artifact-lock", ".cargo-lock")
        }
        with self.assertRaisesRegex(RuntimeError, "stop study"):
            with self.probe.cargo_locks(self.target, [self.binary, self.binary]) as locked:
                self.assertEqual(set(map(Path, locked)), paths)
                for path in paths:
                    with path.open("a+") as contender, self.assertRaises(BlockingIOError):
                        fcntl.flock(contender, fcntl.LOCK_EX | fcntl.LOCK_NB)
                raise RuntimeError("stop study")
        with (self.binary.parent / ".cargo-artifact-lock").open("a+") as active:
            fcntl.flock(active, fcntl.LOCK_EX | fcntl.LOCK_NB)
            with self.assertRaisesRegex(RuntimeError, "Cargo is using"):
                with self.probe.cargo_locks(self.target, [self.binary]):
                    self.fail("an active Cargo lock must prevent timing")
        with self.probe.cargo_locks(self.target, [self.binary]) as locked:
            self.assertEqual(len(locked), len(paths))
