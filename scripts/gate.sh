#!/usr/bin/env bash
# The project's merge gate, run locally. GitHub Actions only runs when
# started by hand (the repo is private and Actions minutes cost money), so
# this script is the check that keeps `main` green.
#
#   scripts/gate.sh          # full local merge gate
#   scripts/gate.sh --quick  # skip the heavier checks listed in CONTRIBUTING.md
#
# Each step runs on its own and its exit status is checked directly; output
# goes to target/gate/run.*/<step>.log. Exits non-zero if any step failed.
set -u

cd "$(dirname "$0")/.." || exit 1

mode=full
operation=run
base=
comments=(python3 scripts/rust_comments.py)
while [ "$#" -gt 0 ]; do
  case "$1" in
    --preflight|--retry)
      if [ "$operation" != run ]; then
        echo "Choose either --preflight or --retry." >&2
        exit 2
      fi
      operation=${1#--} ;;
    --quick) mode=quick ;;
    --base)
      if [ -z "${2:-}" ]; then
        echo "Supply a Git revision after --base." >&2
        exit 2
      fi
      base=$2
      comments+=(--base "$2")
      shift ;;
    *) echo "usage: scripts/gate.sh [--preflight|--retry] [--quick] [--base REV]" >&2; exit 2 ;;
  esac
  shift
done

if [ "$operation" = preflight ]; then
  exec python3 scripts/gate_preflight.py "$mode"
fi

mkdir -p target/gate || exit 1
logs=$(mktemp -d target/gate/run.XXXXXXXX) || exit 1
if ! python3 scripts/gate_evidence.py begin "$logs" "$mode" "$operation" "$base"; then
  if [ "$operation" = retry ]; then
    rmdir "$logs" 2>/dev/null || true
  fi
  exit 1
fi
echo "Gate evidence: $logs/report.json"
if ! python3 scripts/gate_preflight.py "$mode" >"$logs/preflight.log" 2>&1; then
  cat "$logs/preflight.log" >&2
  python3 scripts/gate_evidence.py blocked "$logs"
  exit 1
fi
export CARGO_TERM_COLOR=never

step() {
  local name=$1 started=$SECONDS code=0
  shift
  if [ "$operation" = retry ]; then
    grep -Fxq "$name" "$logs/retry" || return 0
  fi
  printf '%-16s ' "$name"
  if "$@" >"$logs/$name.log" 2>&1; then
    echo ok
  else
    code=$?
    echo "FAILED (see $logs/$name.log)"
  fi
  echo "$name $code $((SECONDS - started))" >>"$logs/steps" || exit 1
}

step architecture python3 scripts/architecture.py
# bruhs-workspace-hack keeps one feature set for the app-side crates' dependencies.
step hakari sh -c 'cargo hakari generate --diff && cargo hakari manage-deps --dry-run'
step fmt cargo fmt --all --check
step rust-comments "${comments[@]}"
step clippy cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
# --all-features builds the GPUI client, and the Peel binary skips its tests, so lint the default client's tests too.
step clippy-peel cargo clippy -p bruhs-desktop --bin bruhs-desktop --tests --locked -- -D warnings
# Keep the desktop fixtures independent of a running Bruhs server or capture daemon.
step test env BRUHS_SERVER_URL=http://127.0.0.1:0 BRUHS_CAPTURE_URL=http://127.0.0.1:0 \
  cargo test --workspace --locked --no-fail-fast
step feature-tests python3 scripts/feature_tests.py --evidence "$logs"
# The shared types stay buildable for the browser.
step wasm-check cargo check -p bruhs-models -p bruhs-backup --target wasm32-unknown-unknown --locked

# Both Node projects are part of the merge gate. Missing dependencies fail it.
step node-install python3 scripts/check_node_install.py
step site-test sh -c 'cd site && npm test'
step site-types sh -c 'cd site && npm run typecheck'
step crate-node-tests sh -c 'node --test crates/*/tests/*.test.mjs'

mobile_checks() {
  if ! command -v node >/dev/null 2>&1 || ! command -v npm >/dev/null 2>&1; then
    echo 'The Expo reference checks need Node and npm.' >&2
    return 1
  fi
  if [ ! -d mobile-expo/node_modules ]; then
    echo 'Run npm ci in mobile-expo to install the Expo reference dependencies.' >&2
    return 1
  fi
  (cd mobile-expo && npm test && npm run typecheck)
}
step mobile mobile_checks
step mobile-targets scripts/mobile-targets.sh

# Harness benchmark fixtures: each hidden check fails on the starting repo
# and passes on its reference solution. No agent runs, so no tokens.
step bench-check sh -c 'bash -n scripts/task-bench.sh && bash -n scripts/token-bench.sh && scripts/task-bench.sh --self-check'
step bench-integrity python3 -m unittest discover -s bench/tests

step script-tests python3 -m unittest discover -s scripts
step bench-extra env PYTHONPATH=bench/lib python3 -m unittest bench.lib.test_costs bench.live.test_permissions bench.repository.test_claude_campaign

bench_projects() {
  local manifest
  for manifest in bench/*/Cargo.toml; do
    echo "$manifest"
    cargo metadata --locked --format-version 1 --manifest-path "$manifest" >/dev/null || return
  done
  # These projects exercise the production Rust modules outside the workspace.
  for manifest in bench/{sse-encoding-probe,transcription-eval,native-parity}/Cargo.toml; do
    cargo test --locked --target-dir target --manifest-path "$manifest" || return
  done
}

audit_node() {
  local project
  for project in site mobile-expo; do
    echo "$project"
    (cd "$project" && npm audit --package-lock-only --ignore-scripts --audit-level=high) || return
  done
}

lint_shell() {
  git ls-files -co --exclude-standard -z '*.sh' >"$logs/shell-files" || return
  xargs -0 shellcheck -S warning <"$logs/shell-files"
}

workbench_checks() {
  cargo build -p bruhs-server --locked --message-format=json-render-diagnostics >"$logs/workbench-build.json" || return
  local executable
  executable="$(python3 scripts/cargo_artifact.py "$logs/workbench-build.json" bruhs-server)" || return
  python3 bench/workbench/run.py --server "$executable" --discard-successful-binary || return
  python3 -m bench.workbench.verification_review --server "$executable" --output "$logs/review" --discard-successful-binary
}

if [ "$mode" = full ]; then
  step shellcheck lint_shell
  step actionlint actionlint
  step regressions python3 scripts/rust_regressions.py
  step inventory python3 scripts/performance-action-inventory.py --output "$logs/inventory.json"
  step perf-models python3 scripts/engineering_perf.py hotpaths --gate
  step perf-peel python3 scripts/engineering_perf.py peel --gate
  step bench-projects bench_projects
  step workbench-flow workbench_checks
  step desktop-release cargo check -p bruhs-desktop --release --locked
  step rustdoc env RUSTDOCFLAGS="-D warnings" \
    cargo doc --workspace --no-deps --locked
  step deny cargo deny check
  step npm-audit audit_node
fi

python3 scripts/gate_evidence.py finish "$logs" || exit 1
if [ "$operation" = retry ]; then
  echo "Diagnostic retry passed. Run a complete gate before merging."
else
  echo "gate passed"
fi
