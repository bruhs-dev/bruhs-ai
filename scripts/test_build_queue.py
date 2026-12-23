import fcntl
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import build_cache
import build_queue
from target_budget import GIB


class AdmissionTests(unittest.TestCase):
    def test_only_focused_development_commands_are_prioritized(self):
        for args in ("cargo check -p fixture", "cargo build --locked -p a --example b --features c",
                     "cargo test -p a --lib --test dock -- dock::", "cargo test --lib -p a --no-run",
                     "scripts/check.sh --fast -p a --integration b --test name",
                     "./scripts/check.sh -p a --fast --lib --test case"):
            self.assertTrue(build_queue.focused(args.split()), args)
        for args in ("cargo build -p a", "cargo check -p *", "cargo test -p a --lib --release",
                     "cargo test -p a --lib --target-dir cache", "cargo check -p a -j 9",
                     "cargo test --workspace --lib", "cargo test -p a -p b --lib",
                     "cargo test -p a --test *", "cargo test -p a -- --lib",
                     "scripts/gate.sh", "scripts/check.sh --fast -p a --test name",
                     "scripts/check.sh -p a --lib --test name", "scripts/check.sh --affected"):
            self.assertFalse(build_queue.focused(args.split()), args)

    def test_pressure_low_disk_and_missing_telemetry_disable_overlap(self):
        with (patch.object(sys, "platform", "darwin"), patch("shutil.disk_usage") as disk,
              patch("subprocess.check_output") as probe):
            disk.return_value.free = 64 * GIB
            probe.return_value = b"34359738368\n1\n"
            self.assertTrue(build_queue.can_pair(".", 12))
            self.assertFalse(build_queue.can_pair(".", 4))
            disk.return_value.free = GIB
            self.assertFalse(build_queue.can_pair(".", 12))
            disk.return_value.free = 64 * GIB
            for value in (b"34359738368\n2", b"17179869184\n1", b"", b"no"):
                probe.return_value = value
                self.assertFalse(build_queue.can_pair(".", 12))
            probe.side_effect = OSError()
            self.assertFalse(build_queue.can_pair(".", 12))

    def test_managed_cache_accepts_only_narrow_fast_checks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "scripts").mkdir()
            (root / "scripts/workspace-rustc").touch()
            cmd = "scripts/check.sh --fast -p demo --lib --test scope".split()
            env = {}
            cache, _ = build_cache.prepare(root, root, cmd, env)
            self.assertEqual(cache, Path(env["CARGO_TARGET_DIR"]))
            for extra in ("--snapshot", "--isolated", "--affected", "--plan"):
                with self.assertRaises(ValueError):
                    build_cache.prepare(root, root, cmd + [extra], {})

    def test_priority_cannot_overtake_an_older_bulk_request_forever(self):
        bulk = build_queue.order_key(1, False)
        self.assertLess(build_queue.order_key(2, True), bulk)
        self.assertGreater(build_queue.order_key(2 + build_queue.ADVANCE_NS, True), bulk)

    def test_private_targets_and_default_job_count_required(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            env = {"CARGO_HOME": tmp}
            self.assertTrue(build_queue.eligible(root, env))
            config = root / "config.toml"
            config.write_text('[build]\ntarget-dir = "/common"\n')
            self.assertFalse(build_queue.eligible(root, env))
            config.unlink()
            for key in ("CARGO_BUILD_JOBS", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR",
                        "CARGO_BUILD_BUILD_DIR"):
                self.assertFalse(build_queue.eligible(root, {key: "other"}))
            (root / "target").symlink_to(root)
            self.assertFalse(build_queue.eligible(root, {}))


# Real processes and OS locks. Replace only host telemetry and the workload.
WORKER = """
import os, sys
from pathlib import Path
import build_queue, build_slot
build_slot.git_path = lambda key: Path.cwd().parent if key == '--git-common-dir' else Path.cwd()
os.cpu_count = lambda: 12
build_queue.can_pair = lambda *_: not Path('../pressure').exists()
sys.exit(build_slot.main(sys.argv[1:]))
"""
CARGO = """#!{python}
import os, time
from pathlib import Path
token = os.environ['TOKEN']
Path('../' + token + '.start').write_text(os.environ['CARGO_BUILD_JOBS'])
for _ in range(1000):
    if Path('../' + token + '.go').exists():
        break
    time.sleep(.02)
else:
    raise SystemExit(9)
Path('../' + token + '.done').touch()
"""


class QueueTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.queue = self.root / "bruhs-build-queue"
        self.cargo = self.root / "cargo"
        self.cargo.write_text(CARGO.format(python=sys.executable))
        self.cargo.chmod(0o755)
        self.processes = {}
        self.addCleanup(self.stop)

    def stop(self):
        for name in self.processes:
            self.release(name)
        for proc in self.processes.values():
            proc.wait(timeout=15)

    def wait_for(self, predicate):
        until = time.monotonic() + 10
        while not predicate():
            if time.monotonic() >= until:
                self.fail(f"Timed out with {list(self.root.iterdir())}")
            time.sleep(.02)

    def launch(self, name, folder=None, *, quick=True, cache=False):
        cwd = self.root / (folder or name)
        cwd.mkdir(exist_ok=True)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("BRUHS_", "CARGO_", "RUSTC_"))}
        env.update(TOKEN=name, CARGO_HOME=str(self.root / "cargo-home"), PATH=str(self.root) + os.pathsep + env["PATH"],
                   PYTHONPATH=str(Path(__file__).resolve().parent))
        flags = ["--adaptive"] if quick else []
        if cache:
            flags.append("--shared")
            (cwd / "scripts").mkdir()
            (cwd / "scripts/workspace-rustc").touch()
        self.processes[name] = subprocess.Popen(
            [sys.executable, "-c", WORKER, *flags, "cargo", "test", "-p", "app", "--lib"],
            env=env, cwd=cwd, stderr=subprocess.DEVNULL)

    def began(self, name, jobs="4"):
        path = self.root / (name + ".start")
        self.wait_for(lambda: path.exists() and path.read_text() == jobs)

    def queued(self, count=1):
        self.wait_for(lambda: len(list(self.queue.glob("wait-*.ticket"))) == count)

    def release(self, name):
        (self.root / (name + ".go")).touch()

    def finish(self, name):
        self.release(name)
        self.assertEqual(self.processes[name].wait(timeout=15), 0)

    def test_pair_but_no_third_build_or_same_checkout(self):
        self.launch("a")
        self.began("a")
        self.launch("b")
        self.began("b")
        self.launch("c", "a")
        self.queued()
        self.launch("d")
        self.queued(2)
        self.finish("b")
        # A second job in a busy worktree must not waste the free slot.
        self.began("d")
        self.assertFalse((self.root / "c.start").exists())
        self.finish("a")
        self.began("c")
        self.finish("c")
        self.finish("d")
        self.assertFalse(list(self.queue.glob("*.ticket")))

    def test_pressure_prevents_new_overlap_and_recovery_unblocks_waiter(self):
        self.launch("running")
        self.began("running")
        (self.root / "pressure").touch()
        self.launch("later")
        self.queued()
        self.assertFalse((self.root / "later.start").exists())
        (self.root / "pressure").unlink()
        self.began("later")

    def test_pressure_and_shared_cache_keep_exclusive_lock(self):
        for name, cache in (("solo", False), ("shared", True)):
            pressure = self.root / "pressure"
            if not cache:
                pressure.touch()
            self.launch(name, cache=cache)
            self.began(name, "8")
            pressure.unlink(missing_ok=True)
            self.launch(name + "other")
            self.queued()
            self.finish(name)
            self.began(name + "other")
            self.finish(name + "other")

    def test_short_request_passes_waiter_behind_legacy_lock(self):
        with (self.root / "bruhs-build.lock").open("a") as legacy:
            fcntl.flock(legacy, fcntl.LOCK_EX)
            self.launch("bulk", quick=False)
            self.queued()
            self.launch("fast")
            self.queued(2)
        self.began("fast")
        self.assertFalse((self.root / "bulk.start").exists())
        self.finish("fast")
        self.began("bulk", "8")

    def test_killed_wrapper_leaves_child_protected_then_recovers(self):
        self.launch("runner")
        self.began("runner")
        proc = self.processes["runner"]
        proc.kill()
        proc.wait(timeout=5)
        self.launch("other", quick=False)
        self.queued()
        self.release("runner")
        self.began("other", "8")
        self.assertTrue((self.root / "runner.done").exists())
        self.finish("other")
        self.assertFalse(list(self.queue.glob("*.ticket")))
