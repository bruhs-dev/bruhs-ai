"""Check Bruhs production dependency boundaries, including optional and target-specific edges."""

import json
import subprocess
import sys

# A dependency on a new workspace crate needs an explicit layer decision.
LAYERS = {
    "foundation": "random stream time os backup sherpa terminal",
    "transport": "connect sync",
    "models": "models",
    "client": "mobile-client",
    "device": "device",
    "ui": "ui",
    "core": "core",
    "adapter": "capture desktop mcp mobile server",
    "fixture": "mock-http",
}
LAYER = {"bruhs-" + name: layer for layer, names in LAYERS.items() for name in names.split()}
ALLOWED = {
    "foundation": {"foundation"},
    "models": set(),  # Only the portable random adapter below.
    "transport": set(),
    "client": {"models", "transport"},
    "device": {"client", "models", "foundation"},
    "ui": {"models"},
    "core": {"foundation", "models", "transport"},
    "adapter": {"transport", "foundation", "models", "client", "device", "ui", "core"},
    "fixture": {"foundation", "models"},
}


def violations(metadata):
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    for name, package in members.items():
        if name not in LAYER:
            if name.startswith("bruhs-") or "bruhs-models" in members:
                yield f"Classify {name} in scripts/architecture.py"
            continue
        for dep in package["dependencies"]:
            if dep.get("kind") == "dev":
                continue
            target = dep["name"]  # Cargo preserves the actual package name across aliases.
            if name == "bruhs-models":
                if target == "bruhs-random":
                    continue
                if target in {"tokio", "reqwest", "rusqlite", "axum", "gpui"} or dep.get("path"):
                    yield f"{name} -> {target}: keep shared types portable and free of I/O"
                    continue
            if target in members and LAYER.get(target) not in ALLOWED[LAYER[name]]:
                yield f"{name} -> {target}: forbidden production dependency in {package['manifest_path']}"


if __name__ == "__main__":
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version", "1"]))
    errors = list(violations(data))
    if errors:
        sys.exit("\n".join(errors))
    print(f"Checked {len(data['workspace_members'])} workspace members")
