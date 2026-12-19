# Contributing

Issues and pull requests are welcome. Keep changes focused, run the gate,
and describe what you checked by hand.

## Layout

A Cargo workspace; run commands from the root with `-p <crate>` or from a
crate's directory. Types and pure logic shared across crates live in
`bruhs-models` (wasm-safe, no I/O); native app logic lives in `bruhs-core`.
See the crate table in the [README](README.md#architecture).

```bash
scripts/dev.sh                      # daemon + server + desktop, Ctrl-C stops all
cargo run -p bruhs-server           # API on :3001
cargo run -p bruhs-desktop          # native desktop app (Peel default)
cargo run -p bruhs-mobile           # mobile companion (Peel default)
scripts/mobile-ios.sh sim           # iOS simulator (Peel default)
cargo run -p bruhs-capture          # capture daemon on :3002 (macOS)
cargo run -p bruhs-mcp              # MCP server over stdio
cd site && npm test                 # landing page (Node 22.23.4+)
```

Peel is the default for both desktop and mobile clients. Peel can
[share project chats](crates/bruhs-mobile/README.md#read-project-chats-on-the-same-network)
with a phone on the same network or through the
[relay pilot](crates/bruhs-mobile/README.md#connect-away-from-home).
Use the GPUI fallback for linked drafts,
browser profile management, interactive widgets or the previous workspace.
[Preview](crates/bruhs-peel/README.md#preview-a-web-page) embeds web pages
on macOS and opens them in the external browser on Windows and Linux.
[Project boards](crates/bruhs-peel/README.md#project-boards)
use the same files in both clients. Close the other client before switching.
The [desktop history copy](crates/bruhs-peel/README.md#desktop-chat) is one-way.
Changes in Peel chat stay in its own checkpoint.

```sh
cargo run --locked -p bruhs-desktop --features gpui
cargo run --locked -p bruhs-mobile --features gpui
BRUHS_MOBILE_RENDERER=gpui scripts/mobile-ios.sh sim
```

## Commit subjects

Use an imperative summary with a type and an optional scope. For example,
`fix(core): preserve mail events with equal timestamps` or
`perf(desktop,models): reuse filtered diff rows`. Use `!` for breaking changes.
Move details to the body when the subject runs past 100 characters.

`python3 scripts/check_commit.py --history HEAD` reports on recent commits.
For opt-in feedback, add the following line to an executable local
`commit-msg` hook. Keep any existing hook commands.

```sh
python3 scripts/check_commit.py "$1"
```

The default gives advice. Add `--strict` to reject malformed headers and
unknown types locally. Length stays advisory. Git-generated merge, revert,
and autosquash subjects are accepted.

## Development builds

Ordinary builds and tests keep file names and line numbers for backtraces.
Use `RUST_BACKTRACE=1` to see them on a panic. For breakpoints that need
local variables or types, choose the full `debugger` profile.

```sh
cargo build --locked --profile debugger -p bruhs-desktop
cargo test --locked --profile debugger -p peel-ui --no-default-features --test runtime
```

The first debugger build compiles into `target/debugger/`. Switching back
to `cargo build` or `cargo test` reuses `target/debug/`. Leave incremental
compilation enabled for repeated edits and keep the same features.

Peel and its Bruhs views use 64 codegen units in development. To measure
the effect on the sidebar tests, warm both commands first, then alternate
equivalent small edits in `bruhs-peel` and time each rebuild.

```sh
cargo test --locked -p bruhs-peel --lib sidebar_streamed_markdown
cargo test --locked -p bruhs-peel --lib --target-dir target/profile-baseline \
  --config 'profile.dev.debug="full"' \
  --config 'profile.dev.package.peel-ui.codegen-units=256' \
  --config 'profile.dev.package.bruhs-peel.codegen-units=256' sidebar_streamed_markdown
```

Use Cargo's `--timings` to see which crates rebuild. Release settings and
platform linkers are unchanged.

## Focused Rust checks

With Python 3.11+ and cached Cargo dependencies, run these from the project root.

```sh
scripts/check.sh --changed                       # edits since HEAD, including untracked files
scripts/check.sh --affected --base origin/main --plan
scripts/check.sh -p bruhs-models --test coordination::board --json
```

The default checks dependency boundaries, formatting, new Rust comments,
strict Clippy and tests in the changed workspace crates. Use `--affected` to
include transitive dependents, including development and platform-specific
dependencies. Shared toolchain, manifest, lockfile or
vendored changes select all crates. `--base` compares the named revision directly
with the working tree. Repeat `-p` to select packages explicitly. `--test` filters
the whole selection by substring. A run with no passing tests fails.

`--plan` only lists commands. `--json` keeps progress on stderr. Each execution
saves logs and a report under `target/checks-*/`. Fix the first failed step and
rerun if the checkout changed. These offline Cargo checks leave site, Expo,
standalone benchmarks, tooling and platform validation to the merge gate.

### Concurrent checks

Overlapping `scripts/check.sh` and `scripts/engineering.py check` requests
with the same source, plan and environment share a running check and its
logs. Subsequent requests run fresh. A warning lists pending paths shared
by distinct checks. This describes check scope and does not lock edits.
Raw Cargo commands and the merge gate run independently.

```sh
scripts/check.sh --affected --snapshot --json
scripts/check.sh --isolated -p bruhs-mobile --test outbox_
scripts/check.sh --fast -p peel-ui --lib --test typing_coalesces --time-links --json
```

The normal build directory and one extra directory can run concurrently.
A single-package check can use the extra directory automatically when the
normal one is busy, the extra one is free, at least 32 GiB is available and
`CARGO_TARGET_DIR` is unset. Use `--isolated` to explicitly select the extra
directory even when another process is running Cargo outside the coordinator.
Other requests queue. The extra cache lives in `target/check-coordinator/build`.
The runner removes it before and after a run if it exceeds `BRUHS_CHECK_CACHE_GIB`
(default 16 GiB), and the target sweep removes it while it is idle, so a
killed run cannot leave it unbounded. Allow room for a larger peak during the build. Check runs also
sweep old `target/checks-*` and `target/coverage-*` folders and cap Cargo
`incremental/` (`BRUHS_TARGET_INCREMENTAL_GIB`, default 8 GiB) and `deps/`
(`BRUHS_TARGET_DEPS_GIB`, default 25 GiB) via `scripts/target_budget.py`
(`--dry-run` reports reclaimable space; `BRUHS_TARGET_SWEEP=0` disables it).

Use `--snapshot` during concurrent editing. It copies Git-visible files,
including staged and untracked work, into a temporary local repository and
uses the extra build directory. Ignored files and symlinks are unsupported.
Checks replan up to twice if the input changes before execution. Edits in
the tested copy still fail verification. A report with `checkout_changed`
set to true applies only to the recorded snapshot. The history command
skips priority reruns against the live checkout in this mode.

Reports include coordinator wait time and whether Cargo reported a lock.
Test steps split elapsed time at Cargo's finished-build message, so the
first interval includes Cargo waits and linking. On Unix, `--time-links`
also records elapsed time in observed `cc` link calls, counting overlapping
intervals once. These times overlap the build. Cached artifacts or other
linker drivers can leave the observed link count at zero.

### Feature-aware tests

Regular checks run default tests and discover testable targets whose
`required-features` are disabled by default. Each variant runs in a separate
Cargo invocation with default features disabled. In a checkout with Peel,
the matrix includes the desktop client, mobile reader with and without
actions, the headless framework and portable UI. Inspect the full list with
`python3 scripts/feature_tests.py --plan`.

`--changed` also checks alternative configurations of dependent packages.
Use `--affected` for their default tests too. Explicit `-p` limits selection
to the named packages unless combined with `--affected`. A substring filter
may match only an alternative target. Without a filter, each test command
must run at least one passing test. Reports count executions across
configurations, so the same test can contribute more than once.

### Replay UI interactions

Run `scripts/check.sh -p bruhs-ui --test interaction_replay` for the GPUI
desktop control. With Peel in the workspace, add `-p peel-ui` to run the
same [keyboard trace](bench/ui-replay/trace.rs) and the stream replay.
The headless Peel variant runs with native features disabled.

Each step checks both fields against the same expected accessible names,
values, UTF-8 selection ranges and focus. The desktop adapter sends keys
to GPUI and reads the field's AccessKit properties. The Peel adapter uses
the portable editor to supply the selection and follows session focus
requests. The stream test advances virtual time, splits wheel input across
a reply append and delivers a cancelled read after a replacement finishes.

Run `python3 bench/ui-replay/prove.py` with Peel present to test a regression.
It compiles the portable source in a temporary directory, verifies the
baseline, then replaces the request owner check with a key lookup. All three
replays must fail on the stale delivery. The checkout stays unchanged.

These synthetic tests need no accounts or display. Native text input,
screen reader announcements, platform scrolling and app lifecycle still
need platform checks. [BNLE-105](https://linear.app/bnle/issue/BNLE-105)
covers repeatable iOS companion tests with the mobile fixture.

### Fast test iterations

Use `--fast` between edits when you know the package and test name. It runs
only the requested `cargo test`, skipping architecture, formatting, comment
lint, Clippy and automatic feature variants. Run the
usual focused or affected checks when the change is ready for verification.

```sh
# Framework behavior without the native backends
scripts/check.sh --fast -p peel-ui --no-default-features --integration runtime --test viewport_scrollbar_reaches
# Library unit tests
scripts/check.sh --fast -p bruhs-models --lib --test coordination::board
# The Peel desktop binary without GPUI
scripts/check.sh --fast -p bruhs-desktop --no-default-features --features peel-client --bin bruhs-desktop-peel --test peel_project_panel
```

Choose one package with `-p` and a substring with `--test`. The filter alone
still builds the package's usual test targets. Add `--lib`, `--bin NAME` or
`--integration NAME` to narrow the build. For `tests/runtime.rs`, use
`--integration runtime`. Keep the same feature selection between edits so
Cargo can reuse the build. Use native features for platform behavior.

Integration tests in bruhs-core, -desktop, -mcp, -mobile-client, -models and
-server link as one binary per crate: add a file to `tests/it/` and a `mod`
line to `tests/it/main.rs`, and select it with `--integration it`. Each extra
binary costs a link and a reload of the crate's metadata on every rebuild.
Keep a test that changes process-wide state, such as environment variables,
in its own `tests/NAME.rs`. Crates without doctests set `doctest = false`;
`scripts/architecture.py` reports a doc example that would then not run.

For compile feedback on a debug build, `scripts/cranelift.sh build -p
bruhs-desktop` builds with the Cranelift code generator on nightly, in
`target/cranelift`. An edit to bruhs-models or bruhs-core then rebuilds the
desktop about twice as fast (16–18 s against 41 s, measured side by side on a
busy machine). Use it to see whether code builds, not to run tests or the app:
a caught panic is not caught under Cranelift on macOS, so tests that recover
from a panic fail.

Fast runs keep the offline lockfile, isolated server URLs, source checks
and zero-test failure. The report records skipped steps and Cargo's elapsed
time, including compilation. The same options work with
`python3 scripts/engineering.py check` and its `--watch` mode.

### New Rust comments

Express implementation intent in names, types, assertions and regression tests.
For example, give each cut in a backup stream its own named test. New standalone,
trailing and block comments in first-party Rust fail the check, including private
docs, commented-out code, TODOs and `WHY:` notes. This includes tests. Keep
public API docs, legal notices and `// SAFETY:` explanations immediately above
unsafe operations. Clippy still checks for missing safety explanations.

```sh
# Populate the offline parser cache once if needed.
cargo fetch --locked --manifest-path tools/rust-comments/Cargo.toml
python3 scripts/rust_comments.py
python3 scripts/rust_comments.py --base HEAD~3
```

The lint compares the working tree, including untracked files, with the parent
of the commit that introduced the lint. Earlier comments can stay. To select a
different comparison, pass `--base REV` to the lint, `scripts/check.sh` or
`scripts/gate.sh`. Choose a revision before the changes under review. A shallow
checkout needs that revision locally and an explicit base. Focused checks with
`-p` limit comment checks to the selected packages. Both gate modes and CI
check the whole repository, including benchmarks and tools.

## Rust regression checks

Keep the shared models free of native I/O. The architecture check reads Cargo
metadata for all platforms and features, including renamed dependencies.
Classify new crates in `scripts/architecture.py`. Development dependencies can
use test fixtures. The Peel framework must build and test without Bruhs or
GPUI, including indirect dependencies. The architecture check walks the
all-feature dependency trees for Peel and the shared models separately.
Clippy also checks native types and filesystem calls in models, including
renamed imports. Pass data or a stream to shared code and keep file access
in a native adapter.

Mobile commands need a durable reservation before native dispatch. Only
the authorized callback sees the action. Return `MobileDispatch::Applied`,
`MobileDispatch::Queued` or a mobile error. Send the resulting completion
back through the broker. The session stays pending until the catalog writer
saves the outcome. An abandoned ticket becomes unconfirmed and cannot
replay the operation. Exercise these boundaries with synthetic devices,
including a failed save, a revoked permission and an exact retry.

```sh
python3 scripts/architecture.py
python3 -m unittest discover -s scripts -p test_boundaries.py
scripts/check.sh -p bruhs-core --test mobile::
```

For changed-line coverage install `rustup component add llvm-tools-preview`.
The optional command below instruments the package's library and binary unit
tests in a separate target directory. It reports lines missed and lines LLVM
could not map separately, including edits in tests. Choose a package with Rust
edits. Use `--test SUBSTRING` for focused feedback or `--require-covered` to
fail on missed mapped lines. An empty test or measurement fails.

```sh
python3 scripts/changed_coverage.py -p bruhs-models --base HEAD
python3 scripts/rust_regressions.py
```

The second command copies workspace sources into a temporary directory and
introduces one bug at a time. Each designated regression test must pass on
the original and fail on the corresponding fault. Stale fault sites, compiler
errors, timeouts and unrelated failures earn no credit. See
`target/regressions-*/report.json` and `target/coverage-*/report.json`.

### Prove a Rust fix

Use `python3 scripts/engineering.py prove` with an exact libtest name and a
distinctive fragment of the expected panic. By default it compares `HEAD`
with the current Git-visible files, including staged and untracked work.
Use `--base` and `--fixed` to replay committed revisions. This example
reproduces a calendar conflict where accepting the provider's event kept
the local edit time of 150 instead of the provider time of 120.

```sh
python3 scripts/engineering.py prove -p bruhs-models \
  --base 3d6f9ffe7^ --fixed 3d6f9ffe7 \
  --test-file crates/bruhs-models/src/models/scheduling.rs \
  --test models::scheduling::tests::remote_resolution_survives_restart_and_does_not_look_like_a_local_edit \
  --expect 'left: 150'
```

Each side uses a private checkout and a fresh build directory. Run only
trusted revisions with the locked dependencies already cached. The runner
copies the proposed `#[test]` function into the original file's existing
module. New helpers or changed APIs may prevent it from compiling. For a
standalone integration test, pass `--integration NAME` and the target file
under the package's `tests/` directory. The runner copies that whole file.
Library tests are the default. Use `--bin NAME`, `--features LIST` and
`--no-default-features` for other configurations.

Exactly one named test must fail with the expected panic and then pass.
Passing both times is `ineffective`. Missing, ignored or extra tests,
unrelated failures, compilation errors and timeouts are `inconclusive`.
Use `--timeout SECONDS` to adjust the 900-second limit per Cargo test.
Optionally add `--mutate PATH:LINE` to flip one supported production
operator in the proposed copy. The same test must catch that edit with
the expected panic too. Only `passed` exits zero.

The printed report in `target/engineering/prove-*/` records the revisions,
pending state, test hash, command, counts, outcomes and log paths. The
summary appears in local engineering history. Check the logs before
deciding that the failure explains the reported bug.

### Local repair exercises

Use the seeded faults for a local repair exercise. Choose `calendar`, `workspace`,
`request`, `specification` or `wav`. The calendar exercise is based on the
conflict fixed in 3d6f9ffe. The other cases exercise review and audio invariants.

```sh
python3 scripts/rust_regressions.py --prepare calendar target/calendar-task
# Follow target/calendar-task/TASK.md in the new directory.
python3 scripts/rust_regressions.py --grade calendar target/calendar-task
```

The prepared copy omits that module's tests. Grading takes only the requested
source file, restores the original tests and runs the module in a fresh copy.
Only grade trusted changes. Compiling and running a submission executes local
code. These commands use cached dependencies and never call an AI provider.

The workspace tests kill disposable child processes at checkpoints in mail
dispatch, backup file placement (Unix), capture and mobile command reservation.
The parent checks recovery using synthetic data. The Workbench fixture also
kills an isolated server mid-turn. These checks cover process loss, not power
loss or real provider delivery.

## Local engineering history

Use a trusted checkout with Python 3.11+ and the existing Cargo cache. These
opt-in tools execute repository code. Run from the repository root.

```sh
python3 scripts/engineering.py check -p bruhs-models --test coordination::board
python3 scripts/engineering.py check --affected --watch
python3 scripts/engineering.py repeat -p bruhs-models --test logic::wav::tests::malformed_stream_reports_one_error_then_ends_until_seek --runs 10
python3 scripts/engineering.py mutate -p bruhs-models --base HEAD --limit 10
python3 scripts/engineering.py dependencies
```

The watcher selects packages from Git-visible edits, including agent edits,
after a quiet second. Stop it with Ctrl-C. Shared inputs can select the
whole workspace. For an unfiltered check it retries up to five previously
failing names from single-package runs before running the selected suite.
Changes during a live run invalidate its result.

### Investigate an intermittent test

In **Workbench → Tasks → Checks**, copy the isolated command from a failed
or flaky entry. Use the recorded commit and pending state. For example,

```sh
python3 scripts/engineering.py repeat -p bruhs-core --lib --isolated --runs 5 --test mobile::server::tests::shutdown_releases_the_phone_listener_before_returning
```

`repeat` requires one exact test name. Select `--lib`, `--bin NAME` or
`--integration NAME` if it occurs in more than one target. It accepts the
same feature flags as a fast check. `--isolated` gives every attempt a fresh
copy of Git-visible files, a private temporary directory and one test
thread. Cargo's build cache is shared. External services and system
resources such as TCP ports still need isolated fixtures.

History compares named tests in the same binary, package selection,
feature configuration, host OS, architecture and Cargo build target. It
checks up to 100 recent reports per kind for the exact commit and pending
hash. Reports without this information are excluded. A mix of passes and
failures is flaky, even if every attempt in the latest repeat passed.
Consistent failures stay failed. A timeout (`--timeout`, 900 seconds per
attempt by default), build or harness error, ambiguous name or zero
matches makes a repeat invalid. All three nonpassing outcomes exit nonzero.

The report records the commands and individual outcomes. The first
failing test log is copied to `first-failure.log` beside it. Local
history includes focused `engineering.py check` runs, their feature
variants, `repeat` runs and the gate's workspace test step. A diagnostic
rerun never replaces the gate's original evidence or authorizes a release.

Mutation checks flip supported operators on changed Rust lines in an
isolated copy. Inspect each diff. The scanner uses line patterns, skips
test files and stops at the first inline test section. A passing baseline
is mandatory. A surviving edit or unusable test run exits nonzero. Increase
the limit to sample more sites. The dependency report lists duplicate
versions, requested features and possible unused dependencies. Review
macros, conditional builds and feature-only dependencies by hand.

Start the development stack with `scripts/dev.sh` and open **Workbench →
Tasks → Checks**. Refresh to see the last 30 local summaries. Only a server
launched with `BRUHS_ENGINEERING_DB` exposes this read-only view. The sharing
listener has no history route. Full logs, file snapshots and JSON evidence
stay in the ignored target directory. Keep them private. The SQLite index
is at `target/engineering/history.sqlite3`. The two short hashes identify the
commit and pending state. A historical pass applies only to its recorded
source. The merge gate remains authoritative.

Before a risky edit run **python3 scripts/engineering.py checkpoint**.
Use **python3 scripts/engineering.py restore checkpoint-ID** with the printed
ID. Recovery creates a verified, separate copy in `target/engineering/restore-*/files`
and preserves any newer working edits. Compare and recover the needed files
manually. These copies include Git-visible regular files, including untracked
ones. Ignored files, Git metadata and staging state are excluded. Symlinks
are refused. Cargo clean removes local history and checkpoints.

### Optional Rust diagnostics

```sh
rustup toolchain install nightly --profile minimal --component miri,rust-src
cargo +nightly miri setup
cargo fetch --locked --manifest-path tools/stream-loom/Cargo.toml
python3 scripts/engineering.py deep
```

The offline run checks a review serialization snapshot, runs 4,096 generated
WAV truncation and header cases, explores the production stream slot under
Loom and runs two focused tests under Miri. Loom lives in an isolated test
workspace. The product toolchain stays pinned. On macOS changed-line coverage
uses continuously written LLVM profiles so killed crash fixtures count.
Add the --workbench flag for bruhs-core or bruhs-server to also exercise
the real review API, temporary Git checkout and simulated provider.

To include the actual live worker on a machine with Whisper Base English,
set BRUHS_TEST_WHISPER_BASE_EN to the absolute path of the local model and
BRUHS_TEST_SPEECH_WAV to an absolute path to a synthetic 48 kHz mono 16-bit
WAV longer than 12 seconds, with English speech in its last ten seconds.
The worker test runs without a microphone or model download.

```sh
python3 scripts/changed_coverage.py -p bruhs-capture --base HEAD~1 \
  --also-ignored live_transcribe::tests::live_worker_emits_a_partial_from_the_tail_of_a_real_wav
```

Choose a base revision that precedes the capture changes. The additional
test must run exactly once and pass.

### Local AI repair campaigns

```sh
python3 scripts/rust_campaign.py --model LOCAL_TAG --repeats 2 --seed 104
```

Choose an installed local Ollama tag. Repeat `--model` for a paired comparison.
The driver contacts loopback only and sends a Rust excerpt plus a shuffled
menu of single-line edits. Run only with a trusted local model server.
Each fault must first fail its designated test and the original must pass.
The model never sees the tests. An edit must pass the module tests. The
runner reuses results for identical candidate bytes within the same case,
restores the temporary source after grading and never applies model output
to the checkout.

Each task uses the same menu and author seed across four workflows. Basic
gets the task alone. Guided adds boundary and preservation instructions.
Verified adds at most one retry after a rejection. Reviewed adds a fresh
context using the same model and retains an already passing proposal if
the reviewer regresses it. This measures constrained repair choices. It
cannot establish general coding ability or independent human approval.

Inspect `report.json` and `trials.jsonl` for model digests, per-task and
workflow results, chosen edits, grades, false claims, tokens and inference
time. Local inference has no provider fee. Record hardware and energy costs
separately if needed. Use held-out tasks before changing a default model.

For [held-out multi-file repairs](bench/repairs/README.md), start with
`python3 scripts/rust_campaign.py held-out --verify`. It reproduces three
historical bugs, checks the reference fixes and exports the author tasks.
Use `held-out --submission FILE` to grade recorded answers offline. Live
inference requires explicit approval and `--approve-live`.

### Performance checks

Run on a quiet host with the pinned toolchain. Each run prints a path under
`target/engineering/perf-*/`. Keep these hardware-specific measurements local.
The report includes the source revision and pending changes digest, raw
samples, medians, build identity, thresholds and a `reproduce` command.

```sh
python3 scripts/engineering_perf.py hotpaths
python3 scripts/engineering_perf.py peel
python3 scripts/engineering_perf.py peel --prove
python3 scripts/engineering_perf.py desktop
python3 scripts/engineering_perf.py server --samples 5
python3 scripts/engineering_perf.py server --samples 5 --baseline perf-ID --max-slowdown 20
```

`hotpaths` runs six optimized Bruhs model benchmarks. `desktop` measures
headless GPUI actions. `server` measures elapsed time to a successful local
Workbench API response and resident memory at readiness, including polling
and startup I/O.

The [Peel probe](bench/ui-replay/perf.rs) builds the headless library and a
chat workload with optimized rustc and no native features. Each process warms
each batch once, then records batch latency and Rust allocation calls
(including zeroed allocations and reallocations).

| Batch | Work per measurement |
| --- | --- |
| Launch | Initialize and drop 512 chat sessions with a transcript and composer |
| Editing | Apply 1,024 Unicode edits with undo history and update the draft |
| Scrolling | Resolve 65,536 visible ranges across 10,000 variable-height rows |
| Streaming | Start a chat session and dispatch 1,024 reply chunks |

These measurements exclude native rendering, process startup, OS allocations
and provider latency. For a positive control, `peel --prove` runs the same
binary again with a 50 ms delay in editing. It succeeds only if the normal
comparison detects an editing slowdown. Proof runs cannot become baselines.

#### Local gate budgets

The full gate runs `hotpaths` and `peel` with five samples each. Warm scrolling
must always allocate zero times. Other metrics start in reporting mode.
To enforce a local baseline, use the directory ID from a stable run for the
same suite. The confirmation repeats the measurements before adopting it.

```sh
python3 scripts/engineering_perf.py hotpaths --baseline perf-ID --pin
python3 scripts/engineering_perf.py peel --baseline perf-ID --pin
```

Both runs need five or more samples and must agree within budget. A successful
confirmation writes the original ID to `target/engineering/budget-hotpaths`
or `target/engineering/budget-peel`. The gate never advances a pin. Repeat the
two runs to replace a pin after a host, toolchain, workload or build settings
change. Removing the corresponding pin restores reporting mode.

A regression must exceed both 20% and an absolute floor of 0.05 ms for
action batches, 5 ms for server startup or 1 MiB for resident memory.
Allocation counts have no absolute tolerance. Timing noise uses the spread
after trimming one fifth of samples at each end, rounded down. A spread
above both 10% of the median and the absolute floor flags the metric.
Any variation in allocation counts is flagged. The gate reports noise
separately. For a noisy metric, it only reports a regression if the best
new sample exceeds the worst baseline sample by the full budget. Repeat
inconclusive runs on an idle machine.

Missing measurements, incompatible pinned baselines, changed sources during
a run and stable regressions fail the step. A checkout without Peel source,
manifest dependency or pin records an explicit skip. The gate report lists
skips and noise under `optional_skips`. See the step logs for run paths.

## The gate

Run `scripts/gate.sh` before merging to `main`. Logs go to
`target/gate/run.*/<step>.log`. Install the pinned Rust toolchain and its targets,
Python 3.11+, Node 22.23.4+ and npm. Run `npm ci` in both `site` and
`mobile-expo`. Both modes need cargo-hakari; the full run also needs ShellCheck,
actionlint and cargo-deny.
Missing required checks fail the gate.

| Both modes | Coverage |
|---|---|
| `architecture`, `hakari`, `fmt`, `rust-comments`, `clippy`, `clippy-peel`, `test` | Dependency boundaries, the workspace-hack's feature list (`cargo hakari generate && cargo hakari manage-deps` after changing dependencies), workspace formatting, new Rust comments, all-target/all-feature Clippy with warnings denied, plus Clippy on the default (Peel) desktop client's tests, locked default-feature tests across the workspace |
| `feature-tests` | Alternative Rust targets and portable UI tests, with each feature combination isolated |
| `wasm-check` | Models and backup on wasm32-unknown-unknown |
| `node-install`, `site-test`, `site-types`, `mobile` | Installed versions against both lockfiles, site build and tests, Expo reference tests, TypeScript checks for both |
| `crate-node-tests` | Node tests beside the crates (`crates/*/tests/*.test.mjs`) for the scripts the server and desktop serve |
| `mobile-targets` | iOS simulator lint including available Peel reader variants, and Android checks when the corresponding Rust targets are installed. Check this log for skips. Android requires the NDK. |
| `bench-check`, `bench-integrity`, `bench-extra`, `script-tests` | Task fixture self-checks, Python benchmark and tooling suites, embedded notice versions |

| Full run only (omitted by `--quick`) | Coverage |
|---|---|
| `shellcheck`, `actionlint`, `inventory` | Tracked shell scripts at warning severity, workflow lint, performance action discovery |
| `regressions` | Offline Rust fault injection with named failing tests |
| `perf-models`, `perf-peel` | Bruhs hotpaths and headless Peel performance budgets |
| `bench-projects`, `workbench-flow` | Locked metadata for standalone crates, unit tests for SSE, transcription and native parity, isolated server acceptance with a synthetic provider |
| `desktop-release`, `rustdoc`, `deny` | Release check, workspace docs with warnings denied, dependency policy |
| `npm-audit` | Registry checks for both npm lockfiles. High or critical reports fail the gate. |

Each gate prints its report path. The JSON records the Git revision, pending
changes digest, tools, step results and durations, Rust test count and optional
mobile skips. The full gate also checks review freshness on a temporary Git
project using a synthetic provider. The workbench gate keeps reports, hashes
and failed binaries. Standalone campaigns retain the executable by default. For low disk usage, set
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`
before building. Switching profiles can cause a rebuild.

GitHub Actions runs manually. Its Linux and macOS jobs select platform-specific
packages and features. The local gate covers additional packages and tooling.

After dependency updates, refresh the embedded Settings catalog with
`scripts/third-party-licenses.sh target/THIRD_PARTY_LICENSES` and copy
the resulting ZIP to `crates/bruhs-desktop/assets/THIRD_PARTY_LICENSES.zip`.
Review the changed components before committing.

## Code rules

- Lints live in the root `Cargo.toml`. Suppress one with
  `#[expect(lint, reason = "…")]`, never a bare `#[allow]`.
- Every `unsafe` block has a `// SAFETY:` comment.
- Numeric `as` casts that can truncate, wrap, drop a sign or lose precision
  fail the gate. Use `From`/`TryFrom`, `EpochMs` for timestamps, or
  `bruhs_models::num` (`to_f64_lossy`, `to_u32_saturating`, …) when rounding
  is the intent.
- Dependencies must pass `cargo deny check` under the license allowlist
  and advisory policy in [deny.toml](deny.toml). The list includes MPL-2.0.
  The advisory policy has no exceptions. Check the resolved tree for
  all targets when updating platform dependencies.
- The site temporarily overrides css-what under SVGO. Remove that override
  when SVGO and css-select both resolve a fixed parser (8.1.0 or later).
  Run `npm audit` from both `site` and `mobile-expo` after dependency updates.

## Design rules

bruhs uses the [bruhs design system](https://design.bruhs.dev/llms.txt).

- All-mono type (Monaspace), warm dark neutrals, fruit-named tokens and
  radii.
- No drop shadows, glass or gradients: elevation is a tone step plus an inset
  ring.
- Persimmon is the brand and the call to action; blueberry marks selection
  and information; neutrals carry the chrome.
- Keyboard-native, pointer-complete: repeated workflows get shortcuts, and
  every control still has a clear, accessible pointer target.
- Make state, feedback and recovery explicit; never report a save that did
  not happen.

The optional native presets use the [Bruhs design tokens](https://github.com/bruhs-dev/bruhs/tree/03fae952315698d004b3e1d177f0c3c05528215f/packages/ui).
With Node 22.18 or later and a checkout of that revision, run
`node scripts/theme-presets.mjs <bruhs-checkout>/packages/ui --check`.
Omit `--check` to regenerate `crates/bruhs-ui/src/theme/presets.rs`.
The Rust build uses the checked-in values. The default palette and saved
custom themes are independent of this generator.

In the desktop theme editor, add this to **Custom CSS** to use Bruhs color
roles. Put the opt-in inside `:root.dark` or `:root:not(.dark)` to limit
it to one mode.

```css
:root {
  --bruhs-palette: roles;
  --role-accent: #015947;
  --role-accent-fill: #003a33;
}
:root.dark {
  --role-accent: #7cfacd;
  --role-accent-fill: #37c99b;
}
```

The editor reads these root properties after resolving each mode.

| Bruhs property | Native color |
| --- | --- |
| `--role-canvas` | Workspace background |
| `--role-surface` | Sidebar |
| `--role-surface-card` | Raised panel |
| `--role-text` | Main text |
| `--role-text-secondary` | Muted text |
| `--role-text-tertiary` | Supporting labels |
| `--role-accent` | Focus |
| `--role-accent-fill` | Primary action |
| `--role-accent-soft-text` | Emphasis text |

Use color literals or `var()` references to values defined in the theme.
The editor does not load web stylesheets. Each missing or invalid role
falls back to the existing CSS and saved swatch. The original `--accent`
still controls the accent surface. Removing the opt-in restores the
original bindings without rewriting the saved colors.

Motion:

- Typing, keyboard actions, search updates, streaming text and long lists
  are immediate, with no staggered delays.
- Stagger only small, occasional group reveals: 30–40 ms between groups,
  about 120 ms of accumulated delay at most, the whole reveal within 300 ms.
- Control transitions take 120–200 ms, share one easing and stay
  interruptible. No action or focus target waits for decoration.
- Respect reduced motion on both surfaces: drop spatial motion, staggering
  and decorative loops, keep state and feedback readable.

## Benchmarks

`scripts/task-bench.sh` runs coding and chat tasks through bruhs and other
agent CLIs and records pass/fail and tokens; `scripts/token-bench.sh`
measures per-turn overhead. Both spend real tokens. See
[bench/README.md](bench/README.md) and [bench/RESULTS.md](bench/RESULTS.md).

## Changelog

User-facing changes go under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md)
([Keep a Changelog](https://keepachangelog.com/en/1.1.0/): Added, Changed,
Fixed…), written for people who use bruhs rather than for its code. The site
builds [bruhs.ai/changelog](https://bruhs.ai/changelog) from it on every deploy
of `main`.

## Releases

To cut a release:

1. In `CHANGELOG.md`, rename `## [Unreleased]` to `## [<version>] - <date>`,
   add a fresh empty `## [Unreleased]`, and update the links at the bottom.
2. Commit and push `main`. On the signing Mac, run `scripts/gate.sh` on the
   clean release commit, then `python3 scripts/gate_evidence.py verify`. The latest
   full run must pass on that exact clean commit with the same tool versions.
   A new full run supersedes the old result immediately. Quick runs stay separate.
   This local check catches mistakes. Anyone who controls the checkout can edit
   its evidence.
3. Run `gh workflow run release-native.yml --ref main -f version=<version>`. Wait for the Windows and Ubuntu jobs and note the workflow run ID.
4. From a clean checkout of the same commit on the signing Mac, run `scripts/release.sh <version> <run-id>`. The packaging step needs `dpkg-deb` (Homebrew package `dpkg`).

The release script checks the native binaries' commit and version, bundles the license notices, and signs and notarizes the Mac app. It stages the Mac disk image and updater ZIP, signed Windows installer, Ubuntu package, and SHA-256 checksums in a draft before publishing the tag. Release notes come from the dated changelog section.

- `scripts/bundle-macos.sh <version>` alone builds an ad-hoc-signed
  `dist/Bruhs.app` to try locally; `--sign` adds the Developer ID signature
  and `--notarize` Apple's notarization.
- The disk image opens on a Bruhs install window that
  `packaging/macos/make-dmg.sh` lays out through Finder, so the first build
  asks to let the terminal control Finder. Its art,
  `packaging/macos/dmg-background.tiff`, comes from
  `site/brand/dmg.html` via `site/brand/render.sh --art-only`. The icon
  positions in both files have to match. The same command also exports
  the Windows finish page sidebar (`packaging/windows/Wizard.bmp`) and
  the site's social card. It needs Node, Chrome and ImageMagick.
- Signing uses the first "Developer ID Application" identity in the keychain
  (`BRUHS_SIGN_IDENTITY` overrides). Notarization uses the notarytool
  profile `bruhs-notary` (`BRUHS_NOTARY_PROFILE`); create it once with
  `xcrun notarytool store-credentials bruhs-notary --apple-id … --team-id …
  --password <app-specific>`.
- The bundle carries `Contents/Resources/THIRD_PARTY_LICENSES`, written by
  `scripts/third-party-licenses.sh` (needs
  `cargo install --locked cargo-about --features cli`). The same command writes
  `THIRD_PARTY_LICENSES.zip` for the Settings browser. When dependencies or bundled
  assets change, copy that archive into `crates/bruhs-desktop/assets/` for source builds.
- `BRUHS_RELEASE_VERSION`, set by the bundle script, makes a build a release:
  it then updates from GitHub releases instead of git.
- gpui's `sum_tree` depends on zed's GPL-3.0 `ztracing`; the workspace patches
  it to the no-op `third_party/ztracing-noop` so the shipped binaries stay
  MIT.

## Logos and icons

Keep Bruhs logos and icons in SVG and use the SVG directly wherever supported.
Generate required platform formats from those sources. The site and in-app
mark come from `node site/brand/logo.mjs`. All launcher sizes and the favicon
use the same 640-dot B Clean artwork in `packaging/icons/master.svg`.

After changing the launcher SVG, regenerate the tracked exports from the repo
root with librsvg and ImageMagick installed. The Mac command also needs iconutil.

```sh
bash packaging/macos/make-icon.sh
bash packaging/windows/make-icon.sh
bash packaging/icons/render-mobile.sh
sh site/brand/render.sh --icons-only
```

Linux packaging installs a scalable SVG and fixed-size PNGs. The tasks web
app serves the master SVG with a PNG fallback. Keep mobile artwork square
and opaque so the system can apply its own mask.

## Third-party code

- gpui comes from upstream [zed](https://github.com/zed-industries/zed), pinned
  to one rev, with no patches.

### Unicode data for linked drafts

The native and web parsers use the same Unicode 17.0 data and rules. Expo
uses the web parser. A linked draft keeps spelling as written: the parsers
never normalize it. They remove hidden characters, and the draft preview
warns about every removal, except in these contexts:

- **Presentation selectors** (U+FE0E, U+FE0F) stay once, after a base listed in
  [emoji variation sequences](https://www.unicode.org/reports/tr51/).
- **ZWNJ** (U+200C) stays in the [UTS #39](https://www.unicode.org/reports/tr39/#Joining_Controls)
  §3.1.1.1 contexts A1 (`$LJ $T* ZWNJ $RJ`, by Joining_Type) and A2
  (`$L $M* $V $M₁* ZWNJ $M₁* $L`, after a virama). Persian, Urdu and
  Malayalam spell words with it.
- **ZWJ** (U+200D) stays between neighbouring bases found in recommended
  emoji ZWJ sequences, in UTS #39 context B (`$L $M* $V $M₁* ZWJ`, not followed
  by a dependent vowel), and in its advanced form `$L ZWJ $V $L` (Bengali
  ra-phala). Sinhala and Indic conjuncts need it.
- **Tag characters** stay only as an exact `RGI_Emoji_Tag_Sequence`: the
  England, Scotland and Wales flags. Other subdivision flags show as a black
  flag, and tags elsewhere are removed, so they cannot carry hidden text.

A joiner's context must use one script, ignoring Common and Inherited
characters (Script_Extensions decides). The following character counts for
context B. Each rule reads the original neighbours, and every character in
the context must be one the parser keeps. A second joiner, or a removed
character, beside a joiner therefore removes it too: at most one join control
stays per position, and removing hidden text cannot create a join. Parsing a
cleaned draft again gives the same text without a warning.

These stay removed, with the warning:

- **VS1–VS14** (U+FE00–U+FE0D), **Mongolian FVS1–4 and MVS**, and
  **ideographic variation selectors** (U+E0100–U+E01EF). Any selector after
  any base would reopen the variation-selector smuggling channel. Ideographic
  variation sequences are registered in the IVD, which is outside the UCD and
  has its own terms. The Mongolian and CJK cases wait for a language review.
- Bidi marks, CGJ, Hangul fillers and the rest of Default_Ignorable_Code_Point.

Download the pinned Unicode 17.0 files into one directory, keeping their names.

- [DerivedCoreProperties.txt](https://www.unicode.org/Public/17.0.0/ucd/DerivedCoreProperties.txt),
  [Scripts.txt](https://www.unicode.org/Public/17.0.0/ucd/Scripts.txt),
  [ScriptExtensions.txt](https://www.unicode.org/Public/17.0.0/ucd/ScriptExtensions.txt),
  [PropertyValueAliases.txt](https://www.unicode.org/Public/17.0.0/ucd/PropertyValueAliases.txt)
  and [IndicSyllabicCategory.txt](https://www.unicode.org/Public/17.0.0/ucd/IndicSyllabicCategory.txt)
- [DerivedJoiningType.txt](https://www.unicode.org/Public/17.0.0/ucd/extracted/DerivedJoiningType.txt),
  [DerivedCombiningClass.txt](https://www.unicode.org/Public/17.0.0/ucd/extracted/DerivedCombiningClass.txt)
  and [DerivedGeneralCategory.txt](https://www.unicode.org/Public/17.0.0/ucd/extracted/DerivedGeneralCategory.txt)
- [emoji-variation-sequences.txt](https://www.unicode.org/Public/17.0.0/ucd/emoji/emoji-variation-sequences.txt)
- [emoji-sequences.txt](https://www.unicode.org/Public/17.0.0/emoji/emoji-sequences.txt)
  and [emoji-zwj-sequences.txt](https://www.unicode.org/Public/17.0.0/emoji/emoji-zwj-sequences.txt)

Run `python3 scripts/prompt_unicode.py <directory> --check` with the project
Rust toolchain. Omit `--check` to regenerate both modules. For a new release,
review the changed sequences, update the digests and [Unicode notice](third_party/unicode/LICENSE),
and refresh the packaged catalog. The generated tables never rely on the
JavaScript engine's `\p{}` classes, which lack Joining_Type, combining class
and Indic categories and follow the host's Unicode version. Check the
[shared cases](crates/bruhs-models/tests/fixtures/prompt-links.json) through
all three entry points.

```sh
scripts/check.sh -p bruhs-models --test prompt_link
node --test site/test/promptLink.test.ts mobile-expo/test/promptLink.test.ts
```

### Dictation language hints

Keep the saved language when the destination changes. Settings and the
capture service use `Provider::accepts_language` to choose what to send.
For a new route, test the outgoing request with the loopback fixture in
`bruhs-capture`. Use `scripts/check.sh --affected --test cloud_speech`.

- The [local Whisper inventory](https://github.com/openai/whisper/blob/main/whisper/tokenizer.py)
  supplies the picker names and codes. Exclude its historical Javanese
  token `jw` from ISO 639-1 hints. Leave Filipino and Norwegian Bokmål
  distinct from Tagalog and Norwegian.
- [OpenAI](https://developers.openai.com/api/docs/guides/speech-to-text#supported-languages)
  accepts an array of candidate languages. Offer two-letter hints and the
  documented Cantonese code `yue`. A code can still be rejected.
- [Grok](https://docs.grok.com/developers/model-capabilities/audio/speech-to-text#supported-languages)
  publishes separate lists for language hints and number formatting.
  Review both when changing the fixed model.
- [OpenRouter](https://openrouter.ai/docs/guides/overview/multimodal/stt)
  accepts a two-letter hint. Keep zero data retention enabled. Intersect
  the picker with published coverage for [Cohere Transcribe 2](https://docs.cohere.com/docs/transcribe),
  [Parakeet v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3),
  [Nova-3 monolingual](https://developers.deepgram.com/docs/models-languages-overview)
  and [Qwen3 ASR](https://huggingface.co/Qwen/Qwen3-ASR-1.7B).
  Whisper v3 uses the shared two-letter set. Models without a reviewed
  list use that same set as best-effort hints. A provider can ignore a
  hint. Do not automatically resubmit a recording on failure.

Check routed model revisions individually. Use the file transcription
table for [Voxtral 3](https://docs.mistral.ai/studio/audio/specs-and-limits/languages),
the separate inventories for [MAI 1.5](https://microsoft.ai/pdf/MAI-Transcribe-1.5-Model-Card.PDF)
and [MAI 2 and 2.5](https://learn.microsoft.com/en-us/azure/ai-services/speech-service/mai-transcribe),
and the published sets for [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra)
and [Universal 3.5 Pro](https://www.assemblyai.com/blog/multilingual-transcription).
For [Nemotron Transcribe](https://huggingface.co/nvidia/NVIDIA-Nemotron-3.5-Transcribe-30B-A4B-FP8)
require an ASR checkmark. For [Nemotron streaming](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)
exclude locales requiring fine-tuning.

### Pairing QR verification

Check changes to the [encoder](crates/bruhs-models/src/qr.rs) against
[DENSO WAVE’s capacities](https://www.qrcode.com/en/about/version.html)
and the [error correction block groups](https://www.thonky.com/qr-code-tutorial/error-correction-table).
The desktop pairs at Medium or stronger. Verify all four levels because
the encoder may raise the level when the payload fits.

```sh
charts=$(mktemp -d)
for range in 1_10 11_20 21_30 31_40; do
  name="versionPage${range}.html"
  curl -fsSL "https://www.qrcode.com/en/about/versionPage/$name" -o "$charts/$name"
done
curl -fsSL https://www.thonky.com/qr-code-tutorial/error-correction-table -o "$charts/blocks.html"
uv run --script scripts/verify_pairing_qr.py "$charts"
```

The script compiles a temporary copy with `rustc`. It checks the block
layout and three mode limits for every version and level. ZXing-C++ reads
the full byte payloads and a synthetic link before and after one module
is flipped. The decoder is a test dependency only. Keep the five files for
offline reruns with `uv run --offline`. Use a real device separately to
check the rendered code, scaling and camera focus.
