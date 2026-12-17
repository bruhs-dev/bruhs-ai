#!/usr/bin/env python3
"""Test the local Peel package outside the Bruhs workspace, entirely offline."""

import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "crates" / "peel"


def verify(tmp):
    # Let Cargo normalize inherited metadata. Never rewrite the source manifest.
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(tmp / "target"),
               CARGO_INCREMENTAL="0")
    subprocess.run(["cargo", "package", "--locked", "--offline", "--allow-dirty",
                    "--no-verify", "-p", "peel-ui"], cwd=ROOT, env=env, check=True)
    archive, = (tmp / "target" / "package").glob("peel-ui-*.crate")
    with tarfile.open(archive) as package:
        package.extractall(tmp, filter="data")
    crate = tmp / archive.stem
    for subtree in ("src", "examples", "tests"):
        for path in (SOURCE / subtree).rglob("*.rs"):
            relative = path.relative_to(SOURCE)
            if relative == Path("tests/interaction_replay.rs"):
                if (crate / relative).exists():
                    raise ValueError("The workspace replay requires files outside the package")
                continue
            if path.read_bytes() != (crate / relative).read_bytes():
                raise ValueError(f"Packaged source differs at {relative}")
    lock = tomllib.loads((crate / "Cargo.lock").read_text())
    for package in lock["package"]:
        name = package["name"]
        if name == "peel-ui":
            continue
        if name.startswith(("bruhs", "gpui")) or not package.get("source", "").startswith("registry+"):
            raise ValueError(f"Unexpected dependency in standalone lockfile: {name}")

    # Run with a fresh target directory and just the cached registry. A
    # workspace Git checkout or a previously built library cannot satisfy this.
    home = tmp / "home"
    home.mkdir()
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    (home / "registry").symlink_to(registry.resolve(strict=True), target_is_directory=True)
    toolchain = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    env.update(CARGO_HOME=str(home), CARGO_TARGET_DIR=str(tmp / "build"),
               RUSTUP_TOOLCHAIN=toolchain)

    def cargo(*args):
        subprocess.run(["cargo", *args, "--offline", "--locked"], cwd=crate, env=env, check=True)

    core = subprocess.check_output(
        ["cargo", "tree", "--offline", "--locked", "--no-default-features", "--edges",
         "normal,build", "--target", "all", "--prefix", "none"],
        cwd=crate, env=env, text=True,
    ).splitlines()
    if len(core) != 1 or not core[0].startswith("peel-ui "):
        raise ValueError(f"Unexpected dependencies in the Peel core: {core}")
    cargo("test", "--all-targets", "--no-default-features")
    cargo("build", "--lib", "--no-default-features")
    replay = tmp / "interaction_replay"
    subprocess.run(["rustc", "--edition=2021", "--test", SOURCE / "tests/interaction_replay.rs",
                    "--extern", f"peel={Path(env['CARGO_TARGET_DIR']) / 'debug/libpeel.rlib'}", "-o", replay],
                   cwd=crate, env=env, check=True)
    subprocess.run([replay], cwd=crate, env=env, check=True)
    cargo("test", "--all-targets")
    cargo("build", "--release", "--examples")
    cargo("run", "--release", "--no-default-features", "--example", "viewport")
    print("Peel package passed offline with no workspace, GPUI or Git dependencies.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="peel-standalone-") as directory:
        verify(Path(directory).resolve())
