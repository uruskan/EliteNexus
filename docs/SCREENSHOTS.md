# Screenshot and UI-Check Reference

Reference for off-screen UI checks with `tools\dev\shot.ps1` (and `EliteNexus --screenshot`). The working rules live
in [AGENTS.md](../AGENTS.md).

```powershell
powershell -File tools\dev\shot.ps1 -Page Exploration -Tab history -Out history -Size 1000x760
```

The window renders at -20000,-20000 (never visible, no taskbar button, so it never pops up over a running game), saves
`target\shots\<Out>.png` and `<Out>.layout.json`, and exits; open the PNG to look at it. Check a narrow (1000 px) and
a wide size when a layout changes.

## Pages (`-Page`)

A sidebar page (`Dashboard`, `Exploration`, `Exobiology`, `Navigation`, `Market`, `Settings`, ...), or `Kit`: the UI
kit, not in the sidebar, showing every token, type role, component and state of `docs/DESIGN.md` with sample data, one
screenful per tab at 1600x1000 (`-Tab colour`, `type`, `space`, `components`, `choosing`, `data`, `tables`, `messages`,
`charts`, `patterns`, `filters`). It needs no journals. Check it after any change to `theme.rs` or `widgets.rs`, at
100 % and 125 %.

## Tabs and sample states (`-Tab`)

* **Market:** `abnormal`, `database`, `routes` (Trade routes; searches the local database on the first frame), `station`
  (opens four markets side by side: your system's, then the nearest; `station-5`: the five nearest orbital stations',
  the list hidden; `station-sell`: under Sell here), `rares` (Find commodity › Rare Goods on Every rare good), `browse`
  (Find commodity with its search field's whole list open), `pick` (with its first row picked: the market's card),
  `trip` (Shopping trip, planned for the goods the settings hold in `market.trip`).
