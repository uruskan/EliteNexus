# Elite Nexus design

How the app looks and why. Every page, card, control and chart follows this, and so does every new feature. The
colours are the app's own (`theme.rs`); what this document fixes is how they are used, the type scale, the components
and the charts.

The target look is drawn in the redesign canvas (Dashboard, Market, Statistics, Navigation, and a UI kit of
Foundations, Components and Charts): https://claude.ai/artifact/Lm36M4DhF6kddgVyoY517V. It is private to the
maintainer and uses sample data. This file is the written source of truth; the canvas is the picture. The app is not
there yet: see [Moving the app to this design](#moving-the-app-to-this-design).

## Principles

1. **Quiet until it matters.** Surfaces are neutral charcoal. A colour always means something, and nothing is coloured
   for decoration: meters, badges and numbers stay neutral until they need attention.
2. **Orange is for acting, and for you.** The primary button (one per view), the selected tab, links, your position
   and your progress. Never card titles, never decoration.
3. **Hierarchy comes from size and weight, not colour.** Card titles are small, semibold and DIM, with no tinted icon.
   At most one large figure per card.
4. **The number reads first.** Units are smaller and DIM (`19.6 ly`). Big amounts are compact (`27.63 B Cr`) with the
   exact value next to them or in a tooltip. A zero is shown in DIM, so the values that matter stand out. Columns of
   numbers are right-aligned with tabular figures.
5. **Explain, don't just show** (the honesty rule in AGENTS.md). Say where data comes from, how fresh it is and what it
   can't show, in a source note under the data.
6. **Names are copyable.** Every system, station or carrier name a commander might paste into the game has a visible
   copy button, not an invisible click-to-copy label.
7. **Legible for everyone.** Text is at least 4.5:1 against what's behind it and at least 12 pt. Controls are 28 to 36
   pt high (44 where touch is likely). A status colour always comes with an icon or a word.

## Colour

The names are `theme::pal`'s. Contrast is measured on a card (`CARD`).

### Surfaces

| Token | Hex | Use |
|---|---|---|
| `WINDOW` | `#1C1C1E` | Behind everything |
| `SIDEBAR` | `#28282B` | The floating sidebar |
| `CARD` | `#2C2C2E` | Cards and grouped lists, no border |
| `CARD_HI` | `#3A3A3C` | Chips, icon tiles, secondary buttons, hairlines inside a card, meter tracks |
| `CONTROL` | `#4E4E52` | The selected segment, pressed controls |
| `FIELD` | `#212124` | Text fields, the track of a segmented control, wells and callouts inside a card |
| `SEPARATOR` | `#3C3C3F` | Hairlines on the window |

Cards have no border; hairlines separate rows inside them. Only floating things (popovers, menus, tooltips, toasts) get
a shadow.

### Text

| Token | Hex | On a card | Use |
|---|---|---|---|
| `TEXT` | `#F5F5F7` | 12.8:1 | Values, names, anything read first |
| `DIM` | `#BEBEC2` | 7.5:1 | Labels, captions, units, card titles, zeros |
| `FAINT` | `#6E6E73` | 2.8:1 | **Not for text.** Hairlines, separator dots, disabled controls |
| `QUIET_MARK` | `#98989D` | 4.9:1 | **Not for text.** Lines and marks that stay quiet next to data: a map's scale, idle markers, the trailing side of a bar |

Why `DIM` is this light: secondary text here is 12 to 13 pt, and at 100 % on a Windows screen that is 12 to 13 pixels.
Text that size needs APCA Lc 60 or more to read without effort. `DIM` gives Lc 63 on a card, while the earlier
`#98989D` gave Lc 43, which read as washed out. It still sits clearly under `TEXT` (Lc 97). Labels over values keep
their step through weight as well as colour, and grey alone shouldn't be the only thing that tells "none" from "some".

### Accent

| Token | Hex | Use |
|---|---|---|
| `ACCENT` | `#FF9F0A` | Primary button, selected tab bar, links, progress, the current position |
| `ACCENT_SOFT` | `#FFB340` | Hover on an accent fill |
| `ACCENT_BG` | `#4A3414` | Tinted chips and badges ("Docked", "First logged ×5", the chosen chip) |
| `ON_ACCENT` | `#201402` | Text and icons on an accent fill |

### Meaning

| Token | Hex | Means |
|---|---|---|
| `GOOD` | `#30D158` | Fine, done, open, fresh; a switch that is on |
| `WARN` | `#FFD60A` | Check this: stale prices, low fuel |
| `BAD` | `#FF453A` | Danger, loss, wanted. As text use `BAD_TEXT` (`#FF6961`): `BAD` is only 4.1:1 on a card |
| `BLUE` | `#0A84FF` | Information. As text on a card use `BLUE_TEXT` (`#409CFF`): `BLUE` is 3.8:1 there |
| `CYAN` | `#64D2FF` | Neutron stars, fuel |
| `INDIGO` | `#7D7AFF` | Fleet carriers |
| `GOLD` | `#FFCC00` | Squadron carriers |

A tinted badge is the colour at 14 to 18% behind the same colour as text. Banners use the colour at 11 to 14% behind
`TEXT` and `DIM` text, with the icon in the colour.

### Data colours (charts only)

Series take these in this order (`pal::data::SERIES`) and keep them when a filter removes others:

| # | Hex | From |
|---|---|---|
| 1 | `#0A84FF` | `BLUE` |
| 2 | `#CE7F06` | `ACCENT`'s hue, one step darker |
| 3 | `#01A6BD` | `TEAL`, one step darker |
| 4 | `#FF375F` | `PINK` |
| 5 | `#BF5AF2` | `PURPLE` |
| 6 | `#B48F00` | `GOLD`, one step darker |

The darker steps exist because orange, teal and gold are much lighter than blue and would outweigh it as equal series.
In this order, neighbouring series stay apart for colour-blind readers (checked with simulated protanopia and
deuteranopia on `CARD`), and the first three stay apart from each other too: a scatter or a map uses only those. More
than six series: fold the rest into "Other" or split the chart.

- One series: `#0A84FF`.
- Amount (heat maps), none to most (`pal::data::HEAT`): `CARD_HI`, then `#004389` `#0058B0` `#056FD8` `#1786FF`
  `#63A6FE`.
- In and out (`pal::data::IN`, `OUT`): in `#0A84FF`, out `#CE7F06`, either side of a `#48484A` line
  (`pal::data::BASELINE`).
- Status colours never stand for a series, and series colours never stand for a status.

## Type

Inter, bundled, in its static weights. The canvas's 550 is Medium and its 650 is SemiBold. Each role is a constant in
`theme::role` (`role::CARD_TITLE.text("Commander")`, `role::FIGURE.font()`), so code names a role, not a size.

| Role | Size / line | Weight | Example |
|---|---|---|---|
| Figure | 28 / 34 | SemiBold, −0.03 em | `27.63 B Cr` |
| Page title | 24 / 30 | SemiBold, −0.02 em | a page's title in the Roomy header (the Kit shows it) |
| Page title, compact (`PAGE_TITLE_COMPACT`) | 20 / 26 | SemiBold, −0.015 em | none since the header bar |
| Heading | 20 / 26 | SemiBold, −0.015 em | Kestrel Mk II; a page's title in its header bar |
| Card title (panel) | 15 / 20 | SemiBold | Money in and out |
| Card title (summary card) | 13 / 18 | SemiBold, `DIM` | Commander |
| Body | 14 / 20 | Regular | |
| Secondary | 13 / 18 | Regular, `DIM` | Docked at TCG BARBAROS in Orrere |
| Label | 12 / 16 | Medium, `DIM` | Prices no older than |
| Mono | 12 / 16 | Regular | `KFK-L3V`, `14:31` |

- Nothing is smaller than 12 pt.
- Letter spacing is `TextFormat::extra_letter_spacing`, only from 20 pt up.
- Tabular figures: egui shapes text with HarfRust, so a font's default features apply, but it can't ask for an
  optional one such as `tnum`. `tools/fonts/freeze_tabular.py` (standard library only) writes copies of Inter Regular,
  Medium and SemiBold whose character map sends the digits to Inter's tabular ones (`data/fonts/inter/*-tnum.ttf`).
  Only the digits change: Inter's `tnum` would also widen the hyphen to a digit's width, which a date or an ident
  doesn't want. `theme.rs` bundles the copies as families of their own: `role::BODY.tabular()` and the like for table
  columns, `role::AXIS` for chart axes. Big standalone figures keep Inter's proportional digits.
- Mono is for identifiers and times only. It is Hack, the monospace font egui bundles itself (eframe's
  `default_fonts`), so it's the same on every system. The canvas shows JetBrains Mono, which would have to be
  downloaded and bundled; Hack is already in the exe.

## Space and shape

- Spacing on a 4-pt base: 4, 8, 12, 16, 20, 24, 32, 48 (`theme::space`, `S4` to `S48`, each named for its value).
- Cards pad 16 and sit 16 apart (`space::CARD_PAD`, `CARD_GAP`). Rows inside a card are 9 to 12 apart with a hairline
  between them.
- **One gap between page-level blocks: 16.** Any two blocks stacked on a page are `CARD_GAP` apart, whatever they are:
  cards, a filter card and its results line, a banner, a row of tabs inside the page, a row of painted choices, an empty
  state. A page writes no number there: `widgets::page_gap` moves down to the next block, whatever the item spacing
  (`add_space(GAP)` alone gives 24). The components end the same way: a banner keeps nothing extra under it, an empty
  state at page level has no room of its own around it (inside a card it keeps 32 above and 24 under), and a closed
  results line takes no room and no gap, so the card above keeps one gap under it. Section headings are the exception
  on purpose: 18 above and 10 under, nearer what they head. Inside a card nothing changes: `block_gap` (18), `divider`,
  rows. `tools\dev\spacing-check.ps1` measures this.
- Corners (`theme::corner`): chips 6, controls 8, callouts and banners 10, cards 14, sidebar 16, pills and toolbar
  buttons fully round (`corner::ROUND`).

## Page anatomy

Settings › Display › Header and tabs (`settings::HeaderSize`) picks the header: Compact, the header bar below and the
default at every window size, or Roomy, the tall header further down. Old files' `"automatic"` and any value this
version doesn't know read as Compact.

1. **Header bar** (`App::page_header`): one panel in the sidebar's material (`SIDEBAR`, `corner::SIDEBAR`), its top
   level with the sidebar's (10 from the window's edge), from the page's left edge to the right edge of the cards
   under it (`widgets::GUTTER` short of the page's); content starts 16 under it. Inside: 8 above and below, 20 at the
   left (the title lines up with the text inside the cards), 12 at the right. Row 1 is 36 tall: the title in
   `role::HEADING`, 12 further the line with the commander's own figures ("Docked at TCG BARBAROS in Orrere", "5
   engineers unlocked") in `role::SECONDARY`, and at the right the toolbar capsule (credits, the EDDN rate with a small
   trend line, the live state) and the round toolbar buttons. A line that only says what the page is (`page_about`:
   Market, Logbook, Settings…) is never shown: it is the title's tooltip, always (`title_line`). A figures line too
   long for its room ends in an ellipsis, whole in its tooltip; the capsule shortens first, as before.
