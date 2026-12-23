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
| Settings links in a short window | Stop at the row's edge | Scroll 4 points further | The focus ring stays visible |

## Pages with a different design

- **Appearance:** Peel adds menus for the color scheme and each theme, **Manage
  themes** and **Chat width**.
- **Environments:** Peel adds a refresh button, and a sentence under **Sharing**
  while nothing is linked.
- **Browser:** Peel shows the chosen search engine's mark. GPUI leaves a gap in
  these captures because its image has not loaded.

## Missing from Peel

GPUI offers these in **Sharing** and Peel has nothing behind them yet: **Share
favorite models**, linking another computer's projects, and **Shared keyboard
shortcuts**. They make GPUI's compact Environments page taller.

## Limits of the captures

- Peel keeps the view behind a dialog as it was. While Settings is open, the footer
  still names the last app, and GPUI's shows **Apps** and a selected gear.
- Vault is captured while it loads in both apps, because its entries come from a
  running owner app. Environments uses an empty synthetic list.
- Providers are captured during the first check. Peel offers **Add provider** after
  that check finishes.
- With nothing saved, Peel starts dark and GPUI follows the system. The fixture saves
  **System** for both.
- The Keyboard shortcuts file button is disabled in Peel's fixture, which has no
  shortcuts file.

## Half points

GPUI lays out fractions of a point. A 13-point heading is 19.5 points tall, and a
control can start on a half point. On a Retina display that is one whole pixel. The
Settings pages use the same heights through `View::exact_height`, and labels and
button titles with a `line_height` are centered on the font's exact metrics.

Give a new row its real height. Do not add a spacer to make up for a rounded one.

These still sit 1 or 2 pixels from their GPUI position:

- the slash in the header and in the Settings search hint
- the group labels in the Settings sidebar
- agent names in the Providers list

The compact Providers page is 3 points taller than GPUI's above **Advanced**.