* **Galaxy map:** `galaxy` (whole-galaxy map).
* **Exploration:** `recent`, `find`, `history`, `unsold`, `codex`, `body` (`recent`: Current system in Newest First
  order; `recent-body`: with its most valuable body's details open too; `body`: Current system with its most valuable
  body's details open). `find` starts its Spansh search on the first frame: add `-Delay 15` to `-Delay 25`.
* **Exobiology:** `untouched`, `known` (Find planets; both start their Spansh search on the first frame: add `-Delay 15`
  to `-Delay 25`), `clear-unsold` (This system, with the unsold list's Clear list asking to confirm).
* **Navigation:** `carrier`, `exact`, `neutron`, `route-carrier`, `route-neutron`, `plan-carrier` (on the first frame
  `route-carrier` plots a route for your ship to your carrier, `route-neutron` a neutron route from where you are to
  the Witch Head Nebula, `plan-carrier` your carrier's jumps there — add `-Delay 15` to `-Delay 25`; `carrier-admin`:
  scrolled down to the nearest carrier administration; `plan-admin`: then its "Plan the carrier's jumps there" pressed),
  `surface` (Navigation › Surface with the design's sample plan on a sample body, never saved).
* **Fleet carrier:** `carrier-top`, `carrier-cargo`, `carrier-cargo-edit` (from its top, as a run keeps the last scroll,
  or scrolled to its Cargo panel; `-edit` with the editor open on its first commodity).
* **Fleet:**
  * Where to buy: `buy` (from the current ship's build with every row ticked, as for a second ship like it; starts
    searching on the first frame, add `-Delay 15` to `-Delay 25`), `buy-build` (nothing loaded), `buy-one` (one module:
    a 6A frame shift drive; searches on the first frame).
  * Plan a loadout: `plan` (the map of the current ship), `plan-fsd` (with its frame shift drive picked and engineering
    planned for it), `plan-new` (its start, with saved builds and every hull), `plan-hull` (a new Python;
    `plan-hull:anaconda` any hull by part of its name; `plan-hull:python,pick:shield` that hull with the state after the
    comma — `pick:<words>`: the picker with those words in its search; `doubled`: a second shield generator, as a build
    saved with two opens, its card open), `plan-armour`, `plan-weapon` (the bulkheads or the first hardpoint picked),
    `plan-pick` (the first empty optional slot — or last optional where none is empty — with everything that fits
    listed), `plan-preview`, `plan-same`, `plan-core` (the pointer held on a blueprint, on Same on the other N, on
    Lightest (D), so the strip and the map show the preview), `plan-buy` (the lightest core modules fitted and what to
    buy open), `plan-save` (the name to save under), `plan-overview`, `plan-defence`, `plan-weapons`, `plan-power`,
    `plan-travel`, `plan-compare` (that figure's detail in the map's place, Compare beside the hull as a shipyard sells
    it, Weapons against an Anaconda as sold).
* **Engineering:** `materials`, `onfoot` (Materials › On foot: the ship locker's goods, assets and data), `engineers`
  (`engineers:selene`: with that engineer's whole way open, any part of a name without spaces), `suits`, `synthesis`,
  `merc`, `rolls` (four hull reinforcement packages with the rolls at each grade open), `list` (two sample plans shown
  in place of an empty wishlist, never saved, for the shopping list), `get` (four hull reinforcement packages with Where
  to get open on a material they're short of).
* **Mining:** `where`, `where:Monazite`, `where-route`, `where-idle` (Where to mine (Rhino): near you, near you for that
  material, along a route towards Colonia, or near you before Search; all but `where-idle` start their Spansh search on
  the first frame: add `-Delay 15` to `-Delay 25`), `hotspots` (Ring hotspots; searches the local database on the first
  frame), `hotspots-idle` (waits for Find hotspots).
* **Statistics:** `career`, `activity`, `ships`, `all`, `activity-7`, `activity-all`, `ships-all` (that period),
  `activity-table` (Activity's charts as tables).
* **Logbook:** `journal`, `journal-open` (Every event with the newest event's JSON open), `journal-search:Sol` (with a
  search of every line for those words, run on the first frame), `travel`, `docking`, `ledger`.
* **BGS & Powerplay › Faction:** `faction` (sample faction in 316 systems, one tick after the last visit),
  `faction-more`, `faction-table` (scrolled to the cards under the first or to the table of all systems),
  `faction-since` (three ticks after the visit), `faction-7d` (over 7 ticks), `faction-war` (a system at war selected),
  `faction-day1` (the day it was followed, nothing kept), `faction-small` (a faction in 3 systems), `faction-first`
  (nothing followed, the squadron's faction offered), `faction-crowd` (178 systems with history kept but no system
  reported at both ends of a tick, eight conflicts close together — a tester's first day; `faction-crowd-7d`,
  `faction-map-crowd`: over 7 ticks, as the Map), `faction-strip` (some changes known, the rest stacked under the plot),
  `faction-map` (the same 316 systems as the tab's Map, two rivals tracked and drawn), `faction-map-war` (closed in on
  a system at war, selected), `faction-map-day1` (on the day the faction was followed, no disc coloured),
  `faction-map-small` (3 systems). None of it is saved; give each `-Delay 6`: a run keeps the last run's scroll, and
  the page scrolls to its place over a few seconds.
* **Accounts & sync:** `sync` (every service on with sample states, from a copy never saved or applied: EDSM asks which
  of two commanders its account is for), `sync-owner` (EDSM's says whom it uploads for and Inara's waits for Inara's
  answer), `sync-one` (one commander, the cards as they always were), `sync-inara` (Inara refused a check naming no
  commander and its card asks), `sync-twins` (two commanders of one name, told apart by last played and ship). Add
  `,inara` to any of them to draw Inara's card first in its column (in the sample only, so a screenful shows it),
  `,games` for the line shown while two copies of the game run, and `,held` for the one shown while nothing is uploaded
  inside an Operation.
* **Community goals:** `trade`, `combat`, `several`, `none`, `joined`, `last`, `reward`, `settled` (sample state from
  made-up journal lines, every goal and station invented: a trade goal, a bounty goal, three goals at once, none joined,
  just joined, its last hour, its reward waiting, three goals ended three weeks ago with no reward line — one no longer
  listed, one marked I have it, one still without a line).
* **Settings:** `display` (scrolled to its Display card: Hide explanations, Show closed texts again), `voice` (scrolled
  to Voice's Speak these, Exploration open).
* **HUD & cockpit:** `glare`, `cockpit`, or a preset name such as `mocha` (HUD colours starting from that theme). Add
  `,options` to open the protection's options, `,hue:120` to set the Colour slider to 120° on top of the theme,
  `,matrix` for the nine numbers, `,share` for the pasted-theme box or `,bottom` for the page scrolled to its end;
  `cockpit,install` and `cockpit,remove` show what Install and Remove ask first; nothing is written.
* **Global / combinable states (any page):**
  * `welcome`: the first-run welcome sheet.
  * `sidebar-full`, `sidebar-icons`: the sidebar with page names or as the icon rail whatever the window's size, never
    saved; add `-hover` for its edge's arrow drawn hovered; combine them with a page's own tab or an update state, e.g.
    `journal,sidebar-icons` or `update,sidebar-full`.
  * `cmdr-open`, `cmdr-other`: with a journal folder holding two commanders or more (`-JournalDir`), the commander
    switcher's list open at the sidebar's foot, or the pages showing a commander who isn't the one in the game, with
    the band and its Back button; combine them with each other and with a page's own tab, e.g. `sidebar-icons,cmdr-open`
    or `journal,cmdr-other` (with one commander they show nothing, as a run without them).
  * `support`, `support-close`, `support-thanks`: the support card shown at each start (which screenshot runs otherwise
    never show): countdown running, over with Close showing, or as a commander in `data/supporters.txt` sees it.
  * `update`, `update-blocked`, `update-download`, `update-ready`, `update-failed`, `update-notes`, `updated`: the
    update banner's states, a next version made up (on a beta build the next beta, as a beta is offered, so the long
    name shows), the notes from `CHANGELOG.md`; with `-Page Settings`, About's Updates row too.
  * `more` (any page with tabs): opens the first compact row of tabs with a More menu (the header bar's own tabs on a
    page that has them). Shows only where the tabs are compact: the header bar (the default) in a window narrower than
    1200 pt or lower than 900 pt; never with Roomy.
  * `header-roomy` (any page): the Roomy header (Settings › Display › Header and tabs) for the screenshot, never saved:
    the title large over its line, the tabs under it on as many rows as they need. Check a header change in it too, at
    1600x1000 and 1000x760 (Market's 10 tabs take two rows there); the content starts 16 under its tabs.
  * `eddn-quiet`, `eddn-live`, `eddn-catching-up`, `eddn-connecting`, `eddn-off`: force the toolbar's EDDN state (`eddn-quiet`: stream
    silent for 14 minutes, with `-Demo` the trend line falls to zero; `eddn-live`: 512/min; `eddn-catching-up`: RogueBeacon replay catch-up; `eddn-off`: no item). No
    alert fires and nothing is saved.
  * `christmas`: turns on the seasonal Christmas effects (Frost Dock Dashboard hero card, sidebar cockpit bobblehead,
    Santa hat, header garland/icicles, card frost caps, overlay festive rim and accumulating snowbank) for the
    screenshot (also works with `-Overlay <moment> -Tab christmas`); off by default in screenshot runs so layout checks
    stay deterministic.
  * `-Demo`: adds a sample Ask conversation, an alert banner, sample alerts in the alert history and ten minutes of the
    toolbar's EDDN trend line; `-Tab bell` with it opens the history under the toolbar's bell.

## Header bar and layout checks

* **Header bar:** a page's tabs sit in it, on its first row when everything fits there and on a second row otherwise
  (Market at 1600x1000 takes two, Engineering at 1920x1080 one). Check a header change at 1600x1000, at 1000x760 (the
  compact bar), at 125 % and with `-Tab sidebar-icons`; the content starts 16 under the bar (12 compact).
* **Layout spacing check:** every screenshot run also writes `<Out>.layout.json` beside the PNG (every card, filter
  card, results line, banner, tab row and empty state). `tools\dev\spacing-check.ps1 -Exe <build>` runs the views that
  need no Spansh at 1600x1000 and 1000x760 and fails on page-level blocks not 16 apart or on top of each other, a right
  edge off the header bar's or a margin off `docs/DESIGN.md`'s; it sees only hooked rectangles, so it isn't for CI and
  doesn't replace looking. `-Roomy` runs them under the Roomy header, from a data folder of its own (no market
  database).

## Faking a game folder for HUD & cockpit

Set `ELITE_NEXUS_GAME_DIR` to a folder holding a dummy `EliteDangerous64.exe`; add a `d3dx.ini` starting `; Elite Nexus`
with a `[Constants]` section (`x1 = 1` switches the HUD colour protection on) and an `EliteNexus-3Dmigoto.json` of
`{"migoto_version":"1.4.9","files":[]}` for the installed state. For README shots, also point `LOCALAPPDATA` at a demo
folder holding `Frontier Developments\Elite Dangerous\Options\Graphics\GraphicsConfigurationOverride.xml` (a theme,
glare values): the tabs then show an applied state, and no real paths or capture leftovers. Delete the demo folders
afterwards.

## Overlay moments (`-Overlay <moment>`)

Shows an overlay moment compact and expanded, see-through, as its own window (see-through off) and in VR's panel (the
overlay's own window never opens in a screenshot run):

* **Travel and exploration:** `jump`, `hyperspace`, `route` (the stops after the next one, long names, near the route's
  end), `arrival`, `fss` (every body found, more planets worth mapping than fit), `bio` (the fullest arrival: eight
  bodies with biology, more chips than fit, two highlights, a first discovery, four planets worth mapping), `approach`,
  `approach-trade` (a market pinned in the system: the order beside the body's card and at its end), `sampling`, `close`.
* **Mining, trade and docking:** `mining`, `trade`, `trade-unlisted` (a pinned carrier not listed yet, a long
  commodity), `idle` (Keep it when idle: a market pinned elsewhere), `docking`, `docked`, `station` (docked where an
  order is pinned, as it stays in the station's menus).
* **Carriers and alerts:** `carrier`, `cooldown` (the carrier's cooldown after a jump), `carriers` (both carriers
  timing: the squadron's cooldown with your own beside it), `two`, `two-cooldown` (the side capsule during the
  cooldown), `alert`, `quiet`, `cg-vouchers`, `cg-ending`, `cg-reward` (Community goals' alerts: vouchers worth twice
  the rebuy, a goal ending with its goods aboard, a reward a jump away).
* **Surface compass:** `compass-arrive` (no position yet), `compass-far` (orbital cruise, the place behind the planet),
  `compass-drop` (hold course, the count to nose down), `compass-glide`, `compass-low` (flying in), `compass-landed`,
  `compass-srv`, `compass-foot` (keep going to far enough for the third sample), `compass-return` (back to the ship),
  `compass-stale` (no position for 7 s), `compass-taxi` (distance and arrival only).
