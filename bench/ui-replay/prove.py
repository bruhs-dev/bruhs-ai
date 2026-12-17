"""Prove that the headless replay catches a superseded worker on every run."""

from pathlib import Path
import shutil
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1] / "crates/peel/src"
GUARD = ".is_some_and(|owner| result.owner.ptr_eq(&Arc::downgrade(owner)))"
FAILURE = "cancelled read reached the restarted stream"


def build(root):
    library = root / "libpeel.rlib"
    tests = root / "replay"
    subprocess.run(["rustc", "--edition=2021", "--crate-name", "peel", "--crate-type=rlib",
                    root / "src/lib.rs", "-o", library], check=True)
    subprocess.run(["rustc", "--edition=2021", "--test", HERE / "peel.rs",
                    "--extern", f"peel={library}", "-o", tests], check=True)
    return tests


def prove(root):
    shutil.copytree(SOURCE, root / "src")
    tests = build(root)
    baseline = subprocess.check_output([tests], text=True)
    print(baseline)
    if "test interaction_replay_stream ... ok" not in baseline:
        raise SystemExit("The baseline did not exercise the stream replay.")
    runtime = root / "src/runtime.rs"
    source = runtime.read_text()
    if source.count(GUARD) != 1:
        raise SystemExit("Expected one completion owner check. Review the regression seed.")
    runtime.write_text(source.replace(GUARD, ".is_some()"))
    tests = build(root)
    for attempt in range(1, 4):
        run = subprocess.run([tests, "--exact", "interaction_replay_stream"],
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if run.returncode != 101 or FAILURE not in run.stdout:
            raise SystemExit(f"Missing expected failure on attempt {attempt}\n{run.stdout}")
        print(f"Seed caught on attempt {attempt} — {FAILURE}")


if __name__ == "__main__":
    if not (SOURCE / "lib.rs").is_file():
        raise SystemExit("The Peel source is required for the headless proof.")
    with tempfile.TemporaryDirectory() as directory:
        prove(Path(directory))
