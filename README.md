<p align="center"><img src="site/assets/favicon.svg" width="88" alt="Elite Nexus icon"></p>

<h1 align="center">Elite Nexus</h1>

<p align="center"><strong>The free, open-source Elite Dangerous companion app for Windows, Linux and macOS.</strong><br>
Live trading, exploration, exobiology, engineering, loadout planning, fleet and carrier tracking, the nearest wars,
Spansh routes, an overlay over the game, an AI co-pilot, HUD colours, cockpit lights and glare control: one fast
native app instead of a pile of tools and browser tabs.</p>

<p align="center">
  <a href="https://github.com/uruskan/EliteNexus/releases/latest"><img src="https://img.shields.io/github/v/release/uruskan/EliteNexus?label=Download&logo=github" alt="Download the latest release"></a>
  <a href="https://uruskan.github.io/EliteNexus/"><img src="https://img.shields.io/badge/Website-uruskan.github.io%2FEliteNexus-0b7285" alt="Website"></a>
  <a href="https://github.com/sponsors/uruskan"><img src="https://img.shields.io/badge/Sponsor-%E2%9D%A4-ea4aaa?logo=githubsponsors" alt="Sponsor on GitHub"></a>
  <a href="https://buymeacoffee.com/uruskan"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-%E2%98%95-ffdd00?logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0-blue" alt="Licence: GPL-3.0-or-later"></a>
  <a href="https://github.com/uruskan/EliteNexus/actions/workflows/ci.yml"><img src="https://github.com/uruskan/EliteNexus/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <img src="https://img.shields.io/badge/babayla-yar%C4%B1%C5%9F%C4%B1lmaz-ff69b4" alt="Babayla yarışılmaz">
</p>

Elite Nexus reads the game's journal as you play and brings together what commanders usually run side by side:
EDDiscovery, ED Market Connector, Odyssey Materials Helper, Observatory, Exploration Buddy, voice alerts, and the
websites you alt-tab to (Inara, Spansh, EDSM, EDSY, Coriolis, EDAstro). It works with Horizons and Odyssey on
Windows 10 and 11, on Linux with the game under Proton or Wine, and on a Mac with the game under NotProton,
CrossOver or Whisky.

It is one executable with no installer, no account and no ads. Written in Rust with a GPU-rendered interface, it
starts in about a second, loads years of journal history in well under one, and idles at a fraction of the memory
the older tools need.

![Elite Nexus, an Elite Dangerous companion app: dashboard with commander ranks, active ship, location and session stats](docs/screenshots/dashboard.png)

## What commanders are saying

![Quotes from commanders on the Frontier Forums, GitHub and Reddit, October 2026. "The engineering section is excellent as is the colonisation section and also the carrier route planning. This app does most of what I need from EDDiscovery in a fraction of memory usage. Keep going." "This is now my goto Elite companion. It does everything I want and more." "Not launched any other 3rd party apps since 0.6.0 dropped." "That abnormal price filtering is a great idea." "It ran without any problems, and immediately detected my Elite Dangerous installation. The Exploration and Exobiology sections of the application worked perfectly." "I love EliteNexus, handsome work you did there." "Works great so far, thanks for making it!"](docs/testimonials.png)

## Get started

