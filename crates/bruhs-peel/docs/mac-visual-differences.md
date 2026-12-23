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
| Failed tool row | A red × before the arrow | "(failed)" after the title | The words are read aloud and do not depend on color or a small icon |
| Project in the header while a reply runs | Looks available | Dimmed | The project is locked until the reply ends, and the button is disabled |
| Model name in a narrow composer | Shortened first, to "S…" | Keeps more letters, "So…" | The name stays useful |

## Kept for accessibility

| Where | GPUI | Peel | Why |
|-|-|-|-|
| **Interrupt** fill | A lighter red, 3.9:1 against its text | A darker red, 5.5:1 | Text needs 4.5:1. A test checks every theme |
| Folder and microphone in a narrow window | Packed closer together | Each keeps a 32-point target | The folder sits 1 point, the slash 2 points and the microphone about 6 points from the GPUI position |

## Kept for an existing rule

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Composer buttons | 13 points above the bottom edge | 14 points | A test keeps the space above the text and below the buttons equal |

## Left to the system

AppKit places and smooths letters itself. Rows share a baseline with GPUI, but
the edges of most letters differ by less than a pixel. Colors converted from a
theme can also differ by one step in a channel.

## Comparing the two

The `transcript+wide-auto` and `transcript+compact-auto` scenes stop at the five
states that GPUI was captured in. They clear focus from the composer, so neither
side shows a caret, and wait until the elapsed label shows the reference's
second. A scene fails if that second has already passed. Only the capture example
does this; the app's focus and clock are unchanged.
