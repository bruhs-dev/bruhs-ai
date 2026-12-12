"""Bind a study to the executables selected by Cargo and keep their profiles idle."""

from contextlib import contextmanager, ExitStack
import fcntl
from pathlib import Path

from scripts.cargo_artifact import executable


def probe_binary(messages, manifest, mode):
    features = {"timing": set(), "allocations": {"count-allocations"}}[mode]
    candidates = (
        message for message in messages
        if message["reason"] == "compiler-artifact"
        and Path(message["manifest_path"]).resolve() == manifest
        and set(message["features"]) == features
    )
    return executable(candidates, "sse-encoding-probe").resolve()


@contextmanager
def cargo_locks(target, binaries):
    # An explicit build.target puts the executable under a target triple.
    # Cargo also builds host tools and the workspace checks WebAssembly.
    roots = {target, target / "wasm32-unknown-unknown"}
    roots.update(binary.parent.parent for binary in binaries)
    with ExitStack() as stack:
        paths = []
        for root in sorted(roots):
            for profile in ("debug", "release"):
                directory = root / profile
                directory.mkdir(parents=True, exist_ok=True)
                for name in (".cargo-build-lock", ".cargo-lock", ".cargo-artifact-lock"):
                    path = directory / name
                    lock = stack.enter_context(path.open("a+"))
                    try:
                        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    except BlockingIOError as error:
                        raise RuntimeError(f"Cargo is using {path}") from error
                    paths.append(str(path))
        yield paths
