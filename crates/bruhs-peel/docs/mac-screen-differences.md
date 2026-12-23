# How Mac Settings, Tasks and Review differ from the GPUI reference

These screens follow the GPUI app's gutters, row heights, type and stacking at
narrow widths. The differences below remain, and each one costs color or
structure score in `scripts/peel_screens.py`. Do not hide these areas, move an
image or raise a limit to make a comparison pass. Chat has
[its own list](mac-visual-differences.md).

## Kept for their function

| Where | GPUI | Peel | Why |
|-|-|-|-|
| Settings links in a short window | Scroll without a bar | Show a scroll bar | People can see that more pages follow |
| Task rows | A status dot | A checkbox | A task can be completed from the list, by keyboard and in VoiceOver |
| Tasks below 820 points | No search field | **Search tasks** above the list | Search stays available beside open details |
| Task list beside details | Columns run under the details | Titles only | Every title stays readable |
| Diff rows | Color starts at the panel edge | Color starts 4 points in | The resize handle needs that strip. A full-width diff covers it |

## Pages with a different design

Appearance and Browser hold different controls. On a compact window, GPUI picks a
provider from a menu and Peel keeps the list beside its settings.

## Limits of the captures

- Environments and Vault read a running owner app. Peel shows its offline message
  in this fixture, so these pairs only check the frame and the links.
- GPUI lists Devices, Scheduled tasks and other pages that the Peel fixture does
  not offer. The links below them sit at different heights.
- GPUI shows **Review agent work** in task details. Peel shows it only when a
  workbench is connected, so the fields below it are higher in Peel.
- Peel's capture leaves the first task highlighted after using the keyboard.

## Still to fix

These come from the diff renderer that Review shares with chat: the + and −
signs sit about 5 points closer to the code, wrapped lines sit up to 2 points
higher, and row color stops about 9 points before the right edge.
