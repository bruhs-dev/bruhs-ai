# Architecture

How Peel works today. [Direction](direction.md) describes the planned move
to one drawn control set on native services. The crate
[README](../README.md) is the API guide with examples.

## Shape

Peel is one crate, `peel-ui`, imported as `peel`. The portable core uses
only the standard library: views, layout, the runtime, text buffers,
editing, lists and `Session` for headless tests. The `native` feature adds
one host per platform. Each host maps Peel controls to native controls.

| Host | Controls | Drawing | Notes |
|---|---|---|---|
| macOS | AppKit: tables, text views, buttons, menus, dialogs | AppKit painter, or an opt-in Metal compositor | Strongest evidence. Optional WKWebView pages behind the `webview` feature. |
| iOS | UIKit: table views, text views, buttons, single window scene | Text alternative for drawings | Keyboard insets and marked text are handled. A UIKit document can carry tappable text actions. |
| Linux | GTK 3 on X11 and Wayland | Cairo, Pango and GdkPixbuf | Tested in containers under Xvfb and Weston only. |
| Windows | Win32 edit controls, Rich Edit and list boxes | GDI+ with a back buffer per paint | Tested under Wine only. |

The Apple hosts share UTF-16 text storage updates for styled documents,
theme values and font assets. A host never exposes native handles in the
public view API. With native support disabled or on another platform,
`peel::run` returns `ErrorKind::Unsupported` and `Session` still works.

## Programming model

An app implements [`App`](../src/runtime.rs): an action type, a view
function and an update function. `peel::run` opens a native window.
`Session::new` drives the same model in tests.

- **Views.** A model update rebuilds the view description. The host keeps
  controls whose key and role match and skips native writes when a static
  control's presentation and placement are unchanged. Moving list
  selection skips layout. Give each control a unique stable key and use
  numeric row IDs that do not depend on position.
- **Actions.** Typed actions run on the UI thread. Related writes commit
  together before layout. Rendering has no side effects.
- **Lifetimes.** A view borrows the model while it is described. Mounted
  rows keep an owned collection handle, a copyable ID and shared immutable
  labels; no reference survives the call. Keys are scoped to siblings.
  Focus, selection and edit state follow the key. Editor state never
  transfers to a different record.
- **Captions.** `label`, `heading` and `button` take `impl Into<Caption>`.
  Text up to 30 UTF-8 bytes on 64-bit macOS is stored inline. Longer owned
  strings keep their allocation. A caption is 32 bytes. `Control<()>`,
  `Node<()>` and `View<()>` are 184, 296 and 312 bytes.
- **One API at three levels.** Use a control; compose a control from the
  same primitives; or implement a surface that measures, paints, receives
  input and exposes semantic children. First-party widgets use only public
  interfaces. If one needs privileged access, reproduce the gap in an
  independent example and fix the public API first. Terminal emulation,
  Markdown policy and web content stay outside the core.
- **App hooks.** `App` has optional hooks for title bars, scrollbar style,
  suspended editors, page and dialog keys, shortcuts, URLs, theme, safe
  areas, layout preparation and dialogs. Several apply to one host only.
  [Direction](direction.md) plans to move host-only and product-shaped
  hooks out of the trait.

## Runtime and async work

- **Scheduling.** A weak FIFO per session posts once, polls each ready job
  at most once and ignores replaced generations. No queue lock spans a
  future, callback or notification. Results arrive in order with one
  commit per changed batch. All hosts use a provisional 2 ms cooperative
  slice; an expired deadline still allows one poll, then queues a
  continuation. One long poll, action, layout or draw can overrun it.
- **Context APIs.**
  - `latest` runs supersedable reads. Cancellation discards stale results.
  - `submit` and `submit_with` run confirmed operations. A key stays
    occupied until the UI receives completion. A rejected factory never
    runs. There is no automatic retry, rollback or persistence.
  - `local` and `local_for` keep a nonblocking future on the window
    thread. A wake asks the host to poll. Replacing the job or leaving its
    screen drops the future.
  - `after` schedules one delayed action. Apple hosts use the main queue.
    Linux and Windows use a worker that wakes on cancellation, replacement
    or window close.
  - `App::start` queues work once per session before the first view.