2. **Section tabs:** a page's own tabs are pills in the bar: 32 tall, 12 inside, the sidebar row's corner, `role::BODY`
   in `DIM`; the current one on `CARD_HI` in `TEXT` SemiBold, as the sidebar marks the current page; a hovered one on
   the sidebar's hover (`widgets::row_hover`). No accent bar. When the title, the figures line, the tabs, the capsule
   and the buttons fit on one row at their natural widths, the tabs sit on row 1 after a 1-pt hairline (bar 52 tall);
   otherwise on a second row 4 under it, starting 12 left of the title so the current pill's text lines up under it
   (bar 88). The figures line is never dropped to make one row. Neither the line nor the capsule counts as it is now:
   the line counts as a fixed 340 pt (`BAR_LINE_ROOM`; longer, it ends in an ellipsis with its tooltip, as
   Exploration's "all sold, the last on …" can), the capsule at its widest for the current settings (`capsule_room`:
   the feed on counts as its rate with the trend line, credits and uploads a digit longer, the longest state). So the
   bar's height changes with the window, the page or a setting, never when the feed connects or data is sold. Which one is decided each frame (`widgets::bar_one_row`) and remembered per page: on
   two rows the bar goes back to one only with 24 pt to spare (`BAR_ROW_HYSTERESIS`), so a window dragged across the
   edge doesn't make it flap. The Station tab's filter row and legend end with the bar, as its markets do.
   Too many for row 2, the tabs close up and then wrap inside the bar; in a large window none goes under More.

   Each page keeps its tabs as a `TABS` constant, so the bar knows them, and its height, before the page draws: the
   bar is the right height in the very frame a page or tab changes, and nothing under it jumps. The bar draws the
   pills; the page's own `widgets::page_tabs` call gets the tab clicked there in the same frame and takes no room
   (where no bar drew them, it draws ordinary `tabs`). Tabs a page draws lower down (the details of Fleet › Plan a loadout's figures,
   Fleet carrier's) are ordinary underline `tabs`.

   **Compact header bar.** In a small window the bar is tighter: 6 above and below instead of 8, 12 under it instead
   of 16, and on its second row the tabs that don't fit go into a menu opened by "More N" with a caret at the row's
   right end, in their order (the selected tab always shows, taking the last place when it would be in the menu);
   they never wrap. At 1000x760 Market's content starts 106 pt down, the Dashboard's 70. `widgets::compact` says
   which this frame: the app resolves Settings › Display › Header and tabs (`settings::HeaderSize`) at each frame's
   start. The bar is compact in a window narrower than 1200 pt or lower than 900 pt (`COMPACT_BELOW_WIDTH`,
   `COMPACT_BELOW_HEIGHT`), measured in points, so larger text counts as a smaller window; the size alone decides, so
   it can't flip back and forth while a window is dragged. Ordinary tabs on their own (not in a row of other
   controls) are one row 32 high there too (`tabs_compact`), with the same More menu.

   **Roomy header** (`App::roomy_header`), when chosen: no panel. 28 from the window's top (18 under the bar's top),
   the title in `role::PAGE_TITLE` with the line 2 under it in `role::BODY` `DIM`: the commander's figures where the
   page has them, otherwise what the page is (`page_about`), which Hide explanations moves into the title's tooltip.
   The block is 56 tall on every page, line or not, so nothing moves when a line comes or goes. At its right, centred
   on it, the toolbar capsule and the round buttons, shortening as in the bar. 24 under it the page's tabs as underline
   `tabs` (40 tall, the selected one in `TEXT` with the accent bar, a hairline under each row), as wide as the cards;
   they close up and then wrap onto as many rows as they need at any window size, and never go under More (Roomy is
   never `compact`). Content starts 16 under the last row of tabs, 24 under the title block on a page without tabs:
   at 1600x1000 Market 164 pt down (one row of tabs; 114 under the bar), the Dashboard 108 (78); at 1000x760 Market's
   10 tabs take two rows (204; 106 under the compact bar).
   The header draws the tabs in its own flow and hands the click to the page's `page_tabs` as the bar does, and
   their rows follow the width alone (`roomy_tabs`), so a dragged window never flaps between rows. Ordinary tabs lower
   in a page are never compact under Roomy either: they wrap as the header's do.

   Notices and the update banner sit under the bar (or the Roomy header's tabs), as wide as it; toasts start 12 under
   it. A view without the bar (reading the journals, no commander yet) starts 18 lower, where the page started
   before.
3. **Filters:** one card above everything they scope, each control with its label above it; the result count and time
   under it. A filter never sits inside one chart's card. A view that fills the window and runs short of height (Market
   › Station) may fold the card into one slim row: the same controls without labels (their tooltips say them), the
   count at the row's right end and the sentence under the card in an info icon's tooltip beside it.
