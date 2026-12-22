# Direction

## Current milestone

As of 21 December 2026, Peel targets GPUI parity on **macOS first** for
the Bruhs desktop and **iOS** for the companion. Work on the companion
can continue alongside desktop work. A desktop-only feature needs Mac
evidence, a phone-only feature needs iOS evidence, and a shared workflow
needs both. Compare each client with its own GPUI counterpart.

For each workflow, check that the same actions work, compare appearance
and performance under matched conditions, and exercise input, focus and
accessibility. Record intentional design differences and outstanding
device checks. Keep the GPUI fallback available during verification.

**Windows and Linux are in maintenance mode.** Keep Win32 and GTK building,
preserve existing behavior and fix regressions. Keep existing checks in
place. Defer new native features, renderer ports and full parity reviews
until both Apple clients reach parity. Shared improvements can ship on
all hosts. Keep the Rust core portable and native handles out of public
view APIs.

## Longer-term goals

Peel aims to beat GPUI and Rune in speed, size, appearance, native
services, developer experience and maintenance cost. A win needs a
repeatable check on the host being claimed. These comparisons and the
renderer migration below are separate from the Bruhs parity milestone.

Today Peel wraps each host's native controls (AppKit, UIKit, GTK 3 and
Win32). See [Architecture](architecture.md). This page describes where it
is going and how each area is judged. [Measuring](measuring.md) defines
the methods.

## Comparisons

- **GPUI** is the baseline for Bruhs. It draws every element on the GPU
  and rebuilds its element tree and layout on every frame.
