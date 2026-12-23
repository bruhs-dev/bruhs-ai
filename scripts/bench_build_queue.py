"""Measure two warm offline Cargo edits in disposable worktrees, not the full app."""

from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

SLOT = Path(__file__).resolve().with_name("build_slot.py")
MODES = ("all", "targeted", "adaptive")


def prepare(root, env):
    first, second = root / "first", root / "second"

    def git(*args):
        subprocess.run(["git", *args], cwd=root, env=env, check=True)

    git("init", "-q", first)
    (first / "Cargo.toml").write_text(
        '[package]\nname="sample"\nversion="0.1.0"\nedition="2021"\n[lib]\ndoctest=false\n')
    (first / "src").mkdir()
    (first / "src/main.rs").write_text("fn main() {}")
    (first / "tests").mkdir()
    # Seven test binaries, only two containing tests that match dock::.
    for module in ("dock", "extras", "time", "runner", "more"):
        (first / "tests" / f"{module}.rs").write_text(
            f"mod {module} {{ #[test] fn check() {{ assert!(sample::current() < 999); }} }}")
    git("-C", first, "add", ".")
    git("-C", first, "-c", "user.name=bench", "-c", "user.email=bench@example.test",
        "commit", "-qm", "fixture")
    git("-C", first, "worktree", "add", "-q", "--detach", second)
    return first, second


def measure(trees, env, mode, serial):
    def build(tree):
        args = [sys.executable, SLOT]
        if mode == "adaptive":
            args.append("--adaptive")
        args.extend(["cargo", "test", "--offline", "-p", "sample"])
        if mode != "all":
            args.extend(["--lib", "--test", "dock"])
        run = subprocess.run([*args, "--", "dock::"], cwd=tree, env=env, text=True,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if run.returncode or run.stdout.count("test result: ok. 1 passed;") != 2:
            raise RuntimeError(run.stdout)
        return next(line for line in run.stdout.splitlines() if "Build slot acquired" in line)

    for index, tree in enumerate(trees):
        value = 2 * serial + index
        (tree / "src/lib.rs").write_text(
            f"pub fn current() -> usize {{ {value} }}\n"
            "#[cfg(test)] mod dock { #[test] fn selected() {"
            f"assert_eq!(super::current(), {value}); }} }}")
    start = time.monotonic()
    with ThreadPoolExecutor(max_workers=2) as pool:
        messages = list(pool.map(build, trees))
    elapsed = time.monotonic() - start
    print(f"{mode:10} {elapsed:.3f}s", *messages, flush=True)
    return elapsed


def main():
    if "BRUHS_BUILD_SLOT" in os.environ:
        sys.exit("Run directly. The fixture uses its own build queue.")
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO_", "RUSTC_", "GIT_"))}
        env.update(CARGO_HOME=str(root / "cargo-home"), GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        trees = prepare(root, env)
        print("Warmup")
        measure(trees, env, "all", 0)
        times = {mode: [] for mode in MODES}
        serial = 0
        for offset in range(len(MODES)):
            for mode in MODES[offset:] + MODES[:offset]:
                serial += 1
                times[mode].append(measure(trees, env, mode, serial))
        for mode, samples in times.items():
            print(f"{mode:10} median for both worktrees: {statistics.median(samples):.3f}s")


if __name__ == "__main__":
    main()
