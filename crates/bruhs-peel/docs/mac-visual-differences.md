# How Mac chat differs from the GPUI reference

The Peel chat on a Mac follows the GPUI app's spacing, baselines, colors and
column. It differs on purpose in the places below. Each one costs color or
structure score when the two windows are compared, so read a comparison with
this list beside it. Do not hide these areas, move an image or raise a limit to
make a comparison pass.

## Kept for their function

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Code panel | No visible controls | Language, **Wrap** and **Copy** beside the first line | People can see and reach them without hovering, by keyboard and in VoiceOver |
| Long first code line | Runs to the panel's edge | Wraps before the controls, or scrolls clear of them | The line stays put while it streams. The controls take a row of their own only when the panel is very narrow or the code reads right to left |
| Failed tool row | A red × before the arrow | "(failed)" after the title | The words are read aloud and do not depend on color or a small icon |
| Long tool output | Scrolls inside a 240-point box | Shown in full in its card | There is no scroll area inside the transcript, so selection and find reach every line |
| Edits and new files in an opened tool row | Old and new lines are paired by position, and signs are dimmed to 60% | Unchanged lines stay unchanged when a line is added above them, and signs keep the full text color | The diff shows only what changed, and the signs stay readable without color |
| Several questions asked at once | The row opens empty | Each question with its options, then the answer | The words were sent, so an opened row shows them |
| Heading of the changed files card | "Hide files" or "Show files" follows the counts, and is cut short in a narrow window | The arrow alone shows it. VoiceOver announces whether the card is open | The card is part of the transcript text, so selection, copy and find reach it. The extra words would wrap the title in a narrow window |
| Long path in the changed files card | Cut short on one line | Wraps under its name, with the counts at the right edge | The whole path can be read |
| Long title over a group of tools | Cut short on one line, as in a 640-point window | Wraps | The whole title can be read |
| Scroll bar | Hides two seconds after a scroll | Stays while the transcript overflows | It shows that there is more to read |
| Project in the header while a reply runs | Looks available | Dimmed | The project is locked until the reply ends, and the button is disabled |
| New file in an opened tool row | An empty removed line comes first, and the counts read "+3 -1" | Only the added lines, so the card is one 22-point row shorter. In a scrolled transcript everything above that row also moves | A new file has no old line to remove |
| Model name in a narrow composer | Shortened first, to "S…" | Keeps more letters, "Son…" | The name stays useful |

## Kept for accessibility

| Where | GPUI | Peel | Why |
|-|-|-|-|
| **Interrupt** fill | A lighter red, 3.9:1 against its text | A darker red, 5.5:1 | Text needs 4.5:1. A test checks every theme |
| Send arrow when there is nothing to send | Nearly the same color as its button | Dimmed, but still visible | The button can be found before there is text |
| Card, **Open diff** and composer borders in light themes | Close to the page color | Slightly darker | The edges stay visible |
| Folder in a narrow window | Packed closer together | Keeps a 32-point target | The folder sits 1 point and the slash 2 points from the GPUI position |

## Kept for an existing rule

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Composer buttons | 13 points above the bottom edge | 14 points | The space above the text and below the buttons is equal on purpose, and a test keeps it that way |

## Left to the system

AppKit places and smooths letters itself. Rows share a baseline with GPUI, but
the edges of most letters differ by less than a pixel. Colors converted from a
theme can also differ by one step in a channel.

A comparison in the display's own color profile adds a further 0.3 to 0.5 to
every mean color difference, in areas both apps fill with the same flat color. Pass `--srgb` to the capture to compare what the two
apps drew: their flat colors are then equal.

A paragraph whose very last space does not fit keeps its last word on the line.
AppKit asks about a break only when more text follows.

The scroll bar's thumb is sized from the whole transcript document. GPUI's list
leaves 42 points of padding and border out of that size, so its thumb is longer, and
a transcript that only just overflows shows no bar at all. GPUI also keeps 1 point
around the transcript for a focus outline, so its thumb sits 1 point further in.

GPUI starts a file's name in the changed files card on a whole pixel after its folder.
AppKit draws the path as one line, so the name can sit half a point further left.

## Left to the shared renderer

These come from `crates/peel/src/macos`. Do not offset chat to hide them.

- **Wrap** beside a code panel's first line sits 1 pixel above the language and
  **Copy**. Its title is centered by the button, and the other two by the line.
- Code controls take a row of their own in a 640-point window, where the first line of
  the comparison's code would fit. They keep room for **Copied so far**, which only a
  streaming reply shows.
- A composer hint that wraps, as in a 640-point window, uses the font's own line height.
  Its second line sits about 4 points higher than GPUI's.
- The letters in a sidebar project badge sit 1 pixel right of GPUI's.
- A thread title in the sidebar is cut a letter early. See the
  [other list](mac-screen-differences.md#left-to-the-shared-renderer).

## Comparing the two

The `transcript+wide-auto` and `transcript+compact-auto` scenes stop at the five
states that GPUI was captured in. They clear focus from the composer, so neither
side shows a caret, move the simulated pointer off the reply, so its footer stays
hidden wherever the real pointer rests, and wait until the elapsed label shows the reference's
second. A scene fails if that second has already passed. Only the capture example
does this; the app's focus and clock are unchanged.

`transcript+wide-open` and `transcript+compact-open` open the thinking row, the
tool group and each tool's output in turn, for the matching GPUI captures.

`transcript+wide-cards` and `transcript+compact-cards` show what those scenes
leave out: the changed-files card, an opened edit and new file with their tinted
lines, an answered question, and an edit whose new line wraps. Use
`transcript+wide-light-cards` and `transcript+compact-light-cards` for a light
theme. Their replies are in `examples/appkit/transcript/cards.json`.

On a busy Mac, `files` can be captured with an empty thread list. Compare that state
again when the machine is quieter.

The standard GPUI fixture has no model name. Its hidden reply footer is then one
line in a narrow window, while Peel's names the model and takes two. Scrolled
narrow states sit one footer line, exactly 26 points, apart for that reason:
`read`, `command` and every opened card. The two GPUI sets differ by the same 26
points from each other, and Peel lines up with the matched set.

`python3 scripts/peel_chat.py` captures both apps in all of these states and
scores two sets of GPUI images separately. The standard set keeps that fixture.
The matched set gives the reply the model Peel names. Read positions in the
matched set, and compare scores only within one set and one
[capture method](../README.md#how-peels-images-are-taken). Peel draws into sRGB there.
Pass `--display-profile` to score the display's own profile as well.
