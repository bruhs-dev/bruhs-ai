"""Check production boundaries and keep Peel builds and tests independent of GPUI."""

import json
import re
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
    "trial": "peel",
    "core": "core",
    "adapter": "capture desktop mcp mobile server",
    "fixture": "mock-http",
}
LAYER = {"bruhs-" + name: layer for layer, names in LAYERS.items() for name in names.split()}
LAYER["peel-ui"] = "framework"
ALLOWED = {
    "framework": set(),
    "trial": {"framework", "models", "ui"},
    "foundation": {"foundation"},
    "models": set(),  # Only the portable random adapter below.
    "transport": set(),
    "client": {"models", "transport"},
    "device": {"client", "models", "foundation"},
    "ui": {"models", "framework"},
    "core": {"foundation", "models", "transport"},
    "adapter": {"transport", "foundation", "models", "client", "device", "ui", "core"},
    "fixture": {"foundation", "models"},
}


NATIVE_DEPS = {"tokio", "reqwest", "rusqlite", "axum", "ureq", "mio", "hyper", "async-std"}


def boundary(root, dependency):
    renderer = dependency == "gpui" or dependency.startswith(("gpui_", "gpui-"))
    if root == "peel-ui" and (renderer or dependency.startswith("bruhs-")):
        return "keep Peel independent of Bruhs and GPUI; put the integration in a client adapter"
    if root == "bruhs-models" and (renderer or dependency in NATIVE_DEPS
                                   or dependency.startswith("bruhs-") and dependency != "bruhs-random"):
        return "pass data or a stream to shared logic and move native I/O to an adapter"
    return None


def tree_violations(root, manifest, tree):
    chain = []
    for line in tree.splitlines():
        match = re.fullmatch(r"(\d+)(\S+) .*", line)
        if not match:
            raise ValueError(f"Unexpected cargo tree entry for {manifest}: {line}")
        depth, name = int(match[1]), match[2]
        chain[depth:] = [name]
        if depth > 1 and (remedy := boundary(root, name)):
            yield f"{' -> '.join(chain)}: {manifest}: {remedy}"


def resolved_violations(metadata):
    for package in metadata["packages"]:
        root = package["name"]
        if root not in {"bruhs-models", "peel-ui"} or package["id"] not in metadata["workspace_members"]:
            continue
        edges = "normal,build,dev" if root == "peel-ui" else "normal,build"
        tree = subprocess.check_output([
            "cargo", "tree", "--offline", "--locked", "--target", "all", "-p", root, "--all-features",
            "--edges", edges, "--prefix", "depth", "--format", "{p}"], text=True)
        yield from tree_violations(root, package["manifest_path"], tree)


def violations(metadata):
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    for name, package in members.items():
        if name not in LAYER:
            if name.startswith("bruhs-") or "bruhs-models" in members:
                yield f"Classify {name} in scripts/architecture.py"
            continue
        for dep in package["dependencies"]:
            target = dep["name"]
            if name != "peel-ui" and dep.get("kind") == "dev":
                continue
            if remedy := boundary(name, target):
                yield f"{name} -> {target}: {package['manifest_path']}: {remedy}"
                continue
            if name == "bruhs-peel" and dep["name"].startswith("gpui"):
                yield f"{name} -> {dep['name']}: keep the sidebar trial independent of GPUI"
                continue
            if name == "bruhs-peel" and dep["name"] == "bruhs-ui" and (
                    dep.get("uses_default_features", True) or "gpui" in dep.get("features", [])):
                yield "bruhs-peel -> bruhs-ui: use the shared renderer-independent API only"
                continue
            if name == "bruhs-models":
                if target == "bruhs-random":
                    continue
                if dep.get("path"):
                    yield f"{name} -> {target}: {package['manifest_path']}: inject a native adapter outside models"
                    continue
            if name == "bruhs-ui" and target == "bruhs-time":
                continue  # The two renderers share local calendar and snooze calculations.
            if name == "bruhs-peel" and target == "bruhs-os":
                continue  # The desktop reader can write an explicit workspace copy.
            if name in {"bruhs-mobile", "bruhs-desktop"} and target in {"bruhs-peel", "peel-ui"} and dep.get("optional"):
                continue
            if target in members and LAYER.get(target) not in ALLOWED[LAYER[name]]:
                yield f"{name} -> {target}: {package['manifest_path']}: move the dependency to a higher layer or inject an adapter"


def renderer_dependencies(tree):
    # Cargo resolves optional and transitive edges for each package separately
    # from the other clients. A combined workspace build unifies features.
    for line in tree.splitlines():
        name = line.split(maxsplit=1)[0] if line.strip() else ""
        if name == "gpui" or name.startswith("gpui_") or name.startswith("gpui-"):
            yield name


def renderer_violations(label, selection):
    tree = subprocess.check_output([
        "cargo", "tree", "--offline", "--locked", "--target", "all", *selection,
        "--edges", "normal,build,dev", "--prefix", "none", "--format", "{p}"], text=True)
    for name in sorted(set(renderer_dependencies(tree))):
        yield f"{label} resolves {name} in its build or test dependency tree"


if __name__ == "__main__":
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version", "1"]))
    errors = list(violations(data))
    errors.extend(resolved_violations(data))
    members = {p["name"] for p in data["packages"] if p["id"] in data["workspace_members"]}
    for package, features in [
        ("bruhs-ui", ["--no-default-features"]),
        ("bruhs-peel", []),
        ("bruhs-ui", []),
        ("bruhs-mobile", []),
        ("bruhs-desktop", []),
        ("bruhs-desktop", ["--no-default-features", "--features", "peel-client"]),
        ("bruhs-mobile", ["--no-default-features", "--features", "peel-reader"]),
        ("bruhs-mobile", ["--no-default-features", "--features", "peel-actions"]),
    ]:
        if package in members:
            configuration = features[-1] if features else "default"
            errors.extend(renderer_violations(f"{package} ({configuration})", ["-p", package, *features]))
    if {"bruhs-mobile", "bruhs-desktop"} <= members:
        errors.extend(renderer_violations("Combined clients (default)", ["-p", "bruhs-mobile", "-p", "bruhs-desktop"]))
    errors.extend(renderer_violations("Workspace (default)", ["--workspace"]))
    if errors:
        sys.exit("\n".join(errors))
    print(f"Checked {len(data['workspace_members'])} workspace members")