4. **Content:** cards in a responsive row (`widgets::cards`), 16 apart; one hero figure per view at most.
5. **Notes:** sources and caveats inside the card they explain, at its end, as an `explain` row (closed until clicked); a one-line credit or source as a `footnote` in that card. Nothing lies loose under the last card.

**The sidebar** floats 10 from the window's edges on `SIDEBAR`: 248 wide with the pages' names under their group
labels, or a 68-pt rail of icons (`App::sidebar`, `wide`). The rail loses nothing but room: each icon's tooltip names
its page, the current page keeps its `CARD_HI` row and turns its icon `ACCENT`, the app's tile says the version, a newer
version is an `ACCENT` arrow under the tile, and the commander's initials keep their tooltip and click. Which one shows
is Settings › Display › Sidebar (`settings::SidebarSize`: Automatic, Full, Icons; Automatic is the rail under 1180 pt,
`ICONS_BELOW_WIDTH`). A handle on the sidebar's edge (`sidebar_handle`) switches it by hand: a 14-pt caret halfway
down, in the gap between sidebar and page so it never covers the page, `DIM` at rest and `TEXT` on a 16 by 40
`CARD_HI` chip under the pointer or with keyboard focus (an `ACCENT` ring then), pointing the way the sidebar will
go; the whole gap, 64 high, takes the click. A click sets Full or Icons, the opposite of what shows, so it works in a
window of any size, and the choice is saved; Automatic comes back only through Settings. No animation: the panel
changes width in one frame. The page's side margins follow the window (28, or 24 under 1180 pt), not the sidebar.

