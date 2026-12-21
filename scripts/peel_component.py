"""Compile isolated Rust components for controls and desktop previews."""

from contextlib import ExitStack, suppress
from functools import cache
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading


@cache
def compiler():
    """Resolve the rustup proxy once per watcher, preserving custom compiler wrappers."""
    rustc, rustup = shutil.which("rustc"), shutil.which("rustup")
    if rustc and rustup and Path(rustc).samefile(rustup):
        return subprocess.check_output([rustup, "which", "rustc"], text=True).strip()
    return rustc or "rustc"


def module_commands(source, name, node, folder):
    entry = source.with_name(f"compile_{name}.rs")
    if name == "workspace":
        entry = source.parent / "preview" / entry.name
    command = [
        compiler(),
        "--edition=2021",
        "-Cpanic=abort",
        "-Adead_code",
        entry,
    ]
    if node:
        binary = folder / f"{name}.wasm"
        command.extend(["--target=wasm32-unknown-unknown", "--crate-type=cdylib"])
        runner = "rules" if name == "rules" else "component"
        run = [node, Path(__file__).with_name(f"peel_{runner}.mjs"), binary]
    else:
        binary = folder / (name + ".exe" if sys.platform == "win32" else name)
        run = [binary]
    return [*command, "-o", binary], run


class Component:
    """Run edited Rust outside the host. Only synthetic counter inputs leave the gallery."""

    def __init__(self, source, node, *, workspace=False):
        name = "workspace" if workspace else "component"
        self.prefix = "workspace-v1\t" if workspace else "parts-v1\t"
        self.lines = queue.Queue(maxsize=2)
        with ExitStack() as stack:
            folder = stack.enter_context(tempfile.TemporaryDirectory(prefix="peel-component-"))
            build, run = module_commands(source, name, node, Path(folder))
            # The Wasm worker loads the binary on its first request, after rustc exits.
            if node:
                self.start(stack, run)
            subprocess.run(build, check=True, timeout=30)
            if not node:
                self.start(stack, run)
            threading.Thread(target=self.read, daemon=True).start()
            self.resources = stack.pop_all()

    def start(self, stack, run):
        self.child = subprocess.Popen(run, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        stack.callback(self.stop)

    def read(self):
        try:
            while True:
                line = self.child.stdout.readline(8193)
                self.lines.put_nowait(line)
                if not line or len(line) > 8192:
                    return
        except (OSError, ValueError, queue.Full):
            return

    def render(self, inputs):
        try:
            self.child.stdin.write((inputs + "\n").encode("ascii"))
            self.child.stdin.flush()
            result = self.lines.get(timeout=2)
            if len(result) > 8192 or not result.endswith(b"\n"):
                raise ValueError("Missing or oversized component frame")
            view = result.decode("utf-8").removesuffix("\n").removesuffix("\r")
            if not view.startswith(self.prefix) or "\r" in view or "\n" in view:
                raise ValueError("Malformed component frame")
            return view
        except (OSError, ValueError, queue.Empty) as error:
            self.close()
            raise ValueError("Component stopped or returned an invalid frame") from error

    def stop(self):
        if self.child.poll() is None:
            self.child.kill()
        self.child.wait()
        with suppress(BrokenPipeError):
            self.child.stdin.close()
        self.child.stdout.close()

    def close(self):
        self.resources.close()
