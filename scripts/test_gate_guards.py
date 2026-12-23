"""The empirical checks must fail closed if Python assertions are disabled."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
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

    def test_inventory_tracks_meetings_and_device_policy_routes_once(self):
        root = Path(__file__).resolve().parents[1]
        source = "crates/bruhs-server/src/routes/meetings.rs"
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder) / "inventory.json"
            subprocess.run([sys.executable, "scripts/performance-action-inventory.py", "--output", output],
                           cwd=root, stdout=subprocess.DEVNULL, check=True)
            routes = [item for item in json.loads(output.read_text())["items"] if item["kind"] == "http"]
        expected = {
            "GET /api/meetings": "routes::meetings::list_meetings",
            "POST /api/meetings": "routes::meetings::create_meeting",
            "GET /api/meetings/{id}": "routes::meetings::get_meeting",
            "DELETE /api/meetings/{id}": "routes::meetings::delete_meeting",
            "GET /api/meetings/{id}/local-focus": "routes::local_focus::list",
            "POST /api/meetings/{id}/local-focus": "routes::local_focus::append",
            "DELETE /api/meetings/{id}/matching": "routes::meetings::delete_matching",
        }
        for identity, handler in expected.items():
            with self.subTest(route=identity):
                found = [route for route in routes if route["id"] == identity]
                self.assertEqual(len(found), 1)
                self.assertEqual(found[0]["handler"], handler)
                self.assertEqual(found[0]["source"], source)
                self.assertEqual(found[0]["registration_source"], "crates/bruhs-server/src/main.rs")
        policy = [route for route in routes if route["route_path"] == "/api/local-tools/devices/policy"]
        self.assertCountEqual([(route["method"], route["handler"]) for route in policy], [
            ("GET", "routes::environment_parity::simlock_snapshot"),
            ("PUT", "routes::environment_parity::simlock_set_policy"),
        ])
        for route in policy:
            self.assertEqual(route["method_source"], "crates/bruhs-server/src/routes/environment_parity.rs")
