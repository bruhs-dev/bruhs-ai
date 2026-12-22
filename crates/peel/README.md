# Peel

Peel is an experimental Rust UI framework in the Bruhs workspace. Its core
uses only the standard library. The native feature adds AppKit on macOS, UIKit on
iOS, GTK 3 on Linux and Win32 on Windows. The macOS canvas uses Metal.
The [Bruhs trial](../bruhs-peel/README.md) includes native checks for each host.

Design, direction and measurement live in [docs](docs/README.md).

## Integrated macOS windows

The standard title bar is the default. To use the top row for app controls,
return `Some(TitleBar { buttons: (12, 15), leading: 88 })` from
`App::title_bar`. Implement `App::set_title_bar_inset` and leave that many
points clear at the start of the top row. AppKit keeps the native close,
minimize and zoom buttons and the window title for accessibility. The inset
drops to zero in full screen. Leave some background exposed for dragging.
Other platforms use their system decorations.

## Try it

From the workspace root on a desktop, run either example on the main thread.
Linux needs GTK 3 development files, fontconfig and pkg-config.

```sh
cargo run -p peel-ui --example picker
cargo run -p peel-ui --example activity
```

The picker uses 10,000 synthetic conversations. Search for `999`, press Down
and Return, then type a draft and start a reply. Select text or scroll up
while new paragraphs arrive. Back cancels the stream and restores the
selection. Return opens the same thread with its draft intact. Escape in the
draft goes back. Escape in the search field clears the filter. Closing the
window discards all data. Neither example uses an account or sends messages.

Implement `App::shortcut` to map a desktop key combination to a typed action.
Peel supplies the focused control key and a `Shortcut`. The primary modifier
is Command on macOS and Control on Linux and Windows. Alt without the primary
modifier stays with controls that accept text. Return `None` to leave the event to the
native responder. Use `Session::shortcut` in tests to exercise the same mapping.
Plain typing and active IME composition stay with the native editor.

Use `App::shortcut_press` when a command depends on the kind of focused control
or on how long the key is held. Its `Option<ShortcutFocus>` provides the current
key and `accepts_text`, including documents with an input handler. The session
checks the mounted control at dispatch, so a field can become read-only without
changing its key. For push-to-talk, read the editor selection
only for commands that need it. An unavailable or stale selection returns
`None`. Return `ShortcutPress::Action` for ordinary commands and
`ShortcutPress::Hold` for a press with a release callback. Peel ignores
repeats for a held command. Releasing its key or a required modifier, or
deactivating the window, calls the callback once with the elapsed time.
Capture the original request ID so a late release cannot end a new operation.
Test the two events with `Session::press_shortcut` and
`Session::release_shortcut`. The shorter `Session::shortcut` simulates a
zero-duration tap with the caret at the end.

Pass a string literal, a borrowed string or an owned `String` to `label`,
`heading` and `button`. A reusable helper can take `impl Into<Caption>`.
Peel stores short UTF-8 captions inside the control. It takes ownership of
longer strings, copying only when the caller lends the text. Use
`control.name()` to read a control’s accessible name as a string slice.

On desktop, implement `App::dialog` to return the active dialog's bounds,
body and dismissal action. While it is open, only dialog controls receive
input. Native hosts retain the underlying editors and the session remembers
list selections. Background tasks still update the model. Closing the dialog
builds the main view with the latest state. Use `cx.focus` to move focus on
open and restore it on dismissal. AppKit overlays the window. GTK and Win32
hide the covered controls until dismissal.

Use `button(...).focus_group("sections")` to put related desktop buttons
in a vertical keyboard group. Up and Down move focus in view order. Home
and End jump to the first or last available button. Movement stops at the
ends and skips disabled buttons and those with empty bounds. It leaves
activation to the user and does not rebuild the view.

Use `input(...).navigates("results")` with a list to handle Up, Down and
Return from the query field. Use `.select_on_focus()` to select the whole
query when a Find shortcut requests focus again. Add `.wrap_navigation()` on the list to wrap
at either end. A list with `.on_extend(...)` can treat Shift-Return as a
separate action. Test this with `Input::Extend` on the field or
`Input::ExtendOpen(row_id)` on the list.

Desktop list rows can supply a native context menu. Attach
`Item::context_menu` with a shared array of `RowCommand` values and use
`list_box(...).on_context_menu(handler)`. The handler takes the row ID and
command key. Opening the menu leaves the conversation selected in the list.
Use different keys for opposite actions such as Pin and Unpin. On delivery,
the session checks that the row still offers that command, even if the
rows changed while the native menu was open. Test the same check with
`Input::ContextMenu(row_id, command_key)`.