- **[Rune](https://github.com/anomalyco/rune)** draws every control on the
  GPU and bridges native accessibility, IME, menus, trays and dialogs on
  macOS, Windows, Linux, iOS, Android and the web. It renders headless PNGs,
  dumps its element tree, replays scripted input and reloads code. It is
  pre-release.
- **[Halcyon](https://github.com/halcyon-framework/halcyon)** is a `wgpu`
  framework in beta with native text rasterization and IME. Compare it only
  on fixtures it supports that matter to Peel.

Neither Rune nor Halcyon wraps native controls. These descriptions come
from each project's own documentation, read on 18 December 2026.

## One drawn control set on native services

Native controls cannot guarantee one look on every host. They also cost an
implementation per control per host. Peel will therefore draw every
control itself and use each OS for services rather than controls. Peel
keeps three things the other frameworks lack: deeper native services, a
small dependency graph, and its native controls as test oracle and
per-field fallback.

| Layer | Design |
|---|---|
| Runtime | Keep typed actions, the retained tree, `Session`, fine-grained invalidation and zero idle wakeups. Never rebuild the whole tree per frame. |
| Controls | One control set, written once against the core. No per-host control code. Applications style it with their own tokens. |
| Text | Lay out and rasterize the bundled fonts in Peel for identical pixels. Monospaced text makes most layout arithmetic. Use the OS shaper only for fallback runs such as CJK and emoji. |
| Reference renderer | A CPU renderer in the core, standard library only, for headless PNGs, first frames and machines without a GPU. Metal, D3D and Vulkan composite the same tiles and glyphs and must match it within the [perceptual limits](measuring.md#visual-comparison). |
| Hosts | Each host supplies only a window, input, a GPU surface and services. Adding a host costs one thin layer. Once a host goes thin, the GPU draws on screen by default, through the platform's own API (Metal, D3D or Vulkan, never `wgpu`); the opt-in `PEEL_RENDERER=hybrid` mode goes away for that host. The CPU renderer takes over when no GPU is available, and on Linux it presents through shared memory. |
| Services | Text input through `NSTextInputClient`, `UITextInput`, TSF on Windows and text-input-v3 with IBus or Fcitx on Linux, carrying IME, spellcheck, dictation, writing tools and the services menu. Accessibility through `NSAccessibilityElement`, UI Automation providers, AT-SPI2 and `UIAccessibility`. Native menus, title bars, file dialogs and web views stay native. |
| Oracle and fallback | For each drawn control, assert that its accessibility tree, actions, keyboard behavior and IME results match the existing native control. Where a bridge cannot match the OS, such as password or text autofill, mount the native control for that field alone. |

## How Peel wins each area

| Area | Levers | Against GPUI | Against Rune | Check |
|---|---|---|---|---|
| Speed | CPU-drawn first frame before GPU setup, lazy restore of large models, transform-only scrolling with no view commit, per-paragraph layout cache, append-only streaming layout, retained GPU scene with damage regions, idle release of GPU resources. | GPUI rebuilds elements and layout every frame. | Monospaced layout and a smaller runtime. | Paired scoreboards on each host and the [targets](measuring.md#targets): launch to interaction under 75 ms, warm scroll under 50 µs of CPU, zero framework allocations while scrolling, 0 Hz idle. |
| Size | A core with no external crates and a short [allowlist](#dependencies) for hosts. Load optional system libraries at runtime. No `wgpu`, Skia or HarfBuzz on the monospaced path. Subsetted fonts. Small precompiled shaders. | A Bruhs test harness built with Peel measured 10.8 MB against 130.2 MB for GPUI in December 2026. | Rune is a workspace of about 30 crates. | Stripped fixture executable under 1 MB, idle memory under 35 MB, host dependencies within the allowlist, clean release build under 4 s. |
| Appearance | One control set drawn the same way everywhere and checked against the CPU reference. | Equal by design, with fewer rendering paths per backend. | Equal by design. | The cross-host [visual comparison](measuring.md#visual-comparison) on every host, also run on GPUI and Rune fixtures. |
| Native services and accessibility | Service bridges per host, verified against the native-control oracle, with a native fallback per field. | GPUI's accessibility support is thin. | TSF rather than IMM32, writing tools and services, and a native oracle to test against. | Per-control parity with the oracle, a text-services checklist per host, and hands-on VoiceOver, Narrator, Orca and IME runs. |
| Developer experience | One API with few concepts. Headless PNGs, accessibility tree dumps and scripted input on a virtual clock that give identical results on every host. One `peel check` command that builds, runs fixtures, captures, compares and enforces budgets. Live tokens and styles, then view reload with state restored from a snapshot. A debug overlay for invalidations and frame timing. A component gallery. | Simpler model than GPUI entities and contexts, and deterministic headless pixels. | Same tooling class with a smaller graph and faster builds. | App code for each fixture against GPUI and Rune, clean and incremental build time, edit to visible change (16 ms style, 100 ms view, 500 ms logic), steps to verify a screen on every host. |
| Maintenance | Controls written once. Hosts stay thin. Well-maintained crates carry platform bindings, fonts and Unicode. | Same shape, with fewer platform patches. | Same shape, with a smaller core. | Lines of host code per added control trend to zero. |

## Dependencies

The portable core stays free of external crates. Hosts may use an external
crate when it is very well maintained and battle-tested, because owning
platform bindings, font parsing or Unicode tables costs more to maintain
than it saves. Size, build time and supply-chain risk still count: a
dependency must fit the [targets](measuring.md#targets).

A crate qualifies when all of these hold:

- Widely used in production by several major projects.
- Actively maintained by an organization or several maintainers, with
  recent releases and timely security fixes.
- MIT, Apache-2.0 or a compatible license, and passes `cargo deny`.
- A small transitive graph, with only the features Peel uses enabled.
- It does a job Peel would otherwise reimplement, not a whole framework.
  GTK, `wgpu` and Skia stay out: they duplicate what Peel draws itself and
  cost the size targets.

List every external crate with its reason in the crate's manifest
comments. `scripts/architecture.py` enforces the allowlist rather than
zero. Candidates, each checked against the criteria when adopted:

| Need | Candidate |
|---|---|
| Objective-C runtime, blocks and libdispatch on Apple hosts | `objc2` family, `block2`, `dispatch2` (in use) |
| Win32, COM, D3D, TSF and UI Automation | `windows-sys` or `windows` (in use: `windows-sys`) |
| Font parsing and outlines for bundled fonts | Google's fontations: `read-fonts` (in use on Windows) and `skrifa` |
| Grapheme clusters, line breaking and bidirectional text | `unicode-segmentation`, `unicode-linebreak`, `unicode-bidi` |
| Wayland and X11 | `wayland-client` with `wayland-protocols`, and `x11rb` |
| D-Bus for AT-SPI2 and IBus or Fcitx | `zbus` |
| Vulkan | `ash` |
| Accessibility trees | Evaluate AccessKit against owned bridges. Keep the native-control oracle either way. |

GTK and `libc` leave with the GTK host. Keep each host's platform calls
in one module. Every `unsafe` call keeps its `// SAFETY:` comment.

## Migration

1. **macOS first.** Build the CPU reference renderer, font layout on
   fontations, the drawn control set, and the text-input and accessibility
   bridges. Convert buttons and segmented choices, then
   list rows, then read-only text, then text editing last.
2. **Check each control on its host.** Compare with the CPU reference
   within the [visual limits](measuring.md#visual-comparison). Require
   native behavior, accessibility, text services and at least native
   performance. Keep native controls as test references and per-field
   fallbacks, especially for IME, writing tools and autocorrect.
3. **Bring the renderer to iOS** once Mac measurements confirm speed and
   idle behavior. Reuse the control set and Metal work. Verify UIKit
   input, touch and accessibility on a physical iPhone. Compare shared
   controls at matched sizes and scales as they land.
4. **Revisit Windows and Linux after Apple parity.** Use the stabilized
   control set for the D3D and Vulkan ports. Verify Windows, X11 and
   Wayland natively before claiming parity on each. Cross-builds, Wine,
   Xvfb and nested Weston remain useful for regression checks.

## Android and the web

Deferred until Bruhs supports these platforms. Neither host is part of
the current goal, scoreboards or visual comparison. Keep native handles out
of the public view API so they can follow.

| Host | Intended design |
|---|---|
| Android | A thin host over a `View` with a GPU surface, through JNI. A small Java shim may forward calls into Rust and holds no app logic. Text input through `InputConnection`, accessibility through `AccessibilityNodeProvider` and TalkBack, plus the back gesture and insets. Accept on an emulator first, then a physical phone. |
| Web | A thin host over a `canvas` on `wasm32`, with a hidden `textarea` for IME and an ARIA mirror for screen readers. Keep the JavaScript glue small and first-party. Test in current Safari, Chrome and Firefox and compare with Rune's web build. |

## Where Peel lives

Peel stays in the Bruhs repository until it is stable. The decision was
made on 18 December 2026. Bruhs drives its design, and comparisons run on
the same product. The boundary is guarded while it lives there:

- `scripts/architecture.py` rejects `bruhs-*` and GPUI dependencies.
- `scripts/peel_standalone.py` tests a packaged copy offline.
- Hooks shaped by one product belong in that product's crate.

Reconsider extraction when the goal is met on its hosts or a user outside
Bruhs needs Peel. These docs and the crate [README](../README.md) travel
with the crate.
