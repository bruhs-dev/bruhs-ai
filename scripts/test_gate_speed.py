"""Integration tests for the shell gate, using disposable stand-ins for heavy steps."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


class GateSpeedTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        scripts = self.root / 'scripts'
        scripts.mkdir()
        for name in ('gate.sh', 'gate_evidence.py', 'engineering_history.py', 'engineering_flakes.py',
                     'local_checks.py', 'gate_preflight.py'):
            source = Path(__file__).with_name(name)
            shutil.copy(source, scripts)
        (scripts / 'peel_perceptual.py').write_text('raise ImportError("incompatible numpy")\n')
        (scripts / 'check_node_install.py').write_text('')
        (self.root / '.gitignore').write_text('target/\n__pycache__/\n')
        for name in ('rustc', 'cargo', 'rustup', 'node', 'npm', 'shellcheck', 'actionlint'):
            tool = scripts / name
            tool.write_text('#!/bin/sh\necho "$0 $*" >>target/tools\necho wasm32-unknown-unknown\n')
            tool.chmod(0o755)
        (self.root / 'target').mkdir()
        for args in (['init', '-q'], ['add', '.'], ['commit', '-qm', 'fixture']):
            subprocess.run(['git', '-c', 'user.name=fixture', '-c', 'user.email=test@example.com',
                            '-c', 'commit.gpgsign=false', *args], cwd=self.root, check=True)
        self.env = dict(os.environ, PATH=os.pathsep.join(
            [str(scripts), os.path.dirname(sys.executable), os.environ['PATH']]), PYTHONPATH='')
        self.gate = self.root / 'target/gate'

    def run_gate(self, *args):
        return subprocess.run(['bash', 'scripts/gate.sh', *args], cwd=self.root,
                              env=self.env, capture_output=True, text=True, timeout=45)

    def test_bad_python_stops_before_rust_and_supersedes_previous_gate(self):
        self.gate.mkdir(parents=True)
        pointer = self.gate / 'latest-full'
        pointer.write_text('run.old')
        result = self.run_gate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('incompatible numpy', result.stderr)
        self.assertNotIn('cargo clippy --workspace', (self.root / 'target/tools').read_text())
        directory = self.gate / pointer.read_text().strip()
        self.assertEqual(json.loads((directory / 'report.json').read_text())['status'], 'failed')
        self.assertFalse((directory / 'steps').exists())

    def test_conflicting_options_cannot_turn_a_retry_into_preflight_only(self):
        result = self.run_gate('--retry', '--preflight')
        self.assertEqual(result.returncode, 2)
        self.assertFalse(self.gate.exists())

    def test_standalone_preflight_never_replaces_gate(self):
        result = self.run_gate('--preflight')
        self.assertIn('incompatible numpy', result.stderr)
        self.assertFalse((self.gate / 'latest-full').exists())

    def test_retry_only_runs_failed_steps_and_cannot_approve_publication(self):
        from gate_evidence import COMMON, EXTRA
        scripts = self.root / 'scripts'
        (scripts / 'peel_perceptual.py').write_text('')
        (scripts / 'PIL').mkdir()
        (scripts / 'PIL/__init__.py').write_text('ImageCms = None')
        for name in ('site', 'mobile-expo'):
            (self.root / name / 'node_modules').mkdir(parents=True)
        old = self.gate / 'run.original'
        old.mkdir(parents=True)
        subprocess.run([sys.executable, 'scripts/gate_evidence.py', 'begin', 'target/gate/run.original', 'full'],
                       cwd=self.root, env=self.env, check=True)
        (old / 'steps').write_text(''.join(f"{name} {int(name == 'fmt')} 5\n" for name in COMMON + EXTRA))
        busy = self.run_gate('--retry')
        self.assertIn('still running', busy.stderr)
        path = old / 'report.json'
        path.write_text(json.dumps(dict(json.loads(path.read_text()), status='failed')))
        result = self.run_gate('--retry')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        retry, = [p for p in self.gate.glob('run.*') if p != old]
        report = json.loads((retry / 'report.json').read_text())
        self.assertEqual(report['mode'], 'retry')
        self.assertEqual([step['name'] for step in report['steps']], ['fmt'])
        self.assertEqual((self.gate / 'latest-full').read_text().strip(), old.name)
        denied = subprocess.run([sys.executable, 'scripts/gate_evidence.py', 'verify'],
                                cwd=self.root, env=self.env, capture_output=True, text=True)
        self.assertNotEqual(denied.returncode, 0)
        self.assertIn('No complete successful full gate', denied.stderr)
        (self.root / 'extra.rs').write_text('changed')
        refused = self.run_gate('--retry')
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn('changed', refused.stderr)