On desktop, `editor(...).on_submit(action)` handles Return. When using
`on_command` too, the structural edit handler gets first refusal. Shift-Return
can insert a line break without submitting. Use `Session::editor_command`
to exercise this routing in a test.

Use `cx.local_for("reply", thread_id, future)` for a UI-thread future per
conversation. Scheduling the same key and ID drops the previous future.
`cx.cancel_local_for("reply", thread_id)` leaves other threads running.
The future must register a waker before returning `Pending`. If it wraps
an external task, its owner must cancel that task when dropped. Native
hosts arrange wakeups and headless tests call `Session::poll_local`.

The activity example draws 196 rectangles in a Metal layer. Earlier and
Later update the scene. If Metal initialization fails, the view displays
its text alternative.

Use `row(children).center_items()` to vertically center controls of different
heights. The same method on a column centers children horizontally. Padding
and available space determine the bounds before alignment.

Use `spacer()` to share a stack’s remaining space without mounting an extra
native control. `background(color)` paints a box including its padding. Later
nested backgrounds paint over their ancestors, underneath native controls.
List items accept `.detail(text)` for secondary information. The Win32 list
shows this text inline, while the other hosts support a second line.
Use `.trailing(text)` for a short timestamp. AppKit reserves space beside
the title and supports embedded SVGs through
`.detail_icons(&FOLDER, Some(&PIN))`. Declare the `SvgIcon` descriptors
as statics so all rows share them. Use an empty alternative for decoration. Other hosts render the text
alternative for meaningful icons. Set a button’s text and fallback width
before applying `.icon(svg_bytes)`. AppKit uses its height as the compact
width and retains its name for accessibility and the tooltip. For a button
with a leading image and visible title on AppKit, set `ControlStyle::svg`
instead. Use `accessibility_label` for a longer spoken description.

Use `Item::new(id, "Calendar").switch(enabled).check_label("Calendar for Work")`
for repeated controls. Handle the desired boolean with `View::on_check`.
Styled AppKit rows put the switch at the trailing edge. Other list hosts
retain the existing check representation and include the contextual name
in the row text. Use `.checked(enabled)` for a leading checkbox and
`.check_color(color)` for its selected fill on a styled AppKit list.
The active state must remain understandable without color. A list that
must show every standard styled check row needs `Rows::CHECK_ROW_HEIGHT`
points per row on AppKit plus any surrounding padding. A constrained list
can scroll instead.

On UIKit, `ControlStyle::text_padding` sets the horizontal and vertical
insets of documents and editors in points. The editor applies the same
insets to its placeholder. The default is five points across and eight
points vertically.

AppKit editors also support `text_padding`, `border` and `radius`. Horizontal
padding includes the text container's line fragment padding. The border
and corners stay fixed while the document scrolls.

On UIKit, use `.scroll_y("form", height)` on a stack whose controls should
keep their size when the keyboard appears. Set `height` to the minimum
content height in points, including padding and gaps. The outer stack still
allocates the viewport. Each child uses coordinates relative to the scroll
area. The host keeps the scroll position by key while the area is mounted.
Use `Session::with_scroll_areas` to test this layout. Desktop hosts,
`Session::new` and nested scroll areas still use normal stack sizing.

On desktop, add `.vertical_scrollbar(key, name, &binding, rest, active)`
to a `vertical_viewport` to let people drag the thumb or click the track.
Use a descriptive name for assistive technology. Keep the binding stable
while scrolling and replace it when switching documents to cancel a drag.
The layout callback receives the full width. When the bar is visible,
the rightmost 16 points are reserved for the track. Keyboard activation
advances by a page and returns to the top from the end.

When replacing a document with a longer history, use
`buffer.snapshot().start_at_top(true)` to reveal the first line. This
setting applies on replacement. Appending to the same buffer preserves
selection and the current reading position.

For changing status text above a live answer, keep the answer in a separate
`TextBuffer`. Build each header with `TextBuffer::for_document` using the same
`DocumentId`, then call `push_snapshot` with the frozen answer. AppKit can
replace only the header and remap the selection when the final fragment is
unchanged. Use `extend_snapshot` for an append from that producer. A full
text or style read can flatten the fragment into the containing buffer.

## Write a view

Implement [App](src/runtime.rs) with an action type, a view function and
an update function. See the [counter](src/lib.rs) and [picker](examples/picker/model.rs).
Use `peel::run` for a native window or `Session::new` to drive the same model
from tests. With native support disabled or on other platforms, `run` returns
`ErrorKind::Unsupported`.

- Give each control a unique stable key. Use numeric row IDs independent
  of position. Reuse a `Rows` snapshot while the underlying data is unchanged.
