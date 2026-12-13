"""The empirical checks must fail closed if Python assertions are disabled."""
from pathlib import Path
import subprocess
import sys
import unittest


class EvidenceGuardTests(unittest.TestCase):
    def test_optimized_python_cannot_skip_validation(self):
        root = Path(__file__).resolve().parents[1]
        for path in ["scripts/performance-action-inventory.py", "bench/workbench/verification_review.py", "bench/workbench/run.py",
                     "bench/sse-encoding-probe/run.py"]:
            with self.subTest(path=path):
                run = subprocess.run([sys.executable, "-O", path, "--help"], cwd=root,
                                     capture_output=True, text=True)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("assertions", run.stderr)