- **Ownership rules.** Every task has an owner and a lifetime. Cancel work
  when its owner goes away. At delivery, recheck the owner generation and
  request revision. Only the current request may change results, loading
  state, errors or focus.
- **Keyed commit.** Trees with more than eight controls use a key index.
  Commit storage and the index are reused. Unchanged children are still
  constructed and placed on every commit.

## Text and documents

- **Buffers.** Append to a `TextBuffer` for a streaming document. Snapshots
  share storage and fix the visible prefix. The host inserts the new
  suffix, preserves selection and follows the tail only when the reader is
  at the bottom. `push_styled` adds font, color, underline and
  strikethrough runs. Embedded fragments let a header change above a
  frozen answer without copying it. A full text or style read can still
  flatten the fragment.
- **Editors.** `editor` provides multiline input keyed by a document ID.
  An `on_command` handler receives the source and a UTF-8 selection and
  returns a replacement, or `None` to defer to the platform. Hosts defer
  to marked text during composition. One editor can be suspended by key
  and document ID while its page is absent; selection is restored.
- **Search.** Native selection for find uses UTF-16 offsets on AppKit and
  Rich Edit and scalar offsets on GTK.
- **Streaming rules.** Blocks have stable IDs and source ranges, with
  layout cached per unchanged block. Parsing resumes at a safe boundary and
  widens when earlier meaning changes. The reader's anchor and selection
  survive tokens, completion, resize and scroll.

## Lists

- **Rows.** `Rows` snapshots carry items with stable IDs, details,
  trailing text, icons, checks, switches, context menus and inline
  buttons. Reuse a snapshot while the data is unchanged. A row is 128 bytes
  and `Rows` is 32.
- **AppKit reuse.** Peel compares only rows AppKit already holds, reloads
  changed rows and reconciles selection by ID. A full reload happens for
  an incompatible height, a different selection shape or a stale count.
  Column resizes refresh realized rows.
- **Searchable snapshots.** Search fields bind once and normalize lazily.
  The caller supplies the normalization function, so the core needs no
  Unicode tables. Equivalent matches reuse the previous projection.
  Clearing restores the original snapshot. The first search scans all
  fields, and a restore is linear.
- **Heights.** Dense prefix sums handle known heights. `Heights::estimated`
  covers up to 4,294,967,295 rows and stores only changed Fenwick blocks.
  UIKit variable-height templates share one measured height per item.
- **Keyboard.** `focus_group` moves focus through related buttons without
  committing a view. `input(...).navigates(list)` drives a list from a
  query field. Context menus recheck on delivery that the row still offers
  the command.

## Input and shortcuts

- Platform text input gets first refusal on composition keys. Shortcuts
  then go to the focused control, the surface, the window and the app.
- `App::shortcut` maps a key combination to an action. The primary
  modifier is Command on macOS and Control elsewhere. Alt without the
  primary modifier stays with controls that accept text. Windows excludes
  right Alt so AltGr is not read as Ctrl+Alt.
- `App::shortcut_press` receives `ShortcutFocus`, derived once from the
  mounted node, and can return a hold with a release callback. Peel
  ignores repeats for a held command and calls the release once when the
  key, a required modifier or window activation is lost.
- Each host translates a physical key to a `ShortcutKey` once. Physical
  key codes pair a press with its release.

## Drawings and the Metal compositor

`drawing(key, description, snapshot, handler)` gives a focusable vector
surface on desktop. A snapshot shares ordered paths, text and encoded
images through an `Arc`. The host keeps the display list across unrelated
updates and retains decoded images while their bytes remain. The handler
receives input in local logical points and returns an action, or `None` to
pass a shortcut to the window. Individual paths are not accessibility
elements.

On a unified-memory Mac, `PEEL_RENDERER=hybrid` adds a Metal compositor
under the AppKit drawing view, which stays the responder and accessibility
element.

- Metal draws rectangles, segments and triangles analytically in painter
  order. AppKit lays out labels and rasterizes images and uncommon paths.
