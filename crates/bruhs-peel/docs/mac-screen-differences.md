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
| Tasks below 820 points | No search field | **Search tasks** above the list | Search stays available beside open details |
| Task list beside details | Columns run under the details | Titles only | Every title stays readable |
| Task sidebar | No link back | A **Chat** link | Chat stays one press away |
| Review toolbar | No whitespace button | A **¶** button | Whitespace changes can be shown |
| Vault while loading | **Secret providers** opens | The row waits | Its settings need the loaded vault |
| Diff rows | Color starts at the panel edge | Color starts 4 points in | The resize handle needs that strip. A full-width diff covers it |

## Pages with a different design

- **Appearance:** Peel adds menus for the color scheme and each theme, contrast
  buttons, **Manage themes**, visible word-wrap choices and **Chat width**. GPUI uses
  a contrast slider and a word-wrap menu.
- **Environments:** Peel adds a refresh button and a hint while there are no remotes.

## Missing from Peel

GPUI offers these and Peel does not. Each moves the rows below it.

- **Browser:** **Agent browser access**, and the search engine's logo.
- **Environments:** **Environment icon** and the **Sharing** section.
- **Vault:** **Connected accounts**.

## Limits of the captures

- Peel keeps the view behind a dialog as it was. While Settings is open, the footer
  still names the last app, and GPUI's shows **Apps** and a selected gear.
- Vault is captured while it loads in both apps, because its entries come from a
  running owner app. Environments uses an empty synthetic list.
- GPUI shows **Review agent work** in task details. Peel shows it only when a
  workbench is connected, so the fields below it are higher in Peel.
- Providers are captured during the first check. Peel offers **Add provider** after
  that check finishes.
- With nothing saved, Peel starts dark and GPUI follows the system. The fixture saves
  **System** for both.

## Still to fix

These come from the diff renderer that Review shares with chat: the + and −
signs sit about 5 points closer to the code, lines with emoji sit up to 2 points
higher, and row color stops about 9 points before the right edge.
