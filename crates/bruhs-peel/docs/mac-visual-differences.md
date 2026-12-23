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
| Edits and new files in an opened tool row | Old and new lines are paired by position, signs are dimmed to 60%, and the counts sit at the right edge | Unchanged lines stay unchanged when a line is added above them, signs keep the full text color, and the counts follow the path | The diff shows only what changed, the signs stay readable without color, and the counts are read and copied with the path |
| Padding around an opened diff | None: rows touch the header rule and the bottom edge | 9 points above the first row and below the last, in that row's tint | Every opened card shares one inset, so a tool's output does not shift when its kind changes |
| Several questions asked at once | The row opens empty | Each question with its options, then the answer | The words were sent, so an opened row shows them |
| Changed files under a reply | Counts sit at the right edge, and **Open diff** is a bordered button | Counts and **Open diff** follow the text | The card is part of the transcript text, so selection, copy and find reach it |
| Scroll bar | Hides two seconds after a scroll | Stays while the transcript overflows | It shows that there is more to read |
| Project in the header while a reply runs | Looks available | Dimmed | The project is locked until the reply ends, and the button is disabled |
| Model name in a narrow composer | Shortened first, to "S…" | Keeps more letters, "Son…" | The name stays useful |

## Kept for accessibility

| Where | GPUI | Peel | Why |
|-|-|-|-|
| **Interrupt** fill | A lighter red, 3.9:1 against its text | A darker red, 5.5:1 | Text needs 4.5:1. A test checks every theme |
| Folder in a narrow window | Packed closer together | Keeps a 32-point target | The folder sits 1 point and the slash 2 points from the GPUI position |

## Kept for an existing rule

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Composer buttons | 13 points above the bottom edge | 14 points | The space above the text and below the buttons is equal on purpose, and a test keeps it that way |

## Left to the system

AppKit places and smooths letters itself. Rows share a baseline with GPUI, but
the edges of most letters differ by less than a pixel. Colors converted from a
theme can also differ by one step in a channel.

GPUI moves a word to the next line when the space after it does not fit. AppKit
lets that space hang past the edge, so a paragraph such as opened thinking can
break one word later.

## Comparing the two

The `transcript+wide-auto` and `transcript+compact-auto` scenes stop at the five
states that GPUI was captured in. They clear focus from the composer, so neither
side shows a caret, move the simulated pointer off the reply, so its footer stays
hidden wherever the real pointer rests, and wait until the elapsed label shows the reference's
second. A scene fails if that second has already passed. Only the capture example
does this; the app's focus and clock are unchanged.

`transcript+wide-open` and `transcript+compact-open` open the thinking row, the
tool group and each tool's output in turn, for the matching GPUI captures.
