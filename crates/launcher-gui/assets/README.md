# Bundled icons

Lightforge's own chrome, compiled into the binary with `include_bytes!` so it
renders before any asset pipeline has answered. Product art is *not* here: it
comes from the manifest at runtime.

| File | Source | Licence |
| --- | --- | --- |
| `settings.png` | [Lucide](https://lucide.dev) `settings`, stroked white and rendered to 64x64 | ISC, which GPL-3.0 may redistribute |
| `chevron-down.png` | [Lucide](https://lucide.dev) `chevron-down`, stroked white and rendered to 64x64 | ISC, which GPL-3.0 may redistribute |
| `plus.png` | [Lucide](https://lucide.dev) `plus`, same treatment | ISC |
| `arrow-left.png`, `arrow-right.png` | Lucide `arrow-left` / `arrow-right`, same treatment | ISC |
| `arrow-up-right.png` | Lucide `arrow-up-right`, stroked white and rendered to 64x64 from a viewBox cropped to its ink (`6 6 12 12`) | ISC |
| `file-text.png` | Lucide `file-text`, same treatment | ISC |
| `bug.png` | Lucide `bug`, same treatment | ISC |
| `message-square-quote.png` | Lucide `message-square-quote`, same treatment | ISC |
| `power.png` | Lucide `power`, same treatment | ISC |
| `ellipsis.png` | Lucide `ellipsis`, same treatment | ISC |
| `download.png` | Lucide `download`, same treatment | ISC |
| `close.png` | Lucide `x`, same treatment. Named `close` because `x.png` is the X brand mark below | ISC |
| `package.png` | Lucide `package`, same treatment | ISC |
| `sliders-horizontal.png` | Lucide `sliders-horizontal`, same treatment | ISC |
| `credit-card.png` | Lucide `credit-card`, same treatment | ISC |
| `discord.png` | [Simple Icons](https://simpleicons.org) `discord`, filled white, 64x64 | CC0 |
| `x.png` | Simple Icons `x`, same treatment | CC0 |
| `kofi.png` | Simple Icons `kofi`, same treatment | CC0 |
| `paypal.png` | Simple Icons `paypal`, same treatment | CC0 |
| `wordmark.png` | Lightforge's own wordmark, drawn art, 563x72 | GPL-3.0, like the code |
| `steam/*` | Built by `steam/make.sh` from the app icon and the wordmark: what Steam shows for the Lightforge shortcut | GPL-3.0, like the code |

The icons above are white with an alpha channel, 64x64, and drawn small (18pt for the cog,
16pt for the band's two marks): one source at a size no display asks to
upscale.

`arrow-up-right.png` is trimmed, like the band marks and unlike the menu
column: it is drawn beside a word in the navigation row, where a box of empty
margin would push it away from its label and make `OUTBOUND_GLYPH` mean
something other than the size it renders. Cropping the viewBox rather than the
rendered PNG keeps all 64 pixels on the mark itself.

The two band marks, `chevron-down` and `plus`, were trimmed to their own ink
and then scaled so their strokes land on the same width: Lucide draws a chevron
narrower than a plus inside the same 24pt box, and side by side in the band that
reads as two different weights rather than two members of a set. The menu icons
are **not** trimmed, deliberately. They are read down a column against their
labels, where a shared box keeps the labels aligned and the marks optically the
same size; trimming each to its ink would make a wide one loom over a narrow one.

`discord.png`, `x.png`, `kofi.png` and `paypal.png` are brand marks, so the
CC0 licence covers the files rather than the trademarks: they are fine as
links to those services, and must not be restyled or used to imply any of
those companies endorses Lightforge. They are
filled where the Lucide set is stroked, which is why they sit in squares of
their own rather than in the menu's icon column.
