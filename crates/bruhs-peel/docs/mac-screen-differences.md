# How Mac Settings, Tasks and Review differ from the GPUI reference

These screens follow the GPUI app's gutters, row heights, type and stacking at
narrow widths. The differences below remain, and each one costs color or
structure score in `scripts/peel_screens.py`. Do not hide these areas, move an
image or raise a limit to make a comparison pass. Chat has
[its own list](mac-visual-differences.md).

## Kept for their function

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Settings links in a short window | Scroll without a bar | Show a scroll bar while the pointer is over them | People can see that more pages follow |
| Task rows | A status dot | A checkbox | A task can be completed from the list, by keyboard and in VoiceOver |
| Tasks below 820 points | No search field | **Search tasks** in the toolbar, or above the list when the heading leaves less than 120 points | Search stays available beside open details |
| Task list beside details | Columns run under the details | Titles only | Every title stays readable |
| Task details in a narrow window | A 360-point panel leaves a strip of status dots | Details fill the pane below the search field | The strip is too narrow to read or press reliably |
| Settings header from 768 to about 795 points | The page title is cut short beside **Restore device defaults** | The button becomes its icon, as both apps show below 768 | The page title stays whole |
| **New task** at 920 and 1000 points | Only a **+** | Keeps its words until the Tasks pane is narrower than 600 points | The main action stays named while there is room |
| Task sidebar | No link back | A **Chat** link | Chat stays one press away |
| Review toolbar | No whitespace button | A **¶** button | Whitespace changes can be shown |
| Open panel tab | The tab's icon turns into a close button under the pointer | A close button is always beside the title | People can see how to close the tab |
| File name found in Review search | Its row grows 2 points for a border, and every row below moves | The row keeps its height, and the matched letters are marked too | Rows hold still while stepping through matches |
| Review filters in a narrow panel | **Collapse all** is cut off at the panel's edge | An icon with the same name | The whole control stays in reach |
| Task board columns | As wide as the average column's longest title | The same, up to 400 points, and 190 in windows with less than 480 points for the board | One long title cannot push the other columns out of reach |
| Task delete dialog in a short window | Details keep their place | Details scroll to **Due date** | Closing its calendar returns focus there and shows it |
| Settings links in a short window | Stop at the row's edge, where the dialog's corner cuts it | Scroll 4 points further | The whole row and its focus ring stay visible |
| **Share favorite models** with nothing saved | On | Off | Sharing is a choice. Both apps read and write the same saved value |

## Pages with a different design

- **Appearance:** Peel adds menus for the color scheme and each theme, **Manage
  themes** and **Chat width**, in the same rows as the settings above them. In a wide
  window they start where GPUI's page is empty, so their controls set its worst local
  score. At 1000 points GPUI lets **Light** and **Dark** run 2 points into a card's
  padding, and Peel keeps them inside it.
- **Environments:** Peel adds a refresh button. **Link** and **Disconnect** open a
  page of their own, because Peel's Settings has no second dialog. This also covers
  **Shared keyboard shortcuts**, where GPUI unlinks a computer without asking.
- **Providers:** GPUI's first field switches between **This environment** and one
  project's settings. Peel shows the name as text, because its page only has this
  environment's settings.
- **Browser:** Peel shows the chosen search engine's mark. GPUI leaves a gap in
  these captures because its image has not loaded.

## Limits of the captures

- Peel keeps the view behind a dialog as it was. While Settings is open, the footer
  still names the last app, and GPUI's shows **Apps** and a selected gear.
- Vault is captured while it loads in both apps, because its entries come from a
  running owner app. Environments uses an empty synthetic list.
- Providers are captured during the first check. Peel shows **Add provider** disabled
  until that check finishes, because the installed agents are not known yet.
- With nothing saved, Peel starts dark and GPUI follows the system. The fixture saves
  **System** for both.
- The Keyboard shortcuts file button is disabled in Peel's fixture, which has no
  shortcuts file.