- Printable ASCII labels of 6–64 points can share an alpha atlas with
  four horizontal subpixel positions. Complex shaping, other scripts,
  rotation and emoji fall back to full native label textures.
- Two geometry slots keep instance records separate from translations.
  A slot accepts writes only after its previous submission finishes.
- A pacer estimates the next deadline from the display's maximum refresh
  rate and recent preparation cost. Early or backlogged draws share one
  delayed wake. No periodic timer runs at idle.
- Budgets are 8 MiB for up to eight atlas pages and 24 MiB for runs,
  sprites and payloads, plus transient buffers and in-flight commands.
- An unavailable device, unsupported alpha, oversized sprite or failure
  switches that canvas to AppKit for its lifetime. There is no recovery
  after a later asynchronous GPU fault.

No GPU path exists for UIKit, GTK or Win32.

## Embedded web pages

With the `webview` feature on macOS, `web_view` hosts a WKWebView. A
`WebSession` represents one live page that survives a temporary switch to
another view and is released with its last owner. `WebOptions` sets a
viewport, color scheme, zoom and a persistent data store on macOS 14 or
later. WebKit owns the DOM, focus and history. Peel exposes no script
bridge. Other hosts have no embedded pages.

## Design rules in force

- **Runtime.** Wake for input, data changes, deadlines and active
  animations. Sleep when idle. Honor reduced motion and pause hidden
  animations. Cache measurements by content, constraints, font and scale.
  Move scrolled content with a transform, and apply the same transform to
  hit testing and accessibility. Give images, glyphs and textures separate
  budgets.
- **Load.** Input and composition come before speculative work. Coalesce
  redundant redraws but preserve ordered edits, stream bytes and
  completions. Bound queues. Publish geometry, hit targets and
  accessibility bounds from the same layout revision. Cancel a press whose
  target disappears.
- **Interaction contracts.** These are acceptance tests for every host:
  - one activation per press inside a row, and none for disabled controls;
  - destructive dialogs start focus on Cancel, trap Tab and return focus;
  - virtual lists move focus by stable ID under reorder;
  - IME composition confirms without sending, and Undo reverses it in one
    step;
  - grapheme-safe editing of emoji, combining marks and mixed-direction
    text;
  - correct nested-scroll routing;
  - usable at 640 × 480 with enlarged text, light, dark, increased
    contrast and reduced motion;
  - drafts kept through connectivity loss.
- **Development.** Every feature ships as a runnable example and a
  deterministic test on the public API. Plain Cargo works with no daemon,
  custom compiler or markup. Diagnostics expose role, focus, bounds,
  action log and invalidation reason to tests. They exclude private text,
  credentials and raw input by default.

## Framework measurements

Release builds on an Apple M2 Max. These describe the current code.

| Probe | Result |
|---|---|
| `viewport` example, 999,900 keyboard moves and range lookups | 85.68 ms, zero Rust allocator calls |
| Seek p95, dense heights / estimated heights | 10,000 rows: 41–44 / 777–857 ns. 1,000,000 rows: 130–163 / 1,210–1,309 ns. 1,000,000,000 rows: estimated only, 1,273–1,314 ns. Zero allocations. |
| `commit` example, one changing button among static controls, p95 | 8 controls 0.83–0.92 µs, 128 controls 8.33–8.54 µs, 2,048 controls 145–171 µs |
| Short-literal captions, 2,048 controls | 119.6 µs and 1 allocation call per commit |
| Warm 256-step AppKit table scroll | p95 83–96 µs, zero Rust allocations |
| `picker` executable, macOS arm64, LTO | 643,344 bytes, 13 Cargo packages |

The timings exclude native text, drawing and presentation.

## Checks

```sh
scripts/check.sh -p peel-ui
cargo test -p peel-ui --no-default-features
cargo run --release -p peel-ui --no-default-features --example viewport
python3 scripts/peel_standalone.py
scripts/check.sh -p peel-ui --test hybrid
```

`peel_standalone.py` packages the crate, rejects GPUI and Bruhs
dependencies and tests it offline outside the workspace. The `hybrid` test
reads back real Metal output on a supported Mac and exits early without
one.