- Set `Theme::checks` once for AppKit checkboxes and row drag accents,
  including empty drop targets. Leave it as `None` for host defaults or
  use `Rows::with_check_style` for one list. GTK and Win32 keep native checkboxes.
- A model update rebuilds the view description. The native backend keeps
  controls with matching keys and roles. Moving list selection skips layout.
  Use `initial_selection(id)` to restore a list when it reappears, for example
  after rotating from one pane to two. A retained selection takes precedence.
  Use `Context::select` to move an already mounted list to a specific row.
- Use `Rows::with_cells` for fixed-height UIKit rows made of labels and
  images. Set a theme on the app. The table asks for a layout as a row
  becomes visible and reuses native views. Keep the item text meaningful
  for accessibility and for platforms that render the plain list. Row
  activation uses the item ID. Reuse the same snapshot across updates.
- Use `App::start` to schedule work once per session, before the first
  view. Queued actions are processed before layout. Resizing or remounting
  controls never repeats startup.
- Use `Context::latest` for supersedable reads. Cancellation discards stale
  results. Running closures may still finish. Tests control delivery through
  `take_requests`, `Request::run` and `Session::complete`.
- Use `Context::local` for a nonblocking future that must stay on the
  window thread, such as a document picker. A wake requests a new poll
  from the host. Replacing the job or leaving its screen can drop the
  future with `Context::cancel`. Headless tests use `Session::poll_local`.
  A poll delivers each ready action and its follow-ups before polling
  another job, so cancellation takes effect immediately. All ready results
  share one layout pass. An idle poll does no layout.
- Use `Context::after` for a single delayed action. A new timer or read
  on the same key supersedes it. Native Apple windows use the main queue
  for timers. Linux and Windows wait on a worker that wakes on cancellation,
  replacement or window close, even for a distant deadline. In headless tests,
  inspect `Request::delay` and call `run` to advance without sleeping.
- Use `Context::submit` after explicit confirmation. It returns false while
  another submission with that key awaits completion. Cancelling a read
  with the same key leaves the submission alone. There is no automatic
  retry, rollback or persistence across a closed session.
- Use `rich_label` for short styled text. UIKit supports `control_style`
  on labels and buttons, including embedded PNGs, fonts, fill and rounded
  corners. On UIKit, a styled editor shows its name as a hint when empty.
  Documents support transparent surfaces and paragraph spacing. Use
  `corner_radius` on a background to round its fill. Other backends keep the text fallback and action. Use a
  scrollable `document` for unbounded text.
- Append to a `TextBuffer` for a streaming document. Snapshots share storage
  and fix the visible prefix. The native view inserts the new suffix, preserves
  selection and follows the tail when the reader is at the bottom. Use
  `push_styled` for font, color, underline and strikethrough runs.
- On UIKit, use `document(...).text_actions(actions)` to attach buttons
  to the text. Take the snapshot's `utf16_len()` before and after the
  target text to get its range. `TextAction::new(range, name, action)`
  makes the covered lines tappable. Use `.button(InlineButton { ... })`
  to anchor a 44-point button to a reserved line. Retain the actions across
  unrelated redraws. Replacing them invalidates pending taps. Headless
  tests can send `Input::Open(action.id())`. Other desktop hosts display
  the document without these buttons.
- Use `editor` for multiline input. Its document ID identifies the draft.
  An `on_command` handler receives the source and a UTF-8 selection, then
  returns a replacement and the new selection. Return `None` to defer to
  the platform. Both native backends defer to marked text during composition.
- Override `App::view_for` when layout depends on the usable window bounds.
  The iOS bundle needs a single window scene with `PeelSceneDelegate` as
  its delegate. See the [simulator harness](../../scripts/peel_ios.py).

## Interactive drawings

Use `drawing(key, description, snapshot, handler)` on desktop for a focusable
vector surface. A snapshot shares its ordered paths, text and encoded images
through an `Arc`. Reuse the list when only the accessible description changes.
The host retains decoded images while their source buffers remain in the list.
AppKit, GTK and Win32 convert input into local logical points. Return `Some(action)`
to handle an event, or `None` to pass a shortcut to the window. Supply keyboard
equivalents and a meaningful description. Individual paths are not controls.

### Experimental Metal compositor on macOS

Set `PEEL_RENDERER=hybrid` before launching a native app on a unified-memory
Mac. Use the same `drawing` API. Leave the variable unset for the original
AppKit painter. The switch affects interactive drawings only. Native text
input, focus, accessibility and event coordinates remain on the same view.