1. **[Download the latest release](https://github.com/uruskan/EliteNexus/releases/latest)**:
   `EliteNexus-…-windows-x64.zip`, `EliteNexus-…-linux-x64.tar.gz` or `EliteNexus-…-macos-arm64.zip` (Apple Silicon;
   on an Intel Mac, build the app from source as the [user guide](docs/USER_GUIDE.md#macos) says).
2. **Unpack and run.** Windows: unzip anywhere and run `EliteNexus.exe`. Linux: unpack and run `./EliteNexus`.
   Mac: drag `Elite Nexus.app` to Applications; the first time, allow it once under System Settings › Privacy &
   Security › Open Anyway (it isn't notarized).
3. **Fly.** Elite Nexus finds the game's journal folder by itself and loads your commander. Start it before or after
   the game. Community sync, the overlay, the AI co-pilot and the cockpit tools are optional and wait until you set
   them up. When a new version is out, Elite Nexus tells you; on Windows and Linux, **Update** installs it with a click
   and keeps your settings and data.

Everything it keeps (settings, the galaxy database, saved builds, logs) lives in a `nexus-data` folder next to the
program (on a Mac, in `~/Library/Application Support/EliteNexus`; on Linux, in `~/.local/share/EliteNexus` when the
program's folder can't be written to). Every page, and the Linux and macOS notes, are in the
**[user guide](docs/USER_GUIDE.md)**. Linux reports are collected in
[discussion #17](https://github.com/uruskan/EliteNexus/discussions/17).

## Support Elite Nexus

Elite Nexus is made by one commander, with no company behind it, no ads and no subscription. If it has saved you an
evening of alt-tabbing, found you a payday or kept hostile contacts red in your favourite HUD, you can sponsor it.
Nothing in the app depends on it. o7

<p>
  <a href="https://github.com/sponsors/uruskan"><img src="https://img.shields.io/badge/Sponsor-%E2%9D%A4-ea4aaa?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor on GitHub"></a>
  <a href="https://buymeacoffee.com/uruskan"><img src="https://img.shields.io/badge/Buy%20me%20a%20coffee-%E2%98%95-ffdd00?style=for-the-badge&logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>
  <a href="https://github.com/uruskan/EliteNexus/issues/new?template=supporter.yml"><img src="https://img.shields.io/badge/Already%20a%20supporter%3F-Send%20your%20commander%20name-2ea44f?style=for-the-badge" alt="Already a supporter? Send your commander name"></a>
</p>

**Already a supporter?** [Send your commander name](https://github.com/uruskan/EliteNexus/issues/new?template=supporter.yml)
and the support card at start closes without its 10-second wait as soon as your name is added (Elite Nexus reads the
list from GitHub at start, no update needed). That issue is public; to stay private, write your commander name in a
private coffee message instead
([more on the Thanks page](https://uruskan.github.io/EliteNexus/thanks.html#supporters)).

## Make the cockpit yours

![Elite Dangerous HUD colour editor: the Colour slider turning from the standard orange through every hue while the live cockpit preview recolours, with hostile contacts still red and friendly ones still green](docs/screenshots/hud-colours.webp)

* **HUD colours**: an editor built on the game's own setting, with community themes (credited to their authors), a
  colour wheel, saturation and brightness, and a live cockpit preview that warns when friend and foe would look
  alike. Applying writes only the three colour lines of `GraphicsConfigurationOverride.xml` and keeps your original
  file.
* **Keep hostile red, friendly green and shield blue.** The game's setting moves every HUD colour together, so a blue
  theme turns hostile contacts blue too. Switch this on and your theme colours only the HUD's orange.
* **Cockpit lights.** The game has no setting for them: Elite Nexus dims the cockpit's own lamps and glow and nothing
  else, with in-game keys for on/off (F9), how much light stays (F7) and reach (F8).
* **Glare and exposure.** Odyssey's auto-exposure darkens everything outside when the dashboard is bright; tame the
  glare and lift the darks with the game's own tone-mapping values, starting from community presets.

HUD colours and glare use the game's own settings file. Keeping friend-and-foe colours and dimming the cockpit lights
need an optional graphics hook, [3Dmigoto](https://github.com/bo3b/3Dmigoto) (open source), downloaded from its
official release, checked against pinned checksums, and installed or removed in one click from the Cockpit lights
tab. You calibrate it once: start the game, get into your cockpit and quit, and Elite Nexus finds the light and HUD
shaders among those the game loaded and keeps a fix for exactly those. No game file is changed and Elite Nexus never
ships the game's code: the fixes are made on your PC from your own game and never leave it. The hook can't run
alongside EDHM, Frontier tolerates mods like this without having approved them, and it is untested under Proton and
on macOS so far.

| | |
|---|---|
| ![Elite Dangerous cockpit lights dimmer: installed, with light kept, reach and the in-game keys](docs/screenshots/cockpit-lights.png) **Cockpit lights** — dim the cockpit's own lights | ![Elite Dangerous Odyssey glare and auto-exposure fix: Morbad's Odyssey tweak applied, with less glare and the standard ACES curve](docs/screenshots/glare.png) **Glare and exposure** — less glare, brighter darks |

## Screenshots

![The overlay's next jump, compact and open over the game, as its own window and in VR mode: the next star is scoopable, a neutron star is three jumps ahead, the tank is 78 % full and Colonia, where the route ends, is 1,284 ly away](docs/screenshots/overlay.png)
**Overlay** — one small island at the top of the game's screen, here for the next jump: see-through, as its own window and in VR

| | |
|---|---|
| ![Market › Station: four markets side by side, with the cheapest place to buy and the best place to sell a good standing out](docs/screenshots/market.png) **Market** — up to eight markets side by side | ![Market › Shopping trip: four goods bought in three stops, with each stop's price and stock](docs/screenshots/shopping-trip.png) **Shopping trip** — several goods on the shortest trip it finds |
| ![Combat: the nearest wars and civil wars, with the two factions, the days each has won, what each stands to lose and a route there](docs/screenshots/combat.png) **Combat** — the nearest wars, and how to fight legally | ![Mining › Where to mine: landable bodies with planetary mining locations near you and their odds of Monazite](docs/screenshots/mining.png) **Mining** — where to mine with the Rhino, and the odds |
| ![Fleet › Plan a loadout: G5 Increased FSD Range planned on a Kestrel Mk II, its jump range up 11.73 ly](docs/screenshots/fleet.png) **Fleet** — plan a loadout and its engineering | ![Engineering: a wishlist of four blueprints and the shopping list of the materials still short](docs/screenshots/engineering.png) **Engineering** — wishlist, shopping list, where to get it |
| ![Exobiology › Find planets: a bonus hunt for Stratum Tectonicas and the planets nobody has a record of sampling](docs/screenshots/exobiology.png) **Exobiology** — a bonus hunt for planets nobody has sampled | ![Exploration › Find valuable bodies: a Road to Riches tour of terraformable water worlds, widened out of the bubble](docs/screenshots/exploration.png) **Exploration** — tours of the worlds worth scanning |
| ![Navigation › Fleet carrier: where the carrier is, its tritium and the nearest Fleet Carrier Administration](docs/screenshots/navigation.png) **Navigation** — planners, and the way back to your carrier | ![Fleet carrier: tritium, finances, capacity, crew and services](docs/screenshots/carrier.png) **Fleet carrier** — tritium, finances, crew |
| ![Statistics › Career: time in the game, wealth, distance jumped, and where your credits came from and went](docs/screenshots/statistics.png) **Statistics** — your career in plain words | ![Galaxy map: everywhere you've been, with your ship and carrier](docs/screenshots/galaxy-map.png) **Galaxy map** — your travels, ship and carrier |
| ![Ask: the AI co-pilot answering an exobiology question](docs/screenshots/ask.png) **Ask** — the AI co-pilot | ![Logbook: recent activity from the journal, with dockings, jumps and logins](docs/screenshots/logbook.png) **Logbook** — every journal event, searchable |
| ![Bindings: active presets, conflicts and every bound action](docs/screenshots/bindings.png) **Bindings** — presets, conflicts, reference card | ![Accounts & sync: EDDN, EDSM, Inara and EDAstro, all opt-in](docs/screenshots/accounts.png) **Accounts & sync** — EDDN, EDSM, Inara, EDAstro |

## Thanks

Elite Nexus is one commander's spare-time project, and most of what changed since launch started with someone
else's report, idea or help. Thank you, commanders.

**Code**

* **[leodesca01](https://github.com/leodesca01)**: the native Mac app, `Elite Nexus.app`
  ([PR #2](https://github.com/uruskan/EliteNexus/pull/2)).
* **[Nillecram](https://github.com/Nillecram)**: showed from their own Vista Genomics sales when the first-logged
  bonus is really paid, and fixed it ([PR #7](https://github.com/uruskan/EliteNexus/pull/7)).
* **[Za-Pa-Al](https://github.com/Za-Pa-Al)**: Windows speech (SAPI) as a second voice engine, with a voice picker
  ([PR #15](https://github.com/uruskan/EliteNexus/pull/15)), and browsing Find commodity by category, with rare
  goods as one entry ([PR #16](https://github.com/uruskan/EliteNexus/pull/16)).
* **[MrProSpectrumPT](https://github.com/MrProSpectrumPT)**: Exploration › Current system in Newest First order
  ([PR #25](https://github.com/uruskan/EliteNexus/pull/25)), the fix for the window that grew and closed when moved
  between screens with different display scales ([PR #27](https://github.com/uruskan/EliteNexus/pull/27)), and
  offline Piper speech, Vosk voice commands and Wayland XDG RemoteDesktop portal hotkeys
  ([PR #51](https://github.com/uruskan/EliteNexus/pull/51)).
* **[CallumCarmicheal](https://github.com/CallumCarmicheal)**: history from before December 2018 counted for the
  right commander ([PR #33](https://github.com/uruskan/EliteNexus/pull/33)), and the Inara key check for accounts
  with commander identity protection ([PR #34](https://github.com/uruskan/EliteNexus/pull/34)).
* **[fernandofig](https://github.com/fernandofig)**: on Linux under Wayland, the overlay knowing which window is in
  front, and the next system reaching the clipboard after a jump ([PR #36](https://github.com/uruskan/EliteNexus/pull/36));
  the overlay as a native Wayland layer that stays on top ([PR #38](https://github.com/uruskan/EliteNexus/pull/38)),
  X11/XWayland `override_redirect` stacking and dragging ([PR #52](https://github.com/uruskan/EliteNexus/pull/52)),
  automatic XWayland overlay helper on GNOME ([PR #66](https://github.com/uruskan/EliteNexus/pull/66)),
  multi-monitor overlay selection ([PR #68](https://github.com/uruskan/EliteNexus/pull/68)), and Linux
  Piper/Vosk and Wayland voice-command hotkeys.
* **[huiitre](https://github.com/huiitre)**: Exploration › Current system: Known before you scan
  ([PR #47](https://github.com/uruskan/EliteNexus/pull/47)).

**Sponsors**

* **[sjgarth](https://github.com/sjgarth)** (Alvarrune on the Frontier Forums),
  **[mkulicke](https://github.com/mkulicke)**, **[Joseph-Davila](https://github.com/Joseph-Davila)**,
  **[ejms07](https://github.com/ejms07)** and **[Praio77](https://github.com/Praio77)** on GitHub
  Sponsors, and the sponsors who chose to stay anonymous.
* **yazcamapp** ([yazcam.com](https://yazcam.com/))
* **NK**
* **NetworX**
* **CMDR Robbed**
* **Fedifensor**
* **Quwartos Grimmbart**
* **Matt**
* **CMDR Suganami**
* **Ollie**
* **CMDR Alter Drac**
* **Turbospark**
* **CMDR Marc Anthaeus**
* **Gary Wimble** (suggested naming the planets with biology on the overlay)
* **CMDR MBDamage**
* **CMDR MightyHalfGinger**
* **John Shaw**
* **Виктор Шатохин**
* **CMDR Ash Cook**
* **CMDR Diebugger**

  They bought a coffee, and so did others who left no name: thank you too.

**Bug reports and ideas on GitHub**

* **[pioniere](https://github.com/pioniere)**: the first Linux review, on Nobara under Proton and Wayland, and the
  silent Test voice ([discussion #17](https://github.com/uruskan/EliteNexus/discussions/17)).
* **[docfallingapart](https://github.com/docfallingapart)**: the Linux app-menu entry, and a folder with a space in
  its name.
* **[nhok0169](https://github.com/nhok0169)**: Ask answering from old data, the empty Services tab, the window
  freezing with the live feed, the synthesis and chart drawing, long module names, shared missions, the "where do
  I get this material" idea, the shopping trip for several goods, trade routes for another ship's cargo with stock
  and demand, rolls at each grade, a number of modules, the whole way to each engineer, mining hotspots on the
  Mining page, and the market's age cut off under a long station kind
  ([issue #4](https://github.com/uruskan/EliteNexus/issues/4)).
* **[hangerhead](https://github.com/hangerhead)**: a carrier's docking access in the market lists, how long a buy
  order has been live, and a louder voice.
* **[Chequers2](https://github.com/Chequers2)**: a surface mining map that remembers the body and the site, and
  numbered deposits on the surface radar.
* **[vjt960](https://github.com/vjt960)**: the neutron planner's ×6 boost for the Caspian's FSD Mk II
  ([issue #19](https://github.com/uruskan/EliteNexus/issues/19)).
* **[WadRail](https://github.com/WadRail)**: sold exobiology data that stayed listed as unsold, and the journal lines
  that showed the game logging sales without their samples
  ([issue #20](https://github.com/uruskan/EliteNexus/issues/20)); the long sample list and the cut-off genus chips
  on Exobiology › This system ([discussion #21](https://github.com/uruskan/EliteNexus/discussions/21)).
* **[chrisvfritz](https://github.com/chrisvfritz)**: the Merc blueprints that were missing from Engineering
  ([issue #10](https://github.com/uruskan/EliteNexus/issues/10)).
* **[nEo-1664](https://github.com/nEo-1664)**: a long unsold exobiology list that pushed the rest of the page down,
  which now scrolls inside its card ([issue #24](https://github.com/uruskan/EliteNexus/issues/24)).
* **[yqol](https://github.com/yqol)**: the crash log of a graphics card that reset under Elite Nexus
  ([issue #22](https://github.com/uruskan/EliteNexus/issues/22)).
* **[MightyHalfGinger](https://github.com/MightyHalfGinger)**: the tiny module lists in Fleet › Plan a loadout
  ([issue #30](https://github.com/uruskan/EliteNexus/issues/30)).
* **[zykzv8bmpz-blip](https://github.com/zykzv8bmpz-blip)**: the overlay's "Jumping to" that stayed after the jump
  ([issue #35](https://github.com/uruskan/EliteNexus/issues/35)).
* **[Falcon911](https://github.com/Falcon911)**: following your own faction and its rivals on BGS & Powerplay, the
  faction map, and one-click Spansh system import ([discussion #29](https://github.com/uruskan/EliteNexus/discussions/29)).
* **[fernandofig](https://github.com/fernandofig)**: the surface compass
  ([discussion #23](https://github.com/uruskan/EliteNexus/discussions/23)).
* **[weslocke](https://github.com/weslocke)**: the heads-up on EDDN listener limits that moved the live market feed
  onto RogueBeacon ([discussion #55](https://github.com/uruskan/EliteNexus/discussions/55)).
* **[datalorians](https://github.com/datalorians)**: filtering restricted fleet carriers out of trade routes and
  market searches by default, and showing their docking access in the lists
  ([issue #71](https://github.com/uruskan/EliteNexus/issues/71)).
* **[MOOOOs](https://github.com/MOOOOs)**: Piper voice installation on Windows builds whose `tar.exe` lacks `bzip2`
  ([issue #70](https://github.com/uruskan/EliteNexus/issues/70)).

**Bug reports and ideas on the Frontier Forums**

* **cmdr chequers**: journals on a network share, the fleet carrier jump and cooldown timers, and the memory
  comparison with EDDiscovery.
* **Alvarrune**: a Steam library on another drive, a colonisation depot that wasn't theirs, the route countdown, the
  dimmer crash, screenshots saved as PNG, a notice in the app when a new version is out, what the fleet carrier
  holds, the overlay's carrier cooldown and next jumps, the Community goals page, and community goal rewards paid
  automatically by the game.
* **Tuomasi**: two commanders in one journal folder, and switching between them.
* **ejms07**: how many weeks of upkeep a fleet carrier's balance covers.
* **Asmodeus**: Elite Nexus changing bindings (it never touches them now), clearing the recent mission history, and
  ghost commanders dated 1970.
* **Smallfishnz**: the window vanishing, which is why there is a crash log.
* **NetworX**: the BGS tick hour resetting, the merits earned in each system, trade routes from the station you're
  docked at, Where to mine for the Rhino, a taxi's fuel shown as the ship's, Operations' ships named by a symbol,
  the overlay keeping a pinned order in view, the Rhino's hold, the planets worth mapping after the FSS,
  choosing which alerts are spoken, Station's hidden Demand column, lists that stuttered, the on-foot materials,
  every rare good, naming the Copperhead, automatically paid community goal rewards, body signals announced once per
  body, and long-session scroll stutter.
* **Winblows**: the freeze that led to the database opening in the background and the freeze line in the log.
* **BigOldChicken**: searching outfitting for a module, and **Jo Bangles**: the first impressions.

**Community knowledge Elite Nexus is built on**

* HUD themes by **CMDR Diomedian** (Empire blue, Federation, Alliance green), **CMDR Alex Traut** (Royal purple),
  **Arkku** (Blue and red, and the HUD colour editor the themes come from) and **Prima Games** (VR yellow);
  **CMDR Morbad**'s Odyssey glare settings.
* Data: EDCD's FDevIDs, EDEngineer (msarilar), EDDiscovery, jixxed's journal schemas and Richard Buckle's
  EDRefCard; the services Spansh, EDSM, Inara, EDDN and EDAstro; 3Dmigoto (bo3b); the Inter typeface and Phosphor
  icons. Sources and licences: [NOTICE.md](NOTICE.md).

## What it does

Each page shows the one thing you usually need, with your current system, ship and landing pad as defaults, and
keeps the advanced settings close at hand: in view under a search, or one click away under Options. Here is every
page in one line; the
**[user guide](docs/USER_GUIDE.md)** explains them in full.

| Page | What you get |
|---|---|
| **Dashboard** | Commander, ranks and progress, credits and legal state, ship (fuel, hull, cargo, jump range, rebuy), location and system politics, session earnings, the current system's exploration value, holdings, your fleet carrier and your squadron's with their jump countdowns, colonisation, and an activity feed. |
| **Exploration** | The current system as a tree (stars, planets, moons) with each body's value now and if mapped (first discovery and mapping, Odyssey bonus, efficiency), gravity, temperature, atmosphere, materials, rings and hotspots, biology and geology signals, footfall; Observatory-style highlights (Earth-likes, water and ammonia worlds, terraformables, landable atmospheres, close and wide rings, shepherd and nested moons, fast rotation, jumponium…); the system's **signals** by kind (stations, megaships, conflict zones, carriers…); **Find valuable bodies**, Spansh's Road to Riches, which widens the search out of the bubble by itself; **Unsold data**; a **History** of every system you scanned and whether its data was sold, refused or lost with your ship; the codex. |
| **Exobiology** | A live **sampling radar** turned to your heading, with every previous sample's colony-range circle and a big "OK to sample / too close" readout; the bio bodies and the genera found on them; species **predictions** from a body's atmosphere, gravity, temperature, volcanism and stars before you land, with the expected value; unsold Vista Genomics data, with the first-logged bonus (×5) only where it can still be paid; **Find planets** two ways: a **bonus hunt** for planets where a valuable species should grow and nobody has a record of sampling it (every exclusion counted and explained), or **sure value**, Spansh's exobiology planner; **Tour the best 15** plans the route. |
| **Navigation** | Your in-game route with scoopable, neutron and white-dwarf stars flagged and the longest non-scoopable streak; the **next system copied to the clipboard** after every jump; Spansh's **exact** (your ship's real jump range), **neutron** and **fleet-carrier** planners, each saying what it's for, the carrier one with where your carrier is and a one-click route back to it, the nearest **Fleet Carrier Administration**, its tritium, jump timer and an arrival estimate; **Surface**, a surface compass with saved planetary places and orbital-to-ground guidance calls in the overlay; tours and routes the assistant plans land here too and tick off as you arrive. |
| **Galaxy map** | The Milky Way with everywhere you've been, your travel path, the active route, your carriers, parked ships and landmarks; search any visited system; click one to copy its name or plot a route to it. |
| **Market** | A local galaxy database fed live by EDDN, your journal and, if you like, Spansh's daily dump (every station known from day one). **Commodity pages** with where to buy, where to sell, latest prices and price history, filtered by distance (up to the whole galaxy), pad, price age, stock or demand and carriers, and every commodity to browse by category from the search field; **Station**: up to eight markets side by side, with the cheapest place to buy a good and the best to sell it standing out, and a market you open in the game opening there by itself; **sell my cargo**, the best single stop for your hold, re-planned after every jump; a **shopping trip** for several goods, from one seller to the next on the shortest route it finds; **trade routes** for your ship's hold (or one you set) and credits, with stock and demand, pinned for the run planner in one click, or only those from the station you're docked at; **abnormal prices**, stations and carriers paying far above or selling far below the galactic average; **pins** and a **run planner** that buys and sells your pinned orders on the shortest trip; **price alerts** spoken seconds after any commander's update; the nearest material traders, brokers and Vista Genomics; fleet carriers that say who may dock and, when you click one, how long its price has stood; and the live feed in a slim bar along the bottom. |
| **Mining** | Live sessions: tonnes per hour, prospector quality, motherlodes. For Rhino surface mining, every planetary mining location you worked, with the body and the number to pick in the navigation panel to go back, what came out there and your notes, plus a surface radar to the numbered deposits and your ship, a minimap with a ring round the ground the Rhino worked at each deposit, and how far apart rigs go. **Where to mine (Rhino)**: landable bodies with planetary mining locations near you or along a route (from Spansh) and, for a material (Monazite, Platinum, Iridium…), the odds of finding it on each ground, from the locations commanders read in the game. **Ring hotspots**, for mining from your ship: the rings with hotspots of a commodity near you, how many in one ring, and where it sells best nearby. |
| **Colonisation** | Construction depots with the remaining tonnage per commodity, what you already carry, and **where to buy** each commodity near the site with enough stock for a full hold; stale depots marked, other commanders' depots kept apart. |
| **Fleet carrier** | Your fleet carrier and your squadron's: tritium, finances, capacity, crew and services, orders, jump schedule and history, a live jump countdown and cooldown, decommissioning, and a route for your ship back to it in one click. |
| **Engineering** | A blueprint **wishlist** (each grade's own rolls, several modules at once, Merc blueprints with their Merc Coins, or quick-add "upgrade to G5" from your ship) that becomes a **shopping list** and a **trader plan**, exactly what to trade at which material trader, with **where to get** what you're short of: the nearest material trader of its kind, planets rich in a raw material or markets that sell a commodity; engineers with your next step and the whole way to unlock each, unlocked first then by distance; Odyssey suits and weapons; synthesis; your materials and ship locker. |
| **Fleet** | Every ship and where it is, in transit included, with the landing pad it needs, its full loadout, engineering and modifier deltas; one-click **Open in EDSY / Coriolis** with the exact build. **Plan a loadout**: start from a new hull, one of your ships or a pasted build, change its modules and engineering and watch its jump range, speed, shields, armour, weapons, power, heat, mass and cost follow, with the materials the engineering takes; save builds, compare them and share them with EDSY or Coriolis. **Where to buy** one ship or module, or a whole build: the nearest stations that sell it, leaving out what you already have. |
| **Missions** | Active missions with expiry and cargo or kill progress, and a **massacre-stack tracker** that counts a kill once per issuing faction, so you see the true kills remaining; the goods your missions ask you to source, mine or donate, with where to get them; the recent history, which you can clear and bring back. |
| **Community goals** | The community goals you signed up to, laid out as four stops (out there, aboard, handed in, yours), with round-trip timing, nearest sellers for trade goals, alerts for goods that won't make the deadline and uncollected rewards. |
| **Combat** | **Fights near you**: the nearest wars and civil wars, the fights with conflict zones, with how far, active or pending, the two factions with the days each has won and what each stands to lose, the system's government, how old the report is and a route there; your current system first, with the combat sites your scans found and a note in a system run by a criminal faction. **How to fight legally**: where killing isn't a crime, how to pick a side, what makes you wanted and how you pay it off, with what Frontier's Law & Disorder update (December 2026) changed. |
| **BGS & Powerplay** | Your faction across every system it is in, read as a briefing: who is pushing on it, its wars and elections, where to go first, and a copy of it as orders for your squadron; or as a map of its systems where they are in space. And what you did for which faction and power since the tick (missions, trade, bounties and combat bonds, every sale of data), with your tick hour and period remembered, and the Powerplay merits you earned in each system. |
| **Logbook** | Activity, every journal event with its JSON and full-text search, travel, docking, and a credit ledger. |
| **Statistics** | Your career from the game's own statistics, in plain words: where your credits came from and went, each activity with its rank, records and the milestones within reach. What you did over 7, 30 or 90 days or all time, from your journals: time in the game, credits per hour, money in and out with trade counted by its profit, your balance over time (with a log scale), a chart by day and the period before for comparison. The same period ship by ship: time, jumps, earnings, kills, deaths and costs for each ship you flew. And every figure the game keeps, searchable. |
| **Bindings** | Your active presets per category, conflicts, missing essentials, a searchable list of every bound action and a printable reference card. Read-only: the app never changes your bindings. |
| **HUD & cockpit** | **HUD colours**, **Glare and exposure** and **Cockpit lights**: see [Make the cockpit yours](#make-the-cockpit-yours). |
| **Ask** | The AI co-pilot: plain questions ("where can I make the most money in the next hour?") answered from your ship, your whole fleet and its engineering, cargo, materials, ranks and engineers, your journal (any period you name), the market database and Spansh, with tools for price deals, selling your cargo, trade routes, shopping trips for several goods, commodities, nearest services, mining hotspots, where to mine and your surface mining sites, where to buy a build, engineering plans, the nearest wars, systems and their planets (and who has set foot on them), untouched biology, route and money-route planning, exobiology here and journal search, plus a built-in knowledge base. **What I can see and do** lists every tool it has, and **Stop** ends an answer. Google Gemini by default (one pasted key); Claude or a local model (Ollama, LM Studio) optional. Nothing else in the app needs it. |
| **Accounts & sync** | EDDN (schema-checked, with a test mode), EDSM journal sync, Inara profile sync (the app name is approved, so your personal key is enough) and EDAstro, each opt-in and each with its own pause, with retry queues that respect the service's limits. |
| **Alerts & voice** | Toasts plus speech (Windows speech or SAPI in the voice you pick, speech-dispatcher on Linux, `say` on macOS) for high-value bodies, likely valuable biology, sample spacing, motherlodes, a non-scoopable star when fuel is low, interdictions, hull critical, mission completion, carrier jumps and more, down to the priority you choose. The bell in the toolbar keeps every alert since Elite Nexus started, and the important ones can go to XSOverlay in VR. |
| **Overlay** | One small black island at the top of the game's screen that says what's going on in a word or two ("2 of 3 samples · Far enough", "Scoopable · 12 jumps · 231 ly"), opens up for the moments that need you (the next jump and where the route ends, an arrival worth it, an approach, a sample, a deposit, a pinned trade stop, docking and your landing pad, the data a station buys, an alert) and fades away when nothing does; it counts down your carrier's jump too. Click-through, it never takes the focus, and it shows only while the game is in front; see-through, or an opaque window of the island's own size, and a VR mode for mirroring it into a headset. On Windows, run the game Borderless or Windowed, since exclusive fullscreen hides every other window; on a Mac, run it in a window (the overlay shows there all the time); on Linux, the overlay works on X11 and natively on Wayland desktops with `wlr-layer-shell` (KDE Plasma, Sway, Hyprland, COSMIC), and automatically runs through XWayland on GNOME while keeping the main window on Wayland. |
| **Settings** | Journal and game folders found by themselves (every Steam library, Epic and Frontier folders; Proton, Wine, CrossOver and Whisky prefixes) or set by hand, even on a network share; voice (on Windows, the speech engine too), toasts and alert thresholds; the overlay; text size in fixed steps; the app-menu entry on Linux. Off until you switch them on: **Follow my flight**, which turns to Navigation, Exploration or Exobiology as you fly; your game screenshots saved again as PNG, named after the system and body; and **AI agents**, so Claude Code and other MCP programs on this computer can use Ask's read-only tools. A settings file that can't be read or a crash is kept and explained, never silently reset. |

## Documentation and links

* **[User guide](docs/USER_GUIDE.md)**: every page explained, with [Linux](docs/USER_GUIDE.md#linux) and
  [macOS](docs/USER_GUIDE.md#macos) notes. It is also what the in-app assistant knows about the app.
* **[Website](https://uruskan.github.io/EliteNexus/)**, one page per topic:
  [HUD colours](https://uruskan.github.io/EliteNexus/hud-colours.html),
  [Cockpit lights](https://uruskan.github.io/EliteNexus/cockpit-lights.html),
  [Odyssey glare](https://uruskan.github.io/EliteNexus/odyssey-glare.html),
  [Trading](https://uruskan.github.io/EliteNexus/trading.html),
  [Exploration & navigation](https://uruskan.github.io/EliteNexus/exploration.html),
  [Exobiology](https://uruskan.github.io/EliteNexus/exobiology.html),
  [Fleet & engineering](https://uruskan.github.io/EliteNexus/commander.html),
  [AI, voice & your data](https://uruskan.github.io/EliteNexus/companion.html),
  [Compared with other tools](https://uruskan.github.io/EliteNexus/compare.html) and
  [Thanks](https://uruskan.github.io/EliteNexus/thanks.html).
* **[Changelog](CHANGELOG.md)** and **[release notes](https://github.com/uruskan/EliteNexus/releases)**: what
  changed in each version.
* **Talk**: the [release thread on the Frontier Forums](https://forums.frontier.co.uk/threads/elite-nexus-free-companion-app-trading-routes-engineering-exobiology-hud-colours-that-keep-hostiles-red-glare-fix-etc.650288/)
  and [GitHub Discussions](https://github.com/uruskan/EliteNexus/discussions) for questions and ideas;
  [GitHub Issues](https://github.com/uruskan/EliteNexus/issues) for bugs, with `nexus.log` (and `crash.log`, if
  there is one) from the data folder (Settings › About › Data folder › Open).
* **Accounts you may want**: an [EDSM API key](https://www.edsm.net/en/settings/api) and an
  [Inara API key](https://inara.cz/elite/cmdr-settings-api/) for sync. The Frontier Companion API isn't supported
  yet; the journal already provides almost everything.

## For developers

Elite Nexus is written in Rust (egui/wgpu) and builds with a stable toolchain on Windows, Linux and macOS.
**[CONTRIBUTING.md](CONTRIBUTING.md)** covers building from source, command-line options, tests, developer tools and
how to send changes. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) tours the crates and threads, [AGENTS.md](AGENTS.md)
holds the working rules for this repository, and [docs/research/](docs/research/) the verified specs behind every
integration (EDDN, EDSM, Inara, Spansh, the journal, engineering, exploration, HUD colours and cockpit lights).

## Licence

Elite Nexus is free software: you can redistribute it and/or modify it under the terms of the GNU General Public
License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later
version. It comes with no warranty. See [LICENSE](LICENSE). Third-party data and fonts keep their own licences: see
[NOTICE.md](NOTICE.md).

The code is yours to build on; the name stays with the original. A changed version must say that it is one and must
not be presented as Elite Nexus, and the licence gives no trademark rights to the name or the icon
([LICENSE-ADDITIONAL-TERMS.md](LICENSE-ADDITIONAL-TERMS.md), under section 7 of the GPL). A fork needs a name and an
icon of its own: [NAME-POLICY.md](NAME-POLICY.md).

*Elite Dangerous is a trademark of Frontier Developments plc. Elite Nexus is an unofficial community tool.*
