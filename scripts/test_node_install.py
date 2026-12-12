import json
from pathlib import Path
import tempfile
import unittest

from check_node_install import mismatches


class InstalledVersionsTests(unittest.TestCase):
    def test_hidden_lock_does_not_mask_stale_modules(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            package = root / "node_modules/example"
            package.mkdir(parents=True)
            lock = json.dumps({"packages": {
                "": {},
                "node_modules/example": {"version": "2"},
                "node_modules/other-os": {"optional": True, "version": "1"},
            }})
            (root / "package-lock.json").write_text(lock)
            (package.parent / ".package-lock.json").write_text(lock)
            self.assertEqual(len(list(mismatches(root))), 1)
            manifest = package / "package.json"
            manifest.write_text('{"version":"1"}')
            self.assertIn("installed 1, expected 2", next(mismatches(root)))
            manifest.write_text('{"version":"2"}')
            self.assertEqual(list(mismatches(root)), [])