**Texts that close.** Room is what a page is shortest of, and a commander reads a page's explanation once. The rule: a
text that takes a row can be closed, and closing it gives the row back. So the sentences under the filters
(`results_note`: what a view shows, then its `fact` on a line of its own; `results_line`: a fact alone) end in one
close mark that closes all of it, and blue news (`info_banner`, `progress_banner`, `state_banner`) closes too; closed
stays closed across starts, Settings › Display hides them all at once or brings back all that was closed. Closed, the
info icon and the count go to the right end of the filter card's last row, measured in the same frame, the same place
on every page (the count sits at the right in the open row too, so it doesn't jump sideways): level with the controls,
or, where the controls fill their line (a window width where the last control just fits), on that row's labels' line
past its last label, which is nearly always free. A row of the icon and the count stays only when both are full or no
card sits right above. A fact closed this way is still
there: the icon's tooltip gives the sentence and then the fact, live, and AGENTS.md's honesty rule allows a cap to be
told in a tooltip. What may not close: a warning or danger (it stays while it applies) and a line that says what to do
now or answers a click (`results_line_open`). A legend a page draws itself (Market's freshness
dots) closes with the same `close_mark` and `closable` state and leaves nothing behind, because each thing it explains
says it in its own tooltip (`freshness_says`). Closing eases over 150 ms (what's under it moves up, never jumps), and
nothing repaints once it's still.

## Components

What to use, from `widgets.rs`, and for charts `charts.rs` (see Charts). The kit page (`--page Kit`, not in the
sidebar) shows each one in each of its states with sample data.

| Component | Function | Rule |
|---|---|---|
| Card | `card`, `card_with`, `card_tinted`, `card_tinted_with`, `panel` | Plain cards keep a `DIM` title and no border; `card_tinted` / `card_tinted_with` carry a semantic title tint and 1-pt rim (with 15-pt inner margin so outer height stays 16-pt parity); a `panel` holds a chart or a table: a 15-pt title and a line saying what it shows |
| Figure | `stat` | Value in `TEXT`, unit smaller in `DIM`; colour only on a change, with a sign and an arrow |
| Stat tile | `StatTile` | Label, value, comparison with a named period, trend line in `GRAY` with the latest point in `ACCENT`; `detail` adds a second line, `trend_at_bottom` sets the trends level along a row |
| Key and value rows | `kv_list` (`kv` in a `Grid`) | Label `DIM` left, value `TEXT` right, hairline between rows |
| Settings card | `settings_card`, `Group::row`, `Group::switch`, `Group::stacked`, `title_state` | A section of settings: a panel title with its state at the right, then rows on hairlines, each a label, one line saying what it does and the control at the right; a control too wide for that (a folder, a long name) goes under its label across the card, never cut short |
| Meter | `bar`, `neutral` | 4 to 6 pt; neutral (`TEXT` at 82%) until a threshold, then `WARN` or `BAD` with a word |
| Segmented control | `segmented` | A few exclusive options; `FIELD` track, `CONTROL` for the selected segment |
| Section tabs | `page_tabs`, `tabs` | A page's own tabs are pills in its header bar (`page_tabs`, drawn by `bar_tab_row`; Page anatomy), or underline `tabs` under the Roomy header. Tabs lower in a page are `tabs`: underline style; when they don't fit, they first close up (12 pt inside each tab, down to 7) and only then wrap onto a second row at their usual room; `segmented` keeps the pill. Compact: one 32-pt row, the rest under More (`tabs_compact`) |
| Switch | `switch`, `toggle` | Settings that act at once; `GOOD` when on |
| Checkbox, chip toggle | `chip_toggle` | Options inside a form; accent when on |
| Colour choices | `colour_choices` | Options that are colours (a HUD theme): compact chips on `FIELD`, a dot in the colour and the name, as wide as the name and wrapping whole, the picked one ringed in the accent |
| Monospaced well | `mono_well` | Monospaced text, or fields of it (a matrix's numbers, a pasted theme), on a `FIELD` well inside a card |
| Stepper | `number_field`, `whole_field`, `limit_field`, `stepper` | One shape for every number you type or step: the 36-pt form field with − and + inside its box (`stepper` is a `whole_field` stepping by 1); never a slider that rescales the page while it's dragged, never a capsule. A button in a row of them is `action_tall` (`search_action` for a search, `busy_tall` while it runs) |
| Fields and search | `search_field`, `combobox_grouped` | Label above, help or error below; a search is one box with its results grouped under it |
| Form fields | `text_field`, `text_edit_field`, `number_field`, `whole_field`, `select`, `action_tall` (`FIELD_H`) | A form's row: fields 36 high, each under its label (`labelled`); numbers in a stepper box (type, drag or step); the action ending the row as tall as the fields |
| Buttons | `primary_button`, `button`, `ghost_button`, `destructive_button`, `busy_button`, `icon_button` | One primary per view; destructive is red text with a red hairline; icon buttons have a tooltip |
| Badge | `badge`, `badge_dot`, `badge_mono` | A state or a tag: tinted only when the colour means something |
| Tags that wrap | `badge_wrap`, `badge_wrap_tips`, `badge_wrap_height` | Badges wrap onto more lines and the row grows with them, never cut off; a table row takes its height from `badge_wrap_height` (`Body::heterogeneous_rows`) |
| Freshness | `freshness` | A dot and "18 h ago": `GOOD` under 1 h, `GRAY` to 12 h, `WARN` older |
| System name | `system_name`, `copy_button`, `copy_icon` | Name with a visible copy button; "Copied" toast |
| Table | `table`, `th`, `th_sort`, `td_num` | Hairlines instead of stripes; headers 12 pt `DIM` with the sort arrow; numbers right-aligned and tabular; a name over its system in a two-line cell |
| Page that scrolls | `page_scroll`, `GUTTER` | A page that scrolls itself keeps a 12-pt gutter at its right, always, that its content never enters: the scroll bar never covers a card's edge, a selected row's ring or a table's last figures, and the layout doesn't move as the bar comes and goes. A table or list scrolling inside a card gets room beside its bar from the theme |
| Long list in a card | `capped_list` | Capped in height, scrolling inside with its scroll bar showing, so the cards beside it keep their height; a short list takes only the room it needs |
| Banner | `banner`, `banner_with` (`Tone`), `info_banner`, `progress_banner`, `state_banner` | Info, warning or danger: what happened, what it means, what to do, in one paragraph; buttons at the right. Blue news or a promise worth reading once is an `info_banner`, with an X at its top right that closes it for good (by a key, never its words); work in progress is a `progress_banner`, which closes to a small hourglass and its title while the work runs (hover for the text, click for the banner) and leaves nothing once it's done; a state that holds for now and changes what you see ("The game is running: these colours show after a restart") is a `state_banner`, which closes the same way to an info icon and its title. A yellow or red banner, and a blue one that says what to do now or states a fact about the result under it ("so the search was widened to 250 ly"), stays a plain `banner` with no close |
| Toast, tooltip | `toast`, `toast_refused`, `on_hover_ui` | Short; a toast says something happened (at the bottom, clear of the alerts), its check green; `toast_refused`, with a yellow mark, that a click did nothing and why ("No room for another pin"); a tooltip explains a column or a control |
| Empty state | `empty`, `empty_with` | Icon in a circle, a title, one line saying how to fill it, an optional action; inside a card 32 above and 24 under, on the page only the page's gap |
| Loading | `loading` | Keep the last results, dimmed, with a thin progress bar; never blank the page |
| Source note | `footnote` | Info icon, one short line inside a card: where its data comes from, a credit ("Body data © Spansh") |
| Explanation | `explain`, `explain_with` | Anything longer about where a card's figures come from, what it can't show or how it works: an info icon and a short title ("Where these figures come from") at the end of the card it explains, closed until clicked and remembered, the whole text inside. Never loose under the last card, never a long paragraph on top of a card. What changes what to do right now is not an explanation: that stays a visible `callout` or `banner` |
| Hero figure | `hero`, `hero_colored`, `Change` | The view's one big figure (28 pt, unit 16 `DIM`, optionally tinted in a semantic colour such as `pal::GOLD` for credits), the exact value and the change under it |
| Figure row | `figure_row`, `Figure`, `key_figures` | Two to four figures, 22 pt with the unit 13 `DIM` and the label under; a zero in `DIM`; `key_figures` puts the labels over the figures with a colour key before each, heading the chart they key |
| Instruments | `instruments`, `Instrument` | A strip of a page's main figures that stays in view while the rest changes (Fleet › Plan a loadout): one card, a tile each, the figure at 34 pt counting to its new value, its change under it in `GOOD` or `BAD_TEXT` with what it is against, a 4-pt meter where the figure has a limit, a last line in caption. A tile is a button for its detail (`CARD_HI` while open). `preview` shows a figure a choice under the pointer would give, in `ACCENT_SOFT`. Under 170 pt a tile it drops to the stat-tile size and loses the last line |
| Choice tile | `choice_tile` | A few choices side by side that each say what they do (a module's ratings): the choice at 20 pt, what picking it gains or costs in `GOOD`/`BAD_TEXT`, a last line in `DIM` (its price); `CARD_HI`, the picked one on `ACCENT_BG` with the accent's ring |
| Choice row | `choice_row` | One of a list of choices with its gain at the right (blueprints, armour): `CARD_HI`, picked on `ACCENT_BG` with the ring and a tick; long names end in an ellipsis with the whole name on hover |
| Stat strip | `StatStrip` | A slim card heading a list: a title and its chips, then the figures on the same row (15 pt, `PANEL_TITLE`, the caption under), then a note in `DIM` that wraps to two lines beside them or waits behind an info icon at the strip's end; the figures go on a second row only when one row is too narrow. Use it over a table, where a `figure_row` card would push the rows the commander came for out of view |
| Facts | `facts` | Label over value in two columns |
| Facts line | `facts_line`, `freshness_tag` | The line under a place's name (a station, a ship, a material): the system with its copy button first, each fact a neutral tag ("0.0 ly", "L pad", "1,684 ls"), how fresh as a freshness tag; each piece wraps whole, never dotted plain text that breaks at random |
| Meter (card) | `meter`, `kv_line` | Label and amount over a 6-pt bar; `GOOD` green in the normal range, then `WARN` or `BAD` with the word ("Low · 3.1 / 16 t") |
| Card rhythm | `BLOCK`, `block_gap`, `divider`, `hairline`, `card_bottom`, `card_footer`, `card_fill` | 18 between blocks; what closes a card sits at its bottom, level with the cards beside it; a footer is a `DIM` note and a link; `card_fill` is the height that reaches the row's bottom, for a chart that fills its card |
| Summary beside a table | `beside`, `BESIDE_FROM` | In a wide card, its heading, figures and meter at the left (a third, 320 to 420 pt) and the table they sum up beside them, 32 apart; under 980 pt of card the table goes under the summary |
| Link | `link` | Going to another page or tab: SemiBold accent, underlined on hover; an action is a button |
| Callout | `callout` | A note inside a card about what its figures mean here, on `FIELD` with the tone's icon; news about the whole page is a banner |
| Icon tile | `icon_tile` | An icon on `CARD_HI` leading a row: 28 in a table, 30 in a feed, 36 beside two lines |
| Feed row | `FeedRow` | Time in mono, an icon tile, the text with the system and its copy button, the meta at the right |
| Filters and results | `filter_card`, `Filters`, `labelled`, `results_note`, `results_line`, `note_icon`, `results_count` | Each control under its label in one wrapping card above what it scopes; under it, a line with "N results in X ms" at the right. What the view shows or how to read it is a `results_note` (by a key): a small X after its last word closes it, and an info icon (`note_icon`) just left of the count keeps it in its tooltip, a click bringing it back. Closed with nothing else to show, the icon and the count move into the right end of the filter card's last row (as the Station tab's slim row has them) and the line goes; with no room there they keep a row of their own. A fact about this result (a cap, how far a search reached, "Of the 2,000 nearest") is the note's `fact`, on its own line under the note, or a `results_line` on its own: it never closes, and keeps its row |
| Name cell | `NameCell`, `ratio_bar`, `status_dot` | A table's two-line name cell (tile, name, tag, system with copy); a 48 × 4 bar beside a ratio; a state as a dot and a word |

## Charts

- **Pick the form by the job.** One value is a figure, not a chart. A trend is a line (an area for a single series).
  Comparing amounts is columns or bars. In against out is bars either side of a line. A part of a whole is a segmented
  bar, never a doughnut. An amount over a grid is a heat map.
- **One y axis.** Two measures with different scales are two charts.
- **Thin marks.** 2-pt lines; columns at most 24 pt wide with 4-pt rounded tops; a 2-pt gap between touching marks; an
  area wash under 25% that fades downwards.
- **Quiet frame.** Hairline grid in `CARD_HI`, baseline `#48484A`, 3 to 5 ticks at round values, axis labels 12 pt
  `DIM` with tabular figures (`role::AXIS`).
- **Label the last point or the extreme, never every point.** A legend whenever there are two series or more. Labels
  stay `TEXT` or `DIM`; the coloured mark next to them carries the identity.
- **Hover:** on lines, a crosshair snaps to the nearest day and lists every series; columns and cells show their own
  tooltip; keyboard focus shows the same.
- **Every chart has a table view**, as a Chart/Table switch or a table beside it.
- **Filters scope charts from above**, all of them at once.
- Chart code lives in one module, `charts.rs`, so every chart follows these rules: `line` (an area for one series),
  `columns`, `bars` (amounts by name, a row each: largest first for a ranking), `in_out` and `in_out_table` (headed like a table,
  under figures carrying the keys), `share_bar` and `share_list`, `heat_map`, with `legend`, `table_view` (the
  Chart/Table switch) and `table`. They are drawn with the painter, as the sampling radar is: egui_plot's look would have needed
  overriding nearly everywhere (its module comment says how), and the app no longer uses it. A gradient wash is a
  `Mesh` with per-vertex colours. `charts::kit` shows every form with sample data.

## A new feature or page: checklist

- [ ] Built from `widgets.rs` and `charts.rs`; no raw `Color32` and no literal font sizes in page code.
- [ ] Orange only on the primary action, the selection, links and "you".
- [ ] Every colour means something and has a word or an icon with it.
- [ ] No text in `FAINT`; nothing below 12 pt; red and blue text use their text tones.
- [ ] Names you might paste into the game have a copy button.
- [ ] The data says where it comes from and how fresh it is; the empty and loading states are written.
- [ ] No loose text under the cards: each note is in the card it explains (`explain`, or a one-line `footnote`).
- [ ] The sentence under the filters has a key of its own and closes, row and all: a `results_note` when it explains (a fact about the result goes in its `fact`), a `results_line` when it is only a fact; `results_line_open` only for what to do now or the answer to a click; a blue banner is an `info_banner` only when it's news, never when it says what to do.
- [ ] The page scrolls through `widgets::page_scroll`: nothing reaches into the scroll bar's gutter (a card's right edge, a selected row's ring, a table's last column).
- [ ] Blocks stacked on the page are 16 apart through `widgets::page_gap`, never a number of the page's own; every card ends with the header bar's right edge.
- [ ] Checked at 1000 px and at 1600×1000 with `tools\dev\shot.ps1`, and with `tools\dev\spacing-check.ps1`.
- [ ] `docs/USER_GUIDE.md` and `CHANGELOG.md` updated when behaviour changes.

## Moving the app to this design

In progress (15 November 2026) on the `ui-overhaul` branch, which goes into main whole, for the next major release. In
order, each step its own change:

1. **Tokens and fonts.** Done. `theme.rs` has the text tones (`pal::BAD_TEXT`, `pal::BLUE_TEXT`), the data colours
   (`pal::data`), spacing (`space`), corners (`corner`) and the type roles (`role`, each a `Role`); Inter with tabular
   figures (`tools/fonts/freeze_tabular.py`); Hack for mono. Nothing uses the new tokens yet, so only monospaced text
   changed, and only on Windows (Linux and macOS had Hack already).
2. **Components.** Done. `widgets.rs` has the components above, restyled in place (cards, figures, meters, badges,
   buttons, notes, underline tabs, tables with hairlines) or new (stat tile, freshness, copy buttons, banner, toast,
   loading, a long list in a card, tags that wrap); `card_tinted` keeps its signature but no longer tints, so most
   cards changed at once. The kit page (`--page Kit`) shows every one in each of its states. The window's frame in
   `app.rs` is drawn as above: the sidebar (its rows close up in a short window), a line under every page title, the
   toolbar capsule with the EDDN trend line, round buttons and the bell's dot. Left for step 4, as each page moves:
   Bindings' and Combat's warning cards become banners; 14 tables built on `TableBuilder` directly, and the striped
   `Grid`s, move to `widgets::table`; numbers in table columns go right-aligned through `th`, `right` and `td_num`.
3. **Charts.** Done. `charts.rs` draws every chart; Statistics, BGS & Powerplay, a market's price history and Fleet's
   Firepower bar moved to it, each chart with its table, and egui_plot is gone; step 4 added ranked bars
   (`charts::bars`) and in and out as a table (`charts::in_out_table`, Statistics › Activity's Money in and out). The
   meters (`widgets::bar`) are components, not charts. The kit page's Charts tab shows `charts::kit`.
4. **Pages,** one area per change: each page rebuilt to the canvas's anatomy and patterns, not only recoloured (the
   page files had 88 uses of `pal::ACCENT`, 130 of `GOOD`, 111 of `BAD`, 80 of `FAINT`, many as text, and 15 raw
   `Color32::from_rgb`; each one becomes neutral, a meaning, or an action). In progress:
   * **Dashboard**: done, rebuilt to the canvas (`Main.dc.html`) from the shared patterns in `widgets.rs` › Patterns
     (`card_bottom`, `card_footer`, `link`, `icon_tile`, `hero`, `figure_row`, `facts`, `kv_line`, `meter`,
     `divider`, `callout`, `FeedRow`, `filter_card`, `results_line`, `NameCell`, `ratio_bar`, `status_dot`), each on
     the Kit's Patterns and Filters and results tabs.
   * **Navigation and Galaxy map**: done, rebuilt to the canvas (`Navigation.dc.html`): planner cards, a form card with
     36-pt fields (`widgets.rs` › Form fields: `text_field`, `number_field`, `whole_field`, `select`, `action_tall`),
     the route card with its figure row, ribbon and waypoint table; the map's controls as the toolbar's, popover cards,
     a legend, and marks in their meaning colours.
   * **Fleet**: done (Ships, Plan a loadout, Where to buy): a ship list and a Ship card (`figure_row`, `facts`),
     `widgets::choices` and a `filter_card` for Where to buy's search and Plan's pips, tables with two-line name cells
     and right-aligned tabular figures, callouts for search outcomes, figure tiles with their change, meters neutral
     until 90 %. Plan a loadout is a map of the ship (`pages/fleet/plan/map.rs`: a layout worked out from the hull's
     slots by one rule, tested over every hull) beside one card (`plan/card.rs`) over an `instruments` strip pinned
     to the page's bottom. It departs from the page checklist on purpose: the page doesn't scroll as one column (the
     map and the card each scroll if they must, the strip never), the map's parts are painted cells, not table rows
     (`CARD_HI` on a `CARD` plate, the picked one on `ACCENT_BG` with the accent's ring, an empty slot outlined), and
     its header is a row of its own with the view's one primary action (Where to buy). The details of its figures
     are the earlier panels, whole, under ordinary `tabs` in the map's place.
   * **Statistics and Logbook**: done. Statistics › Activity rebuilt to the canvas (`Statistics.dc.html`): stat tiles
     with trends, Balance filling its card (`card_fill`), Money in and out as `charts::in_out_table` under
     `key_figures`, By day. Career, Ships and All statistics in its language (`charts::bars` for rankings, rank meters,
     rows with hairlines, a sortable hairline table, a filter card). The Logbook: a filter card and a results line on
     every tab, the Dashboard's `FeedRow`s by day, `widgets::table` throughout, an event's JSON in mono on a `FIELD`
     well.
   * **Exploration and Exobiology**: done. Filter cards and results lines on every search, hero figures and figure
     rows, panels with tables on hairlines, tags that wrap (`badge_wrap`, `badge_wrap_tips`), a body's details beside
     the table, copy buttons on every system name and in a body's details, warning banners for failed searches; the
     long unsold list scrolls in its card (`capped_list`, GitHub discussion #21). Main's Current system order (unreleased
     there, merged in 1 December 2026) is rebuilt here: a `filter_card` above the Bodies panel whose first field,
     Order, is a `segmented` System Map / Newest First (first, so it stays put when Newest First's filters appear after
     it: Show, Type as a `select`, limits as `limit_field`, a `number_field` with no upper bound that reads "Any" at 0),
     a `results_line` under it, and a Last scan column of a `badge` (green only for a DSS mapping) and the time in
     tabular figures, the badge over the time when the table is in its narrow layout (below 1,120 pt of table, or with
     a body's details beside it). The details go beside the table only from 1,080 pt of page (1,180 in Newest First);
     at 1,000 they ran past the window's edge.
   * **Market**: done, rebuilt to the canvas (`Market.dc.html`) on every tab. Each search tab is a `filter_card` (Find
     commodity keeps its one search field with the category-grouped list, Rare Goods one entry in it), a
     `results_line`, and its results in table cards on hairlines (`widgets::table`, fixed columns sized to the window,
     two-line name cells with copy buttons, right-aligned tabular figures, `freshness` dots) that end with their
     notes as an `explain` row and, under a table with an Updated column, what its dots mean (the live feed's state is
     the toolbar's and Database & feed's, not every table's); the Station tab, whose markets fill the window, has that
     legend along the page's bottom.
     Station: a Markets card (search, the station you're docked at as one row whose second line says so, sections under
     `role::LABEL` headings, rows with an icon tile and a freshness dot)
     beside the markets as cards without borders (an icon tile, the name with its tags on one line and the facts line
     under it: a head of two lines whatever the tile's width, shortening rather than wrapping; the best price among the
     open markets on a green capsule with a tick, prices otherwise neutral; price columns as wide as their figures over
     every open market, so tiles of one width show the same columns and line up; Avg beside whole names first (with the
     tick; else on capsules without it; else, dense, a 4-pt gap and an 18-pt pin column), else while the name's column
     keeps 170 pt, longer names ending in an ellipsis with the whole name in their tooltip (one line, never a break
     inside a word), else it gives way; Stock and Demand only while they fit too with at least 180 pt for the name; the tiles in a balanced
     grid, four as 2 × 2, a column fewer while names would get under 110 pt: no name ever breaks inside a word). A tile never shows fewer than five goods rows: lower, the tiles scroll.
     When a row of tiles would be too low for five rows under the labelled filter card, the tab turns compact: the
     filter card folds into one slim row (Page anatomy 3) and the goods tables take dense rows (24 pt, a 28-pt heading,
     the green capsule still fitting); it's decided from the tab's height, so a window dragged to some size doesn't
     flip between the two, and a large window keeps the roomy layout. Database &
     feed: figure rows, `kv_list`s, the feed's message kinds as `charts::bars` and its newest messages as `FeedRow`s, the
     Spansh import's progress as a `meter`. Price alerts: the new alert's fields in a `filter_card` (Measure it against
     among them), the alerts in a table card with a switch and a delete button per row. Services and Mining hotspots
     (now Mining › Ring hotspots, drawn by market.rs) follow the search tabs; a picked market's card holds the price history (`charts::line`, with its table). Market
     was the last user of `settings_bar`, which is gone.
   * **Fleet carrier, Colonisation and Missions**: done. Fleet carrier: `tabs` for your carrier and your squadron's; a
     Carrier card (its name as the heading, the system with `system_name`, its settings as badges, a `figure_row` of
     tritium, cargo and jump range, Route my ship here the view's one primary) beside a Jump card whose countdown or
     cooldown is the view's `hero` over a meter, red in the lockdown; Finance as a `figure_row` with room for a fourth
     figure and the tariffs as `facts`, beside Space as `charts::share_list`; Market orders and Services as hairline
     tables (a state as `status_dot`); the jump history as the Dashboard's `FeedRow`s by day in a `capped_list`. The
     cargo panel to come pairs with the history. Colonisation: a card per depot, its summary (heading, system, a
     `figure_row`, a neutral meter, a `callout` when it's out of date) beside its needs table through `widgets::beside`
     (new: a summary and its table side by side from 980 pt of card, the table under it below that), Where to buy's
     nearest sellers as `NameCell`s with `freshness`; claims and hidden depots as panels. Missions: a massacre stack's
     summary beside its issuers through `beside`, the accent meter its progress; active missions as a table of
     two-line cells (title over faction, system with copy over station), time left in `WARN` under six hours and
     `BAD_TEXT` under one, each with an icon; the goods as rows on hairlines (they will link to Market); the history
     as a table with `status_dot` outcomes and the fine in `BAD_TEXT`.
   * **Engineering and Where to get**: done. The Blueprint planner's form is a `filter_card` (module and blueprint
     as `select`s, the grades `segmented`, Start at beside them rather than under Options, Modules a `whole_field`, the
     experimental effect a `select`, Add to wishlist at the row's end) over a `results_line` with the plan and its
     rolls; under it two panes, stacked when the page is narrower than two 470-pt panes: the blueprint (its effects at
     the grade as green and red tags that wrap, the rolls as chips with their editor a table of steppers, What it needs
     as a `figure_row` over a neutral meter and a hairline table with Where to get opened between its rows, who can do
     the grade with `NameCell`s and `status_dot`s, the recipe at each grade as tags) and the plan (From your ship, the
     wishlist, the shopping list with its trades, each a table). Materials: a filter card, a results line and a panel
     per kind, every count beside a `ratio_bar` that stays neutral until 90 % of the cap and then turns yellow with
     "Near cap" or "Full". Engineers: a figure row of where you stand, the engineers in a `widgets::table` with
     `NameCell`s (a copy button on each system), each standing a `status_dot` over the step dots; one engineer's card
     has the system's copy button, the rank as a `meter`, the steps between hairlines and what they work on as tags.
     Suits & weapons and Synthesis: panels of recipe tables, each ingredient a tag with what you have against what it
     takes, yellow when you're short. Where to get (opened from Engineering and Missions): a `FIELD` well with one table
     of places (a name over its system with its copy button, what's there, the distance, how fresh), three columns in a
     panel narrower than 500 pt; it searches stations with a pad your ship fits, as before.
   * **Mining and Where to mine**: done. Sessions and sites: the live session as a card through `beside` (the body as a
     `HEADING`, its system with `system_name`, the locations the Rhino worked as `badge_wrap_tips`, the tonnes as the
     view's `hero` over a `figure_row`, beside them the materials as a hairline table); the surface radar in a `panel`
     with a legend under it and its marks in their meaning colours, as the Galaxy map's (you in the accent, deposits and
     the ground the Rhino refined on in the first data colour, your ship neutral, a landing a `DIM` ring), the marks
     then a table whose notes are `text_field`s keyed to their deposit, so a note keeps its focus as the rows reorder;
     Placing rigs as a `figure_row` of rigs over widths; Surface mining sites as a `filter_card` (Gave, a `select`)
     over a `results_line` and a panel whose table has `NameCell`s and tags that wrap with the note under them; Previous
     sessions as a table. Where to mine (Rhino) is Ring hotspots' sibling, on the same page; each says before its
     first search what it finds and from where (Where to mine in its `results_note`, Ring hotspots in its empty
     state's text), so the two finders don't read as one: one `filter_card` (Search, a `segmented`,
     first; the ground as `select`s; Off the line and Stops as `whole_field`s stepping through the old picks up to
     Spansh's limits, so Options is gone; Sort once there are results; the material's grounds as pills on a row of
     their own after Search), a `results_line` with the count and Spansh's time, Bodies and Stops as panels with
     hairline tables (`NameCell`s with a Mined tag, figures right-aligned, a stop's bodies as tags that wrap), In this
     system and Your grounds as panels under them, the notes on the data at the end. The overlay's radar dial keeps its
     own colours.
   * **Combat and BGS & Powerplay**: done. Combat's warning card is gone: your legal state, a war where you are and an
     anarchy are `banner`s (danger, or a warning). Fights near you: a Where you are card (`system_name` as the heading,
     its government and the combat sites as `badge_wrap` tags) with the system's conflicts beside it through `beside`; a `filter_card`
     (range and age as `segmented`, Elections a `switch`) over a `results_line`; the fights as one hairline table, each
     row as tall as its sides (`heterogeneous_rows`, every cell from the row's top): the system with a copy button over
     its government and security as tags, the kind over its state as a `status_dot`, the sides with neutral days-won
     dots (the leader's in `TEXT`) and stakes, the distance in tabular figures, `freshness`, and Plot route as a
     secondary button (an icon button, with the report's age among the tags, under 900 pt of table). How to fight
     legally: the rule change as a warning banner, the topics as cards in a `masonry` with an `icon_tile` beside each
     heading, the first conflict zone as four step cards. BGS & Powerplay: a `filter_card` (the period, the tick hour
     as a `whole_field`) and a `results_line`; the Powerplay card's `hero` is the period's merits over a `figure_row` (none: a `zero` figure leads the row instead),
     beside Merits by day as a `panel` with its Chart/Table switch (`charts::columns`, filling the row with
     `card_fill`); each system a card with `system_name` and its merits as a badge, its factions a hairline table with
     right-aligned tabular figures, `BAD_TEXT` only on harmful work, a `DIM` dash for none; too many kinds for the card
     and each faction's work becomes tags that wrap. `pal::TEAL` lost its only user (Combat's Thargoid card).
   * **HUD & cockpit and Bindings**: done. Each HUD & cockpit tab is two panes from 816 pt of page (`hud::PANE`, 400
     each, as before), stacked below that. HUD colours: the preview in a card of its own (Your colours / Standard at
     its right) over the key of standard colours as capsules, the palette's worries as warning `callout`s and its
     source note; In the game with the theme as
     a heading, Apply, Undo and a "Not applied yet" `badge`, the reload as the card's `icon_button`, and the hostile-red
     protection under a `divider` (a `callout` with a `link` to Cockpit lights when it can't run); the themes as
     `colour_choices` (new: tiles with a colour dot, a response each for its click and its context menu); Saturation and
     Brightness as `number_field`s under labels; the matrix and the pasted theme in a `mono_well` (new: `FIELD`, with
     its numbers and text field boxless and in `role::MONO`). Glare and exposure: the presets as `choices`, the values
     as `group` rows with a `number_field` and a switch, what the game uses as tags (`badge_wrap`). Cockpit lights: the
     dimmer, the calibration (`facts`; while it records, its steps and a figure) and the keys as cards, the repairs and
     clashes as `callout`s, Remove a `destructive_button`. A file the game can't read, EDHM or another 3Dmigoto mod, no
     game folder and the game running are `banner`s; explanations are points on hairlines. Bindings: four summary cards, two
     and two in a narrow window (presets as a `kv_list` with a `figure_row`; conflicts and missing essentials each a
     figure, zeros in `DIM`, over a `capped_list`; devices as two-line rows), then a `filter_card` (search, a `select` of contexts, a `chip_toggle`, Reload and the
     reference card) over a `results_line` and a `widgets::table` whose action cell is the name over its category; the
     page scrolls itself, the whole table with it (no scroll window of its own). Its fallback warning is a `banner`.
   * **Settings, Accounts & sync, Welcome and Ask**: done, the last pages. Settings is the model for every
     settings-style screen: each section a `settings_card` (new: a panel title with a state at its right through
     `title_state`, and `Group` rows straight on the card) in two fixed columns, one below 776 pt, so a switch that opens
     rows never moves a card to another column; a row is a label, one line and the control at the right, and a folder,
     the voice or the size steps go under the label across the card (`Group::stacked`, new), so a path wraps instead of
     being cut (the truncation AGENTS.md warned of). Folders are a `text_edit_field` (new: the 36-pt field around a
     `TextEdit` with an id or masked) with Browse as an `action_tall`; sliders became `number_field`s and
     `whole_field`s, the size keeps its fixed steps; the journal's figures are a `figure_row`; messages are `callout`s
     in their tone; the notes are inside their cards. Accounts & sync: the promise as an `info_banner` (closable), each service a
     `settings_card` with its state as a `badge`, what it sends and never sends as tags (`badge_wrap`), the key masked
     with Save and a `destructive` Remove, the counts as tags and the last upload, a pause or an error as `callout`s
     (`--tab sync` shows sample states from a copy never saved). Before a commander is loaded, the journal problem is a
     `banner` over a Journal folder card. Welcome: a popover card with a `figure_row` of what the journals hold. Ask: the
     commander's questions as `ACCENT_BG` bubbles at the right ("you"), the answers at the left under the assistant's
     mark on `CARD_HI`, the sources each used as quiet rows, the question box pinned at the bottom as a card with a
     hairline; setup a form card with numbered steps; What I can see and do a `panel`. `size::TITLE` lost its last
     user.
   * **Main merged in** on 1 December 2026 (0.8.2: the update banner, DirectX 12, the mixed-DPI fix): the update
     banner is a `banner` above the page header; Fleet › Plan a loadout's module list keeps its 340-pt height wherever
     the slot is (GitHub issue #30: a `ScrollArea` needs `min_scrolled_height` as well as `max_height` inside a scrolling
     page, or it shrinks to what's left of the window).
5. **Screenshots.** Retake those in the README, on the site and in the user guide.
