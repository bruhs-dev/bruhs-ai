# Measuring

How to judge Peel against GPUI and Rune. [Direction](direction.md) lists
the areas and the check for each.

For the [current milestone](direction.md#current-milestone), compare the
Mac desktop and iOS companion to their respective GPUI clients. Record
results separately for each applicable platform. Label simulator evidence
and keep physical iPhone checks open until exercised. The broader framework
targets and Rune comparisons below are longer-term work.

## Targets

These are aspirations for a matched small application. They are
provisional.

| Metric | Initial target |
| --- | --- |
| External crates in the core | 0 |
| External crates in a host | Only the [allowlist](direction.md#dependencies) |
| Application code for equivalent behavior | At most 200 lines |
| Clean debug build / clean release build | Under 1 s / 4 s |
| Style edit / view edit / compatible logic edit to visible change | Under 16 ms / 100 ms / 500 ms |
| Stripped release executable | Under 1 MB |
| Launch to first responsive interaction | Under 75 ms |
| Idle resident memory with matched images | Under 35 MB |
| CPU time per warm scroll frame | Under 50 µs |
| Framework heap allocations during warm scrolling | 0 |
| Framework-driven idle ticks | 0 Hz |

For the warm scroll target, time UI-thread work from scroll dispatch
through submission with content already resident. Include row crossings
as a separate case. Measure idle after motion and timers settle, with no
blinking caret or active stream. Measure live edits from save to
presentation, including file watching and compilation. Report native
refresh rate and presentation delay even if patch application alone takes
less than one frame.

## How to compare

Implement the same fixtures in the pinned GPUI version, a pinned Rune
revision and Peel. Record framework revisions and use each framework's
supported optimizations.

- **Picker** searches 10,000 synthetic items. It is the cross-framework
  usability task.
- **File browser** tests image decoding, cache pressure, selection and
  scrolling.
- **Chat** tests variable heights, streaming, long code blocks and reading
  history while new content arrives.
- **Editor** tests large documents, typing, selection, highlighting and
  IME.
- **Board** tests pan and drag at 1,000 and 10,000 shapes, with the final
  drag commit measured separately.

Match hardware, display scale, fonts, images, features, compiler settings
and input traces. Use isolated target directories for clean builds and
record dependency cache state, total dependency count, build output size
and bundled assets. Keep raw samples, alternate run order and report
median, p95 and p99 with sample counts.

Separate steady scrolling from first exposure, cache misses and rapid
jumps. Report process allocations alongside framework allocations and GPU
memory alongside resident memory. Measure frame construction, GPU
completion and input to presentation separately. Verify identical visible
behavior and accessibility before interpreting a faster result.

### Native timing protocol

- **Hosts.** Use real platform windows, optimized builds with the same
  release settings, and no headless timing for native claims. Run on an
  idle host. Measure the baseline's repeatability on its own before scoring
  paired runs.
- **Launch.** Measure from just before process creation to the first
  native submission. A cold trial uses a fresh executable and input file
  written with caching disabled. A warm trial is a second process with the
  same executable and unchanged input.
- **Interactions.** Four warmups and 40 measured steps per action per run,
  three runs in rotating order. Report the median of the three nearest-rank
  p95s with the range across runs. Keep search hit, no match, clear,
  switching, typing, scrolling, streaming, startup, CPU and memory
  separate. Also record the wait until the second display callback.
- **Boundaries.** Native submission is CPU-side. GPU completion and
  physical display happen later. Do not convert latencies into FPS.
  Different frameworks start work on different callbacks, so record where
  each timer starts and stops.
- **Resources.** Sample the client process: resident memory, CPU as user
  plus system time over wall time, and active CPU per step. Device-wide
  GPU use includes other applications. Judge memory after interaction as
  well as at idle.
- **Results.** Treat results within noise as ties. Relative changes that
  hold across all runs deserve more weight than small differences.

## Visual comparison

A switch requires matching observable behavior and appearance. Keep exact
PNG differences to diagnose rendering changes. A nonzero count alone does
not block a switch. A missing action, inaccessible control, different
reading position, visibly worse text, incorrect theme or performance
regression still blocks it, even if the screenshot passes. Fix text,
focus, geometry, clipping or color defects in the backend or the shared
control. Never offset colors or geometry for one screen or one host to
pass a capture.

The same limits apply in two directions:

- **Against a baseline:** Peel and GPUI (or Rune) on one host.
- **Across hosts:** Compare shared controls on iOS with macOS using the
  same fixture, size and scale. Add Windows and Linux when their parity
  work resumes. Compare platform-specific layouts to their own baselines.

Capture both sides under the same conditions and inspect the largest local
differences. Run a blinded comparison on the target OS with real readers
before switching.

The perceptual check uses tagged display colors converted to sRGB, with
untagged output treated as sRGB. Box sampling at logical point resolution
reduces subpixel raster variation. It computes CIEDE2000 color distance
and the loss of structural similarity on L* with Gaussian weights and K1
of 0.03. It checks the entire measured area and every 12 × 12 point square.
No translation search, region exclusion or whole-window score can hide a
failing local check.

| Measure | Maximum mean | Maximum local mean |
| --- | ---: | ---: |
| ΔE00 | 0.75 | 1.50 |
| 1 − SSIM, clipped at zero | 0.010 | 0.040 |

Four offline repeat pairs gave worst local ΔE00 of 0.501 or less and local
structure loss below 0.00021. Regression tests require rejection of
missing carets, partly erased glyphs, one-point text shifts, single
physical pixel lines and a hue change on dark and light backgrounds at 2×
and 3×. These limits are provisional for the current fixtures and have
not been calibrated with people, native Windows or physical mobile
devices. Measure repeatability again when display scale, rasterizer or
device changes.

```sh
python3 scripts/peel_visual.py --general --review --composer --inline
python3 scripts/peel_perceptual.py target/peel-visual/run-EXAMPLE
python3 scripts/peel_perceptual.py "$first" --repeat-reference "$second"
python3 scripts/peel_perceptual.py "$first" --repeat-peel "$second"
python3 scripts/peel_ios_visual.py
python3 scripts/peel_perceptual.py --ios target/peel-ios-launch-EXAMPLE
```

The scripts need Pillow, NumPy, SciPy and scikit-image. A repeat check
captures twice and compares the two directories before normal grading.
For a Mac repeat, use the same capture flags above and add
`--planning-ms "$(cat "$first/planning-ms.txt")"` on the second run to
keep the planning clock fixed. Keep the host, theme and time zone unchanged.
`--repeat-peel` checks the complete Peel suite with the same perceptual
limits and writes `peel-stability.json`. It rejects mismatched inputs,
missing scenes and reused image files. Grade against GPUI separately.

## Developer experience

For each fixture in each framework, record:

- time to first window and to first passing test;
- clean and incremental build time and dependency count;
- edit to visible change for a style, a view and a logic edit;
- time to diagnose a seeded bug;
- any manual cache, redraw, focus or subscription code;
- steps to verify the screen on every host.

A shorter example that silently loses keyboard or assistive access fails.

## Decision records

Write one for a public API, runtime, platform boundary or performance
guarantee. Find prior work before prototyping. Name alternatives and kill
criteria, and set tolerances from the baseline before comparing. Keep
unfavorable results. If two options tie within noise, prefer the simpler
one.

Fields: status and scope, problem, prior work, hypothesis, alternatives,
trial, evidence, outcome.

Open decisions, none yet tried in Peel:

| Decision | Rule |
|---|---|
| Idle rendering | Sleep immediately after input unless continued presentation reproducibly beats the baseline within the energy budget. |
| View caching | Reject any mismatch against a fresh render. Fall back to fresh work for unknown inputs. |
| Event delivery | Require a consistent snapshot, one action on the surviving item and no delivery to a recreated item. Prefer the simpler passing model. |
| Style iteration | Keep plain Cargo examples unless a live path shows a repeatable gain without a second source of truth. |
| GPU buffers | Reject early reuse or unbounded growth. Use the smallest passing pool and keep the CPU reference as the correctness baseline. |
| Code reload | Restart from a state snapshot by default until a patch reload passes without losing a draft or repeating a request. |