- Peel's images show the window as macOS composites it. Scores from Round 7 and earlier
  came from AppKit's in-process drawing, which draws label and button text twice, about a
  tenth too heavy, and does not smooth the inside of a rounded border. Compare scores only
  within one method: `screens.json` names it under `capture`. See
  [how the images are taken](../README.md#how-peels-images-are-taken).

## Left to the shared renderer

These come from the native controls every screen uses. Do not offset one page to
hide them.

- AppKit labels start their text 2 points in, so a wrapped line has 4 points less
  room than GPUI's. Pages place their labels around this. Removing it for every label
  moved 32 of the 40 pairs away from GPUI.
- A label without a `line_height` keeps the font's natural line at the top of its box,
  1 to 2 points higher than GPUI's centered line. Set `line_height` to center it, on a
  page or in a table cell, and remove any spacer that made up for the difference.
  Centering every label by default moved all 40 pairs away from GPUI.
- A button title in the app font at 13 points sits 1 pixel above its exact center.
  Other sizes are exact. Set `line_height` on a button that needs it. Centering every
  title moved 30 of the 40 pairs away from GPUI, mostly through links that already
  matched.
- A field's `text_padding` counts from inside its border to the first letter, as in
  GPUI. Use GPUI's own number.
- AppKit rests single-line field text in the app font 13 points from the top at every
  size, but edits it on the font's own baseline, so it used to move on focus. Fields
  now use single-line mode only while editing, where it turns pasted line breaks into
  spaces. The `--fields` check of the `appkit` example covers both.
- Small buttons draw a 12-point icon, as GPUI does in chat and on **Add shortcut**.
  **Refresh** in Providers and **Add SSH remote** use `small_button_with_icon` for GPUI's
  14 points. **Manage access** keeps its 12-point mark and takes the same width through
  `small_width_with_icon`.
- A wrapped label that is cut short ends in an ellipsis. GPUI cuts a board title after
  a whole word without one.
- A thread title in the sidebar ends about a letter early. `trailing_width` in
  `crates/peel/src/macos/rows.rs` reserves at least 36 points for a time such as
  **now**, which draws about 22.
- A narrow row in Voice, Notifications or Source control can break its text one word
  later than GPUI, which counts the space after a word before it allows a break. The
  text is whole in both.
- AppKit dims the title of a disabled button to half by itself. GPUI uses 60%. Give a
  disabled button its normal ink, because a page that dims it too fades it twice.
- The Light and Dark swatches on a custom theme card stay at the button's left edge,
  where GPUI centers them with the name. `style::mark` in
  `crates/peel/src/macos/style.rs` has no leading space, unlike `style::svg`.

## In-between widths

The two standard sizes do not show how rows behave between them. GPUI's own
thresholds, in window points, are:

| Width | What changes |
|-|-|
| Below 768 | Settings uses an icon rail with a rule between groups, and **Restore device defaults** is an icon |
| 768 to 913 | Settings rows put their control under the text |
| Below 970 | Providers chooses a runtime from a menu instead of a list |

A row that keeps its control beside the text has `Style::inline_width` points for both. Take
line counts from that, not from the full 672-point page, or the text is cut and the
control squeezed. Compare at 640, 700, 920 and 1000 as well when a row changes.

GPUI's window is never narrower than 640 points, so there is nothing to compare with
at 480 or 540.

## Half points

GPUI lays out fractions of a point. A 13-point heading is 19.5 points tall, and a
control can start on a half point. On a Retina display that is one whole pixel. The
Settings pages use the same heights through `View::exact_height`, and labels and
button titles with a `line_height` are centered on the font's exact metrics.

Give a new row its real height. Do not add a spacer to make up for a rounded one.
When centering leaves a quarter point, GPUI draws on the pixel above and AppKit on the
one below, so round the offset down first, as the Keyboard shortcuts rows do.

Give a button around fixed text the font's real advance: 0.62 of the size for Argon and
Neon, and 0.6415 for the tracked Argon on small buttons. A guessed width moves the text.

These still sit 1 or 2 pixels from their GPUI position:

- the slash in the header and in the Settings search hint
- the group labels in the Settings sidebar
- the letters inside the Keyboard shortcuts keycaps
- day numbers in the due date calendar
- the icons of the first two Tasks filters
