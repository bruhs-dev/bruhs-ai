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
cd crates/bruhs-server && cargo run        # API on :3001
cargo run -p bruhs-desktop          # native app
cargo run -p bruhs-capture          # capture daemon on :3002 (macOS)
cargo run -p bruhs-mcp              # MCP server over stdio
cd site && npm test           # landing page (Node 22.23.4+)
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

## The gate

Run `scripts/gate.sh` before merging to `main`. Logs go to
`target/gate/<step>.log`. Install the pinned Rust toolchain and its targets,
Python 3.11+, Node 22.23.4+ and npm. Run `npm ci` in both `site` and
`mobile-expo`. The full run also needs ShellCheck, actionlint and cargo-deny.
Missing required checks fail the gate.

| Both modes | Coverage |
|---|---|
| `fmt`, `clippy`, `test` | Workspace formatting, all-target/all-feature Clippy with warnings denied, locked default-feature tests across the workspace |
| `wasm-check` | Models and backup on wasm32-unknown-unknown |
| `node-install`, `site-test`, `site-types`, `mobile` | Installed versions against both lockfiles, site build and tests, Expo reference tests, TypeScript checks for both |
| `mobile-targets` | iOS simulator lint and Android checks when the corresponding Rust targets are installed. Check this log for skips. Android requires the NDK. |
| `bench-check`, `bench-integrity`, `bench-extra`, `script-tests` | Task fixture self-checks, Python benchmark and tooling suites, embedded notice versions |

| Full run only (omitted by `--quick`) | Coverage |
|---|---|
| `shellcheck`, `actionlint`, `inventory` | Tracked shell scripts at warning severity, workflow lint, performance action discovery |
| `bench-projects`, `workbench-flow` | Locked metadata for standalone crates, unit tests for SSE, transcription and native parity, isolated server acceptance with a synthetic provider |
| `desktop-release`, `rustdoc`, `deny` | Release check, workspace docs with warnings denied, dependency policy |
| `npm-audit` | Registry checks for both npm lockfiles. High or critical reports fail the gate. |

The workbench gate keeps reports, hashes and failed binaries. Standalone
campaigns retain the executable by default. For low disk usage, set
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
2. Commit and push `main`.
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
  `site/brand/dmg.html` via `site/brand/render.sh`; the icon spots
  in both files have to match.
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
