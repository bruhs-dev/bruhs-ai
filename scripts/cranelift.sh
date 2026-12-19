#!/usr/bin/env bash
# Run a Cargo command with the Cranelift code generator: faster debug builds, nightly only.
set -eu
cd "$(dirname "$0")/.."
if ! rustup component list --toolchain nightly --installed 2>/dev/null | grep -q '^rustc-codegen-cranelift'; then
  echo "Cranelift needs: rustup toolchain install nightly && rustup component add rustc-codegen-cranelift --toolchain nightly" >&2
  exit 1
fi
export RUSTUP_TOOLCHAIN=nightly
export CARGO_UNSTABLE_CODEGEN_BACKEND=true
export CARGO_PROFILE_DEV_CODEGEN_BACKEND=cranelift
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/cranelift}"
exec cargo "$@"
