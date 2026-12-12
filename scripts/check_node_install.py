"""Read installed manifests directly. npm's hidden lockfile can be stale."""

import json
from pathlib import Path
import sys


def mismatches(root):
    packages = json.loads((root / "package-lock.json").read_text(encoding="utf-8"))["packages"]
    for path, expected in packages.items():
        if not path:
            continue
        manifest = root / path / "package.json"
        if not manifest.is_file() and (expected.get("optional") or expected.get("devOptional")):
            continue  # Platform-specific packages need not be installed.
        try:
            actual = json.loads(manifest.read_text(encoding="utf-8"))["version"]
        except (OSError, KeyError, ValueError) as error:
            yield f"{manifest}: {error}"
            continue
        if actual != expected["version"]:
            yield f"{manifest}: installed {actual}, expected {expected['version']}"


if __name__ == "__main__":
    failed = False
    for project in ("site", "mobile-expo"):
        errors = list(mismatches(Path(project)))
        if errors:
            print(*errors, sep="\n", file=sys.stderr)
            print(f"Run npm ci in {project} before testing.", file=sys.stderr)
            failed = True
    sys.exit(int(failed))
