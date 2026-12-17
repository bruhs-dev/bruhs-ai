# Local native sidebar trials

Use this from the repository root on a Mac with a 2× display that fits a
1280 × 900 content area. Keep the window visible and avoid unrelated work.
The two programs open native windows and touch synthetic data. No provider,
account or remote machine is needed. The commands assume a warm Cargo cache.

```sh
set -eu
out=$(mktemp -d "$PWD/target/native-sidebar.XXXXXXXX")
export CARGO_NET_OFFLINE=true CARGO_PROFILE_RELEASE_LTO=off
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
xcrun clang -fsyntax-only bench/peel/check_sdk.c
python3 -m unittest discover -s bench/peel
CARGO_TARGET_DIR="$out/gpui" /usr/bin/time -l cargo build --locked --offline \
  --release -j 5 -p bruhs-desktop --features native-performance \
  --bin bruhs-native-performance --message-format=json-render-diagnostics \
  > "$out/gpui.jsonl" 2> "$out/gpui-build.log"
CARGO_TARGET_DIR="$out/peel" /usr/bin/time -l cargo build --locked --offline \
  --release -j 5 -p bruhs-peel --example appkit \
  --message-format=json-render-diagnostics \
  > "$out/peel.jsonl" 2> "$out/peel-build.log"
python3 bench/peel/native.py "$out/gpui.jsonl" "$out/peel.jsonl" "$out/results"
```

Run both builds from one checkout without changing the linked files before
the trial. Keep the build logs, input hashes, binaries.json, config.json and
per-trial raw logs with the reports. The two fresh target directories measure
builds with cached downloads. They include different sets of client features.
Avoid treating harness sizes or build times as shipping app comparisons.

Each size starts with GPUI exporting a synthetic input. Both programs receive
the same bytes. Reverse launch order on even repeats. Defaults use 100, 512
and 2,048 threads, three warmups and 21 measured samples per action, twice.
Compare only search-hit, search-miss and clear-search. Both edit the filter
programmatically. Focus and keyboard latency require another experiment.
GPUI additionally exercises other actions. Check raw logs for cache history
and outliers. The first-handler clock includes different setup paths.

Reports use nearest-rank p95 per action and launch. The shared meter samples
thread and process CPU, physical footprint and task-accounted energy. Missing
or entirely zero counter series are unavailable. GPU utilisation is a raw
task delta, with no conversion into GPU time. The second display-link callback
is a timing proxy. Use presentation traces to establish time to pixels.
Verify the ABI assertions against the active SDK before collecting numbers.

For Rust-only diagnostics, use the same release environment and run each
example in its own process. The examples print allocator counts. These exclude
platform code and other allocators.

```sh
cargo run --locked --offline --release -p peel-ui --no-default-features --example commit
cargo run --locked --offline --release -p peel-ui --no-default-features --example viewport
```

For worker admission, compare preparing the snapshot before submission
against `submit_with` on the same occupied slot. Each command checks that
only one job is accepted until completion reaches the UI. The deferred
path also checks that rejected dispatches allocate nothing in Rust.
The workload excludes disk operations and native drawing.

```sh
for mode in --busy-eager --busy --busy --busy-eager --busy-eager --busy; do
    cargo run --locked --offline --release -p peel-ui --no-default-features --example commit -- "$mode"
done
```

## Scoped read tracking

This isolated prototype uses Peel's real row snapshots. It compares
rebuilding after every edit, manually deciding when to rebuild, and
recording generations on reads. Each result is checked against the current
source. Only snapshot production and cloning are timed. The application
model, mutations and native rendering are outside the interval.

Use the default sizes above. The following commands create fresh diagnostic
files and require no new dependencies.

```sh
d=$(mktemp -d "$out/reads.XXXXXXXX")
python3 - "$out/results" "$d" <<'PY'
import json
from pathlib import Path
import sys

for n in (100, 512, 2048):
    source = json.loads((Path(sys.argv[1]) / f"input-{n}.json").read_text())
    titles = [r["title"] for r in source["threads"]]
    assert len(titles) == n and all("\n" not in s for s in titles)
    (Path(sys.argv[2]) / f"{n}.txt").write_text("\n".join(titles))
PY
rustc --edition=2021 -O --crate-name peel --crate-type lib \
  crates/peel/src/lib.rs -o "$d/libpeel.rlib"
rustc --edition=2021 -O bench/peel/reads.rs --extern peel="$d/libpeel.rlib" -o "$d/reads"
"$d/reads" "$d/100.txt" "$d/512.txt" "$d/2048.txt"
```

The CSV modes are 0 for eager, 1 for manual and 2 for tracked. Each size
rotates the order across three trials. The computation reads the shelf,
the selected list and the query. Hidden-list changes and draft edits should
reuse the snapshot. The prototype does not track reads of ordinary fields.

## Row construction

Build a complete immutable list from borrowed thread titles, a project name,
two shared SVG descriptors and an age label. Each seventh thread is pinned.
The probe runs on the headless Peel core. The allocator counts requested
bytes and calls during one fresh build after three warmups. Timings cover
41 more builds, excluding comparison with the reference and dropping the
result. The probe uses nearest ranks for p50 and p95. It omits native drawing,
filtering and icon decoding. Requested bytes do not measure resident memory.

```sh
set -eu
d=$(mktemp -d "$PWD/target/row-cost.XXXXXXXX")
rustc --edition=2021 -O --crate-name peel --crate-type lib \
  crates/peel/src/lib.rs -o "$d/libpeel.rlib"
rustc --edition=2021 -O bench/peel/rows.rs --extern peel="$d/libpeel.rlib" -o "$d/rows"
for i in 1 2 3 ; do "$d/rows" | tee "$d/run-$i.txt" ; done
```

When comparing revisions, use separate build directories and alternate
launch order. For the older API pass both SVG descriptors by value to
`detail_icons`. Keep the strings, pin distribution and collection sizes
fixed. Preserve the individual trials and record concurrent builds.

## Archive actions in the Peel model

From the repository root, run the same command in each source snapshot
with a separate target directory. Preserve each binary and reverse run
order on the second of three trials. The example uses temporary synthetic
files and opens no windows.

```sh
set -eu
out=$(mktemp -d "$PWD/target/archive.XXXXXXXX")
export CARGO_TARGET_DIR="$out" CARGO_PROFILE_RELEASE_LTO=off
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --offline --locked --release -p bruhs-peel --example archive_cost
shasum -a 256 "$out/release/examples/archive_cost"
"$out/release/examples/archive_cost" | tee "$out/trial-1"
```

Each scale starts with one active thread and 100, 1,000 or 10,000 archived
threads, one message and one draft apiece. Each iteration loads the file,
opens the section, finds one accented title by project and title, changes
the query to find another, clears it and restores the final entry. Row
counts are asserted outside the timing boundary. Results use nearest-rank
p50 and p95 in nanoseconds over 41 samples following three warmups. The
last two columns are allocation calls and requested bytes at median time,
including temporary storage. The Rust global allocator counts requests
during each timed operation. It does not report retained memory or native
allocations. Loading includes the warm file read. Session actions exclude
persistent writes and native presentation. Use the native harness for
frame and CPU measurements.
