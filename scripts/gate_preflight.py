"""Check local gate prerequisites without compiling or contacting a registry."""

from pathlib import Path
import shutil
import subprocess
import sys


def check(mode):
    errors = []
    try:
        # Load native extensions with the same interpreter that runs discovery.
        import peel_perceptual  # noqa: F401
        from PIL import ImageCms  # noqa: F401
    except Exception as error:
        errors.append(f"Visual checks failed to import with {sys.executable} ({sys.version.split()[0]}): "
                      f"{error}. Check PYTHONPATH and install compatible Pillow, numpy, scipy and scikit-image.")
    commands = [["cargo", tool, "--version"] for tool in ("fmt", "clippy", "hakari")]
    if mode == "full":
        commands += [["cargo", "deny", "--version"], ["shellcheck", "--version"], ["actionlint", "-version"]]
    for command in commands + [["rustup", "target", "list", "--installed"]]:
        try:
            result = subprocess.run(command, capture_output=True, text=True, timeout=15, check=True)
            if command[0] == "rustup" and "wasm32-unknown-unknown" not in result.stdout.split():
                errors.append("Run rustup target add wasm32-unknown-unknown.")
        except (OSError, subprocess.SubprocessError) as error:
            errors.append(f"Cannot run {' '.join(command)}: {error}")
    for tool in ("node", "npm"):
        if not shutil.which(tool):
            errors.append(f"Missing {tool} on PATH.")
    for project in ("site", "mobile-expo"):
        if not (Path(project) / "node_modules").is_dir():
            errors.append(f"Run npm ci in {project}.")
    if not errors:
        # The regular node-install check still runs after compilation.
        result = subprocess.run([sys.executable, "scripts/check_node_install.py"])
        if result.returncode:
            errors.append("Installed Node packages differ from the lockfiles.")
    return errors


if __name__ == "__main__":
    problems = check(sys.argv[1])
    if problems:
        sys.exit("\n".join(problems))
    print(f"Gate prerequisites passed with {sys.executable}.")
