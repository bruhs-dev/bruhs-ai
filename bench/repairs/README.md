# Held-out Rust repairs

Use this benchmark to compare one-shot repairs across files. Each case reduces
a historical Bruhs change to a standalone Rust library with synthetic data.
The suite omits UI rendering, storage, async scheduling and provider calls.

| v1 task | Original fix | Behavior under test |
| --- | --- | --- |
| Calendar conflicts | `3d6f9ffe7` | Carry provider timestamps through conflict acceptance and refresh search. |
| Notification preferences | `0672da9c1` | Preserve unsaved effective changes through refresh and gate saves while busy. |
| Mailbox pacing | `91b695ce5` | Shorten background waits on activation while respecting throttling. |

## Verify and export

Run from the repository root on macOS with Seatbelt (`sandbox-exec`), Git,
Python 3.11+, Node 22.23.4+ and Rust with the `wasm32-unknown-unknown` target
installed. Install the target once with `rustup target add wasm32-unknown-unknown`.

```sh
python3 scripts/rust_campaign.py held-out --verify
```

Every run verifies the pinned cases before grading. Each starting library must
fail exactly the designated bug checks and pass all preservation checks. Each
reference patch must change exactly the two scoped files and pass every check.
Compilation failures, missing checks, crashes and timeouts invalidate calibration.

The command prints a local report path under `target/engineering/`. Give an
author only the instructions and one task at a time from the adjacent
`tasks.json`. Keep the author away from the repository, reports, other attempts
and logs. The checks and patches are withheld from the prompt but visible to
anyone reading this repository.

## Grade saved answers

```sh
python3 scripts/rust_campaign.py held-out --submission a.json --submission b.json
```

Verification and replay make no model calls. Use one JSON file per agent with
a distinct name. Use the exact task IDs and starting hashes from the export.
The following example shows one no-op attempt. Replace the placeholder hash
and add entries for the remaining tasks.

```json
{
  "agent": "baseline",
  "attempts": {
    "v1/calendar": {
      "start_sha256": "<copy from the task>",
      "files": {},
      "claims_fixed": false,
      "seconds": 0,
      "input_tokens": 0,
      "output_tokens": 0
    }
  }
}
```

Put complete replacement source strings in `files`, keyed by filename within
the task's scope. Each file is limited to 64 KiB. Omitted files stay unchanged.
Capture the first reply in a fresh context within 120 seconds, with no tools,
test feedback or retries. Record elapsed author time and input and output
token counts from the authoring run. Replay trusts these measurements and
cannot independently verify the author's isolation or timing.

Live inference requires explicit approval for that run. Only after approval,
use `held-out --model LOCAL_TAG --approve-live` with a trusted local Ollama
server. Repeat `--model` to compare installed tags. The driver uses loopback,
rejects tags advertised as remote and never pulls models. There is no paid
provider integration. Obtain separate approval before any external or paid
collection of submissions.

## Interpret results

Each grade starts in a fresh temporary copy of the same sources. The compiler
runs under Seatbelt with a clean environment, blocked network access and writes
restricted to that directory. The runner compiles the candidate before adding
the checks, then links them as WebAssembly and starts a fresh instance per
check with no host imports. Compilation and execution share a 30-second budget.
Use a trusted host and checkout. This harness does not isolate resource abuse
by hostile compiler inputs.

- `report.json` records calibration, case and runner hashes, model digests for
  live runs, each trial and totals by agent. `first / trials` includes all tasks.
  Missing, invalid, late and mismatched attempts earn no credit. Duplicate
  keys, unknown tasks and duplicate agent names invalidate the submission.
- Regressions count previously passing checks that fail. A compile failure
  earns no credit and has no check results. Unrelated edits count changed
  files outside the allowed scope and cause rejection before compilation.
  Review edits within allowed files separately.
- A false claim is a graded answer that claims success and fails. Author
  seconds and token counts are summed separately from grading time.
  `usage_samples` counts attempts with token measurements.
- `trials.jsonl`, saved answers and compiler logs stay in the run directory.
  Keep them local. A measured run can contain failed attempts. A stale run
  indicates checkout changes during measurement.

Compare like versions on the same host. The v1 manifest pins each task, its
starting files, check inventory, check source, original commit and reconstructed
reference files. Preserve v1 when adding a new suite version. Three small cases
measure these behaviors only and cannot establish general coding ability.