Metal batches rectangles, straight segments, filled triangles and glyphs in
painter order. AppKit lays out each label. Unrotated, single-line printable
ASCII labels of up to 512 bytes at 6–64 points can share an alpha atlas when
the native glyph IDs match. Each font size has four horizontal subpixel
positions per glyph. Rotation, font substitutions, complex shaping and other
scripts use the original full-label texture path. Images and other paths use
the same sprite cache. A scale change discards the old textures.

The canvas reserves 8 MiB for up to eight atlas pages and 24 MiB for cached
runs, sprites and source payloads. Transient bitmaps, instance buffers, object
overhead and in-flight commands add to this. Textures snap to backing pixels,
so fractional motion can differ from redrawing at the new position.

Two Metal buffer slots retain geometry separately from translations. Moving
a batch only changes its placements when the geometry and order stay the
same. Each slot accepts writes after its previous submission finishes.
The renderer estimates the next deadline from the screen's maximum refresh
rate and recent preparation cost. Early or backlogged draws share one
delayed wake and use the latest snapshot. No periodic timer runs at idle.
This policy applies to canvas paints. Native text editing, document selection
and list scrolling still use AppKit.

An unavailable device, unsupported background alpha, oversized sprite or
resource failure during preparation or submission switches that canvas to
AppKit for the rest of its lifetime. Run
`scripts/check.sh -p peel-ui --test hybrid` to exercise actual GPU
readback on a supported Mac. The test exits early without a suitable device.
Run `python3 scripts/peel_appkit.py --boards --hybrid` to require the Metal
layer through native drawing, saving, keyboard movement and undo.

## Embedded pages on macOS

Enable `webview` for WKWebView. Keep one `WebSession::default()` in the
model for each page and pass it to `web_view(key, name, &session, url, revision)`.
Use an HTTP or HTTPS address. Changing the address navigates. Incrementing
the revision at the same address reloads. A page mounts on first display,
survives a temporary switch to another view, and releases when its last
owner goes away. A session represents one live view. Use separate sessions
for simultaneous pages. WebKit owns its DOM, focus and history. The control
does not expose a script bridge to the app.

Use `WebSession::new(WebOptions { .. })` to fit a logical viewport, choose
a color scheme, set zoom or select a persistent website data store. A named
store needs a nonzero identifier on macOS 14 or later. Handle initialization
errors before mounting the view. Call
`session.set_display(WebAppearance::Dark, 125, Some((375, 667)))?` to
update the page in place. Pass the updated session to the next view with
the same address and revision to keep navigation history and page state.
Clones share one page and carry their own display settings. The profile
stays fixed for the lifetime of that page.

`session.fresh()` keeps the settings and
the cookie store while dropping the old page when its last owner lets go.
A new session alone does not provide private browsing.

## Verify

```sh
scripts/check.sh -p peel-ui
cargo test -p peel-ui --no-default-features
cargo tree -p peel-ui --no-default-features
cargo run --release -p peel-ui --no-default-features --example viewport
```

The last command warms up and then checks 999,900 keyboard moves and
variable-height range lookups. It fails if a row is wrong, layout commits
again or the Rust global allocator runs during those steps. It excludes OS
allocations, rendering, text shaping, input delivery and presentation.
The native picker uses AppKit's fixed-height table. The variable-height index
is a separate portable primitive.

Run `python3 scripts/peel_standalone.py` on the Mac to check extraction.
It requires Python 3.11.4 or later, the pinned Rust toolchain and cached
Cargo dependencies. It uses Cargo's local package archive, including
uncommitted Peel changes, and publishes nothing. Cargo needs the workspace
cache to prepare the archive. The tests then run outside the workspace,
with an empty build directory and only the local registry cache.
The script checks the packaged sources, rejects GPUI and Bruhs dependencies,
tests the core and native features, builds the release examples and runs
the headless viewport probe.

## Adoption in Bruhs

The existing GPUI input adapter uses [Peel's editing model](src/edit.rs)
with native features disabled. Bruhs desktop and mobile launch Peel by default.
Use `--features gpui` on either client to run its fallback. Keep product state, services and styling outside Peel.

Run `cargo run -p bruhs-peel` on desktop for the [offline sidebar trial](../bruhs-peel/README.md).
It applies the shared Bruhs grouping rules to the 512-thread mix from the
[desktop sidebar workload](../bruhs-desktop/src/views/workspace/performance_tests/load_costs/sidebar.rs).
Search for `101:`, press Return and enter a draft with a Markdown list.
The trial renders styled replies using the shared document parser and fonts.
Compare matching interactions and rendering workloads before retiring the fallback.
Remaining work includes rich tables and code blocks, fine-grained invalidation,
multiple windows, IME and screen reader testing, and matched performance measurements.
