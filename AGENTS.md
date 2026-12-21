# Working on Bruhs

Read the [crate map](README.md#architecture) and [contribution guide](CONTRIBUTING.md).
Keep machine-specific settings, credentials and private project notes out of Git.

- For a bug, reproduce the failure first and keep a regression test that fails on the old behavior.
  For Rust fixes, use [`engineering.py prove`](CONTRIBUTING.md#prove-a-rust-fix)
  to replay the same test against both versions and check the expected panic.
- Run `scripts/check.sh -p <crate> --test <substring>` while iterating.
  Between edits, [`--fast`](CONTRIBUTING.md#fast-test-iterations) can run just
  the selected tests. Keep the regular focused checks for verification.
  Check the number of tests that actually ran. For shared changes, inspect
  `scripts/check.sh --affected --plan` and run the affected checks.
  Use `--base <revision>` to include committed changes.
- Keep build disk usage bounded: `scripts/check.sh` and `scripts/engineering.py`
  default to `CARGO_INCREMENTAL=0`. Run raw `cargo` builds through
  [`scripts/build_slot.py`](CONTRIBUTING.md#one-build-at-a-time), which turns it on,
  caps its size and queues heavy builds across worktrees. Never set `BRUHS_TARGET_SWEEP=0` in automated runs, and
  do not create custom `CARGO_TARGET_DIR` directories or staged checkouts under
  `target/` without cleaning them up when finished (use `scripts/check.sh --isolated`
  or `--snapshot` instead).
- Keep unit tests in a sibling file (`#[cfg(test)] mod tests;`), not an inline
  `mod tests { … }` block: editing them then rebuilds only the test binary, not the
  crate and everything that depends on it. The cases in
  `scripts/rust_regressions.py` keep their tests inline, because the exercises
  remove them from the file. For compile feedback alone,
  `cargo check -p <crate>` takes about half as long as a build.
- New Rust files stay under 1,000 lines (1,500 for tests). Files already over
  that are listed in `scripts/file_size_allowlist.txt` and may shrink but not
  grow: put new code in a child module. After a split, run
  `python3 scripts/architecture.py --tighten`.
- Use [Rust regression checks](CONTRIBUTING.md#rust-regression-checks) to
  inspect missed changed lines or prove a test catches a seeded bug.
- Use [local engineering history](CONTRIBUTING.md#local-engineering-history)
  for opt-in verification after edits, mutation checks and recovery copies.
- Run `scripts/gate.sh` before merging. A focused run or `--quick` covers a subset.
  Report failures, skipped targets and live checks that still need accounts or devices.
- Keep provider tests isolated. The [Workbench fixture](bench/workbench/README.md)
  runs a real server with a synthetic CLI. Use dedicated test data and explicit
  authorization for live sends or publication.
- Treat an agent report as a review to inspect. Verify the resulting behavior
  independently and repeat checks after changing the source.
