# Changelog

What changed in each release, newest first. Add user-visible changes under "Unreleased" as you make them; at
release time that section becomes the new version. The release page shows a short section whole and, of a long one,
the summary it opens with (the lines before its first group), with a link to the rest here.

## Unreleased

### Fixed

- **Surface compass: glides are aimed at where they really end (#89).** The calls took a glide to run down to the
  ground, but it ends kilometres above it, so "Hold this slope" could leave you 3 km short. They now aim above the
  place, where the glide should end over it; the count to nose down, the aim and the prediction follow the planet's
  curve; and the island says how far may be left afterwards, as a range. On the way down it also says when you drift
  off the aim, before the glide begins; and a glide no longer opens with a wrong "Steeper" or "Shallower" from the
  game changing what it measures the altitude from. The figures come from seven recorded descents.
  A Caspian Explorer with Mk II ablative armour glides faster than they allow for and still ends further on.
- **Surface compass: calls to turn say the bearing too**, to match on the HUD's compass: "Ease right 8°" now comes with
  "Bearing 139°", open and on the small island, and the voice says "Ease right to 1 3 9". It says what holds for a
  while, such as "It is behind the planet", once per approach. Coming up to the point to nose down, it calls to ease
  onto the bearing from 5° off (it was 20°), and to slow down when you're too fast to nose down in time. On the way down
  and in the glide it names the turn still to make, and "Steeper" or "Shallower" comes only when it would move where the
  glide ends by more than that varies anyway. Far off and low, it says to climb gently, as orbital cruise is faster
  higher up, and above orbital cruise to go lower. The count says "Hold course", not "Hold level": level is where
  orbital cruise is fastest.

## [0.9.2] - 2026-12-27

### Added

- **BGS & Powerplay › Faction — one-click Spansh system import & faction lookup (discussion #29):** **Import from
  Spansh** on the **Faction** briefing, **Map** view and empty screen fetches every system Spansh currently lists the
  followed minor faction in (coordinates, controlling faction, and every faction's influence and states, resolving
  letter-case automatically) without needing the 4.5 GB station dump and without overwriting newer or same-time journal
  or EDDN reports already on the PC, while live EDDN and journal arrivals continue updating all imported systems from
  there. The faction picker also gains **Find on Spansh** so a newly installed copy can look up and import any minor
  faction before visiting its systems.

### Fixed

- **Updates › Restart now with Minimize to system tray on close:** clicking **Restart now** on the update banner or in
  **Settings › About** now closes Elite Nexus so the staged update can be swapped in and relaunched instead of being
  intercepted and hidden to the system tray or Dock.
- **Voice › Piper installation on Windows 10 and older Windows 11 builds (#70):** Piper's `.tar.bz2` runtime and voice
  archives are now unpacked in-process with the built-in `bzip2`/`tar` decoder instead of `System32\tar.exe`, fixing
  `unable to run program "bzip2 -d"` errors and external `bzip2` pipe hangs on Windows builds whose `tar.exe` lacks
  native `bzip2` support.

## [0.9.1] - 2026-12-26

### Added

- **Multi-monitor overlay selection (#68):** when more than one monitor is connected, Settings › Overlay lets you choose
  which monitor shows the overlay (or leave it on **Automatic**) across Windows, macOS, and Linux (Wayland
  `wlr-layer-shell`, X11, XWayland, and the GNOME XWayland worker).

### Fixed

- **Market, Trade routes & planners — restricted fleet carriers filtered by default with docking access badges (#71):**
  when **Fleet carriers** is enabled, carriers known to restrict docking (`Friends`, `Squadron`, `Squadron, friends`,
  `Owner only`) are now excluded by default across **Trade routes**, **Find commodity**, **Shopping trip**, **Abnormal
  prices**, **Run planner** (unpinned searches; pinned carriers stay active), **Sell my cargo** (which also gains an
  **Include** filter), **Services**, **Price alerts**, **Mining › Ring hotspots**, **Colonisation › Where to buy**,
  **Where to get it**, and Ask/MCP tools — keeping your own active personal and squadron carriers and the station
  you're docked at (`From this station`) exempt. A **Restricted** chip beside **Fleet carriers** (and **Restricted
  carriers** on **Colonisation › Where to buy**, plus pad/carrier filters on **Mining › Ring hotspots**) opts
  restricted carriers back in whenever needed.
- **Docking access badges everywhere & live `CarrierDockingPermission` tracking:** **Trade routes**, **Run planner**
  stops, **Colonisation › Where to buy**, **Price alerts** details, the **Station** tab's docked carrier row, and
  Ask/MCP tool results now surface each fleet carrier's last reported docking access (`Open`, `Friends`, `Squadron`,
  `Squadron, friends`, `Owner only`, or `Docking unknown`) directly without opening the station detail view, with
  narrow-column badge truncation and hover tooltips. Changing your own carrier's docking permission in-game
  (`CarrierDockingPermission`) now updates both the carrier state and local market database with timestamp ordering so
  older journal replays or `Docked` events cannot clobber newer docking access.

## [0.9.0] - 2026-12-26

A rebuilt interface that brings back the vibrant semantic colours and compact density of 0.8.x, alongside major new
tools across trading, exploration, BGS, voice and Linux.

- **Rebuilt interface with 0.8.x colours & compact layouts:** every page, chart, card and table follows one unified
  design with a collapsible sidebar, Compact and Roomy headers, semantic colour highlights (gold credits, purple
  Powerplay, green progress, cyan/green Market prices), and tighter layouts on Exploration, Market, Fleet carrier,
  Exobiology, Colonisation and Combat.
- **Offline Piper voice, Vosk voice commands & macOS voices:** optional offline Piper speech and 55-preset Vosk
  voice commands on Windows and Linux (X11 and Wayland hotkeys), plus system voice selection on macOS.
- **New pages & ship tools:** Community goals, BGS & Powerplay › Faction (briefing + 3D spatial map), Navigation ›
  Surface compass with orbital-to-ground calls, Fleet › Plan a loadout as an interactive ship map with Undo/Redo,
  Engineering › Tech broker & On-foot materials, Ask image attachments, Exploration › Known before you scan, Fleet
  carrier Cargo & Covered for, saved Navigation routes with Clear route, Commander switching, and Minimize to tray.
- **Faster, lighter live market feed:** live market data now streams over TLS via the signed RogueBeacon relay
  instead of a raw EDDN firehose, with a fast galactic price index (seconds instead of minutes), background
  database opening, and reduced HDD SQLite write load.
- **Linux Wayland overlay & Law & Disorder (4.5):** native `wlr-layer-shell` overlay on KDE/Sway/Hyprland/COSMIC,
  automatic XWayland overlay helper on GNOME, X11/XWayland `override_redirect` stacking, and journal/BGS/Combat
  updates for Elite Dangerous 4.5.
- **Seasonal Christmas theme & Winter frost HUD:** Sandra's Workshop at Frost Dock (Njambalba) holiday card,
  interactive cockpit bobbleheads, Festive Flak fireworks, header lights & icicles, gentle falling snow with an
  accumulating snowbank (pausing when unfocused; easy to toggle off), and a new **Winter frost** HUD colour preset.

### Added

- **Overlay stacking and dragging on X11 and XWayland** (Linux): overlays running on X11 or through XWayland
  (outside VR mode) request `override_redirect` with pointer-delta dragging so they appear reliably above fullscreen
  and borderless windows and can be dragged when unlocked without stealing focus. VR mode keeps a regular window-manager
  window.
- **Piper (Kristin)** is an optional offline English voice for Windows and Linux x64. Install it from Voice and alerts in Settings. The model stays loaded and generates each line on demand without storing audio.
- **Voice commands on Windows and Linux x64** use the optional offline Vosk English Small model. Search the 55 presets, filter enabled commands and edit phrases, replies and hotkeys side by side. Added shorter commands and acknowledgements. Listening retries automatically after microphone or model failures. Game hotkeys work on Windows, Linux X11, and Linux Wayland (via `/dev/uinput`, the XDG RemoteDesktop portal with pure-Rust `zbus`, or XWayland XTest — configure under Settings › Voice commands › Wayland hotkeys; by fernandofig and MrProSpectrumPT).
- **Voice packages** show download and installation progress for Piper and Vosk. Removing Vosk keeps your commands. Piper restarts an unresponsive voice process and retries the phrase once.
- **Set course to a system** announces the destination selected in the galaxy map at Normal priority.
- **Jump voice alerts** warn about the target star during hyperdrive charging. At jump start, **Arriving at a system**
  names the destination, mentions a scoopable star and counts down a known route. A low-fuel warning during the
  jump waits until arrival. Speech priorities are unchanged.
- **Native Wayland overlay (`wlr-layer-shell`) and automatic GNOME XWayland fallback** (Linux; by fernandofig, pull requests #38, #52 & #66):
  on Wayland desktops supporting `zwlr_layer_shell_v1` (KDE Plasma, Sway, Hyprland, COSMIC), the in-game overlay now stays on top,
  anchors at the top of the screen, can be dragged when unlocked, and avoids stealing focus natively without needing
  `WAYLAND_DISPLAY= ./EliteNexus`. On Wayland desktops without it (GNOME), Elite Nexus keeps the main window on
  Wayland and runs only the overlay in an isolated XWayland helper process (`--overlay-x11`). VR mode keeps a regular
  window so VR window pickers (such as WayVR) can mirror it, and `--no-layer-shell` switches layer-shell off.
  Tried on KDE Plasma so far; with more than one screen, the desktop picks the screen.
- **Overlay › Arrival names the planets with biology** (asked for by Gary Wimble, a supporter): the small island,
  which stays in supercruise and normal space while you're in the system, now says which bodies still have biology to analyse ("Bio A 2 a · A 4 b ·
  B 7", "+2" for those that don't fit) instead of "Bio on 3 bodies"; a body drops off once all its signals are
  analysed. Open, it shows a chip per body with its number of signals, struck through once done. Once every body is
  found, it also opens for biology still to do, not only for planets worth mapping.
- **Exploration › Current system: Known before you scan** (Settings › Exploration › Bodies known before you scan,
  off by default; asked for in issue #46): on arrival in an unpopulated system, the planets and moons others have
  shared that you haven't scanned yet, from the galaxy database and Spansh, biology first: likely species with their
  chance, what they're likely to pay, and the footfall with its source and age (archived EDDN scans looked up for a
  few biology bodies, as the assistant's `system_bodies` tool does). Asked once per system, while the tab shows it.
- **Engineering › Tech broker** (issue #49): browse Human and Guardian Technology Broker unlocks—including the
  Pre-Engineered Frame Shift Drive (SCO) V1 (Classes 2–7), Guardian boosters, modules and weapons—checked live against
  your materials and cargo with one-click **Where to get** lookups on missing ingredients.
- **Ask › Image attachments** (issue #49): attach or drag-and-drop screenshots and images (PNG/JPEG/WebP/BMP, automatically
  resized) onto the Ask co-pilot for multimodal analysis with Gemini, Claude and OpenAI-compatible vision models.
- **Settings › Display › Minimize to system tray on close** (opt-in, off by default; issue #49): clicking the window's
  close button hides Elite Nexus to the Windows notification area (with Open / Quit menu) or minimizes to the macOS
  Dock while voice alerts, the overlay and the live market feed keep running.
- **Navigation › Saved planned routes & Clear route** (Forum #145, issue #54): planned routes (Exact, Neutron, Fleet
  carrier, Road to Riches, Exobiology tours and Ask routes) persist across restarts in `routes.json` per commander,
  and a prominent **Clear route** button drops the active planned route in one click.
- **macOS voice selection** (issue #53): Settings › Voice & alerts now lists and selects the system voices reported by
  `/usr/bin/say -v ?` on macOS.
- **Seasonal Christmas effects** (20 December – 2 January): a panoramic **Sandra's Workshop · Frost Dock (Njambalba)**
  Dashboard holiday card with one-click route plotting and **Festive Flak** fireworks, spring-physics interactive
  cockpit bobbleheads on the sidebar commander shelf (click to cycle *Santa CMDR*, *Festive Thargoid*, *Cockpit
  Snowman* and *Hutton Holiday Mug*; wobbles on mouse brush and live FSD jumps/docking), a plush Santa hat on the
  sidebar icon, an evergreen pine garland with glowing lights and crystalline icicles on the header bar, subtle frosted
  snow caps on cards, a festive top rim on the in-game overlay, and gentle falling snow accumulating into a 2-layer
  wavy bottom snowbank (pausing automatically while unfocused so Elite Dangerous keeps its frame rate). Turn it off or
  back on from the `×` button in the bottom-right corner, the toolbar snowflake button, the sidebar app icon, or
  **Settings › Display › Christmas effects**.
- **HUD & cockpit › HUD colours: Winter frost preset**: glacial ice-blue HUD colour theme that keeps hostiles crimson
  even without the shader hook and pairs with **Keep hostile red, friendly green and shield blue**.

- **BGS & Powerplay › Faction has a map** (asked for by Falcon911 in GitHub discussion #29). **Map**, beside
  **Briefing** in the top card, draws your faction's systems where they are in space: a disc per system, its size
  your influence there, filled where you lead, green or red where you rose or fell over the period you chose, dashed
  grey where that change isn't known. Conflicts have a red ring, the Go first stops their numbers, you are the orange
  mark, and **Rivals** puts a dot on every system a rival you track is in. Drag, scroll to zoom, click a system to
  select it everywhere; names show where they fit. The map says which way it looks (from above unless your systems
  spread wider seen from a side) and lists the systems whose coordinates this PC doesn't know. The briefing stays as
  it was, and stays the default.

- **Switch between commanders** (asked for by Tuomasi on the Frontier Forums). With two or more commanders in your
  journals, click the name at the foot of the sidebar: a short list shows each one with when they last played and
  their ship, the one in the game marked, and a click shows that commander on every page, from credits and ships to
  the Logbook (Every event lists only their journal files) and Navigation's planned route (each keeps their own). A
  band at the top of the page says whose pages these are, with a Back button. Alerts, voice, the overlay, Ask and
  uploads stay with the commander in the game, and the pages go back to them by themselves when a game starts or
  changes commander; with two copies of the game running at once, they stay on your pick. The first time a second
  commander is found, a band says where to switch. With one commander nothing changes.
- **Surface compass** (asked for by fernandofig in GitHub discussion #23): guidance to a place on a body, as calls
  on the overlay that say the one thing to do now, with when: "Hold level, nose down in 0:10" in orbital cruise,
  "Steeper, aim 30° down" in the glide, "Ease right 8°, 12.6 km" flying in, "Land here" within 500 m, then
  directions in the SRV and on foot to within 25 m. Open, the island says why and what comes next, with a row of the
  steps down; VR's panel shows the same. **Guide** buttons on Mining's radar (a deposit) and on Exobiology (the next
  sample, using the species' colony range) start it; after the third sample it turns to your ship by itself. Places
  are kept per body on **Navigation › Surface**, a new tab: the plan in order, pasted coordinates (most forms, or a
  line somebody shared), the deposits, landings and settlements known there, and the plan as text to share. The calls come only from fresh Status.json positions: when the game stops writing while you're
  moving, they stop, the island turns yellow and says for how long and how far off you may be. In a taxi or as crew
  there are no calls, only distance and arrival. The calls can be spoken: **Say the calls aloud** on the Surface tab,
  or Settings › Voice › Navigation › Surface compass calls, off until you switch it on. The glide's height and speed
  are estimates until a descent has been recorded.
- **BGS & Powerplay: follow your faction.** A new **Faction** tab reads one minor faction across every system it is
  in as a briefing: one sentence on what changed since you last looked, every system as a dot by its lead and its
  change, a card for each faction pushing on you in several systems at once, your wars and elections with the days
  won and what is at stake, what rose and fell, where to go first (with **Plot route**), what the next tick can
  change (rules, never a forecast) and a sortable table of all systems. **Copy as orders** puts the briefing on the
  clipboard for your squadron. Pick the faction by name or take your squadron's, and track rivals. The figures are
  the game's own, from your journal and from EDDN while Elite Nexus listens to it; history is kept from the day you
  follow a faction, and a system nobody reported shows as unknown, never as unchanged. What you did yourself, and
  your Powerplay merits, are on the **Your work** tab.
- **Community goals** (asked for by Alvarrune on the Frontier Forums): a page for the community goals you signed up
  to, read from your journal. Each goal shows four stops: what's still out there to fetch (sellers near the goal from
  the market database, with stock, price and the report's age; pin one or plan a route there), what you carry that
  doesn't count yet, what you've handed in with your band and tier as the goal's board last showed them, and the
  reward that's yours. A Pit wall beside it times your round trips from your journal and watches the goal's price and the sellers' stock.
  The journal never says what a goal asks for, so the page learns it from your hand-ins or asks you to confirm its
  guess. Rewards still waiting and your earlier goals show when you've joined none. Voice and the overlay warn when
  you carry bounties and bonds worth twice your rebuy, when a goal ends within the hour with what it counts still aboard,
  and when you arrive a jump from a reward still to collect (each with its own switch under Settings › Voice). Ask
  answers "how is my community goal going?" from the same figures.
- **Linux: the overlay knows which window is in front on Wayland** (GitHub pull request #36 by fernandofig): with
  Elite Nexus running natively on Wayland, the overlay hides when you switch to another window and comes back when
  the game or Elite Nexus is in front again. It asks XWayland, where the game runs under Proton or Wine; a game
  running natively on Wayland (Proton's Wayland driver) with another Wayland window in front still can't be told
  apart, so there the overlay stays visible. It needs XWayland running and libX11 1.7 or later; if XWayland stops
  while Elite Nexus runs, the overlay is meant to stay visible until the next start (not tried on a real desktop yet).
- **Linux: "copy next system" on Wayland** (GitHub pull request #36 by fernandofig): after a jump the next system now
  reaches the clipboard on desktops that offer Wayland's data-control protocol (KDE Plasma, and wlroots desktops such
  as Sway and Hyprland), even with the game in front. Elsewhere it goes through XWayland as before.
- **A freeze leaves a line in nexus.log** (reported by Winblows on the Frontier Forums). When the window hasn't
  finished drawing for five seconds, nexus.log says so, with the page it was on, once per freeze, so a report of a
  freeze can be traced. How long the start took to the first frame is there too.
- **Market › Find commodity › Rare Goods › Every rare good** (asked for by NetworX on the Frontier Forums): every
  rare good one by one at its home station, with its system, how far it is from you, and the last price and stock
  reported there however old, or "No report" where the database has none. Rare Goods now sits at the top of the
  search field's list, where it's seen.
- Engineering › Materials has an **On foot** view beside Ship: the goods, assets and data in your ship locker with the
  same filter, each with what it's needed for in the suit and weapon upgrades, modifications and engineer referrals
  Elite Nexus knows, and what your backpack carries. Asked for by NetworX on the Frontier Forums.
- **Supporters skip the support card's wait.** If you sponsor on GitHub or bought a coffee, send your commander name
  with the card's **Send your commander name** link (or the website's Thanks page): it opens a short issue form on
  GitHub. That issue is public; to stay private, write your commander name in a private coffee message instead. Names
  go into `data/supporters.txt`, a public list built into the app: a commander on it gets Close on the card at once,
  from the next release after the name was added. Elite Nexus asks no server who you are.

- **Fleet carrier › Cargo: what your carrier holds** (asked for by Alvarrune on the Frontier Forums): the goods you
  moved to your carrier, took back, sold to its market or bought from it, kept from your journals, with when each last
  changed. The game writes the hold's contents nowhere, and the journal doesn't record other commanders' trades
  through the carrier's market or anything from before your first journal, so a line under the list compares it with
  carrier management's total, and you can correct a commodity or start from empty; your corrections are kept and
  later changes count on top of them.
- **Fleet carrier: Covered for** (asked for by ejms07 on the Frontier Forums): how many weeks of upkeep your
  carrier's balance pays for, on the Finance card. The journal doesn't record the upkeep, so it's estimated from the
  services running, at the weekly costs Frontier's carrier data showed in 2025 and 2026 (shipyard and outfitting less
  certain), and marked as such; hover it for the sum. A suspended service
  is counted at its full rate (whether it costs less isn't confirmed), so then the figure is the least it covers
  before jumps.
- **Colonisation counts your carrier's hold**: beside what your ship carries, each construction's list shows what
  your carrier holds of it and what's still to get, each as its own figure.
- **Overlay: the carrier's cooldown** (asked for by Alvarrune on the Frontier Forums): the carrier's capsule counts
  down to the departure and says the cooldown that follows ("Carrier → Colonia 7:42 +5:00", the cooldown in cyan),
  then counts the cooldown itself until the carrier can jump again ("Carrier cooldown ≈4:12"); beside something else
  its small capsule says "Cooldown". The journal doesn't write the cooldown: the 5 minutes are the game's usual figure,
  and the open island says so. Before the departure, when it can jump again is an estimate ("≈12:42"); counted from
  the departure because you weren't aboard ("≈"), the cooldown ends a little later, by however long the jump took.
  With your own carrier and your squadron's both jumping, the island says which is which and shows the other beside
  it.
- **Overlay: the next jumps of the route** (asked for by Alvarrune on the Frontier Forums): open for the next jump
  (charging, in hyperspace, in the galaxy map), the island lists the two stops after it too, each with its star and
  whether you can scoop it, so you see the next three jumps; in hyperspace they follow the star you're arriving at, and
  the route's last system is named once. They come from the galaxy map's route, else from a route planned for your ship
  on Navigation. A planned stop with no star given says "Star not known" rather than guessing, and one several jumps on
  (a neutron route's) says how many. The open island is a little taller to fit them; VR's panel, which is shorter,
  leaves the list out.
- **Overlay: what it says stays on screen** (asked for by NetworX on the Frontier Forums): a pinned market's order
  went away after a few seconds, and "Keep it when idle" kept an empty capsule. Now the trade stop's small island
  keeps what to do there and where ("Buy Tritium · Ray Gateway") from supercruise to the pad; near a body the body's
  approach comes first (a pin doesn't say which body its station is on), open with the order on its last line and
  small with the order in a capsule beside it; in
  a cockpit panel or the station's menus the island keeps its words ("Pinned here · Buy Tritium", "Pad 36") instead
  of turning into an empty capsule (it still doesn't open there, and alerts still wait for the panel to close); and
  **Keep it when idle** keeps your next jump, or else a market you pinned (here, or the first one elsewhere), with an
  empty capsule only when there's neither (a pinned fleet carrier by its callsign: it may have jumped since).
- **Overlay: the Rhino's hold** (asked for by NetworX on the Frontier Forums): mining in the Rhino, the island says
  the tonnes aboard ("Hold 12 t"): the Rhino's cargo list, shown while Status.json's figure agrees with it, so a list
  from an earlier drive or the ship's hold never shows as the Rhino's. The game doesn't write how much the Rhino's hold
  takes, so it can't say how full it is, and the open island says so.
- **Overlay: the planets worth mapping after the FSS** (asked for by NetworX on the Frontier Forums): the open arrival
  island lists the planets worth at least your High-value body setting once mapped and not mapped yet, the most
  valuable first, with what each is and is worth; with more than fit, the last line says how many more and what
  they're worth together. Once every body is found (closing the FSS, or found another way) it opens with that list
  for eight seconds, once per system, as soon as the island is about the system.
- **Settings › Voice: Speak these** (asked for by NetworX on the Frontier Forums): choose which alerts are spoken by
  what they're about, each with a switch, what it announces and an example. Scans have three rows of their own:
  Earth-like, water and ammonia worlds and terraformables; gas giants with life (most are worth little); and bodies
  over High-value body, so a cheap gas giant can stay quiet while an Earth-like world is still announced. An alert
  is spoken when its row is on and it reaches Speak from priority. Every row starts on, so nothing changes until you
  switch one off.

- **Texts you've read can go.** The sentences under a page's filters (what the view shows, and facts about the result
  such as "The best 200 are listed") end in a small ×: closed, they go together with their line, and an info icon
  moves up with the result count into the filters' card, showing them when you hover it and bringing them back when you
  click it. Blue banners with news (Accounts & sync's promise,
  a decommissioned carrier) close for good with an × at their top right; "The game is running" on HUD & cockpit
  closes to a small sign while you play. The legend under Market's lists of what the price dots' colours mean closes
  too, under every list at once, and gives the lists its row; each dot's tooltip says what its colour means. Closed
  stays closed after a restart. Settings › Display has **Hide explanations**, to start every such sentence closed (a
  line under a page's title that only says what the page is then moves into the title's tooltip), and **Show closed
  texts again**. Warnings and lines that say what to do now stay.
- **Exploration › Current system** can show bodies in system-map order or newest activity first. Automatic, basic,
  FSS and DSS activity has badges and dates in Newest First, where mapping moves the same body back to the top.

### Changed

- **Visual polish & compact layouts (0.8.x colours on 0.9.0 layouts):** restored vibrant semantic colours across the
  app (golden credits and payouts, purple Powerplay highlights and merit bars, green progress bars and positive BGS
  contributions, cyan/green Market Buy/Sell prices, tinted summary card rims) and tightened vertical density on
  Exploration (4-card summary row, inline `System Map | Newest First` switch, compact History rows), Market › Station
  (slim filter bar and 20+ commodities visible without scrolling), Fleet carrier (**Market orders** paired beside
  **Cargo** with inner scrolling above **Services** and **Jump history**, Forum #142), Exobiology, Colonisation and
  Combat.
- **Live market feed & disk I/O** (issue #65): reduced SQLite background write load on HDDs (larger commit batches,
  `synchronous = NORMAL`, WAL auto-checkpoint tuning and direct EDDN fallback option).
- **Piper speech fallback:** while Piper is selected but not yet installed, voice alerts fall back to system speech
  instead of staying silent while still showing the install prompt in Settings.

- **Live supporters list refresh**: on a live start, Elite Nexus now downloads `data/supporters.txt` from GitHub once
  in the background and caches it in `nexus-data` (a plain download sending nothing about the commander; skipped in test
  runs), so newly added supporters skip the support card's 10-second wait without waiting for another release.
- **Live market feed via RogueBeacon relay**: Elite Nexus now receives live EDDN market, station and exploration
  updates over TLS (`wss://`) from its own Ed25519-signed RogueBeacon relay (`rb.piramittek.com`, with automatic
  failover to `rb-eu2.piramittek.com`) instead of opening a per-client ZeroMQ firehose socket directly to EDDN. Every
  message is cryptographically verified against an offline-pinned root key, filtered and Zstd-compressed server-side
  for much lower bandwidth, and automatically catches up on missed updates via a crash-safe log cursor without firing
  stale price alerts.

For the game's Law & Disorder update (game 4.5, 9 December 2026). Written from the update's notes and the first
community descriptions of its journal; not yet checked against a journal from a 4.5 session.

- **BGS & Powerplay**: crimes count again with a 4.5 journal, once for each faction the crime is recorded with.
  Earlier journals count as before.
- **Logbook › Ledger**: fines and bounties paid in 4.5 are under "fines and bounties paid", once even if the game
  also writes the older payment line. Confirmed crimes and payoffs show in the activity feed.
- **Market database**: the new criminal security levels show as Low, Medium and High Criminal, not as Low, Medium
  and High security.
- **Statistics**: the four smuggling figures the game no longer writes keep their last value, marked "to game 4.5,
  no longer counted", so the career total doesn't fall. The new Crime figures read with their units.
- **Combat**: How to fight legally, the banner for the system you are in and the assistant describe the rules after
  Law & Disorder.
- **Market › Services** and the assistant no longer offer Interstellar Factors, which left the game.
- A ship newer than this version is taken to need a large pad in searches, so no station listed is too small for it
  (it was taken to fit a small pad), and the Market hint says so.
- The Copperhead's new modules show by their names in the game, and its armour by its grade.

- **The support card has a button for supporters.** "Already a supporter? Send your commander name" sits under
  the two support buttons, where it's seen; it was a small link in the card's last line. The first commander names
  are on the supporters list: those commanders close the card without the wait.

- **Find commodity says what "100+" means, and lists more on request.** Each list holds the first 100 markets in its
  order, a cap that keeps the page quick; the Show choice's tooltip now says so, and **Show 100 more** under a full
  list adds the next 100, as often as you like. The counts and the line under the filters name the number listed.
- **"Preparing the price index" can be made small.** Its X leaves an hourglass and its title while the index is
  prepared (hover it for the text, click it for the banner), as other work in progress does; once the index is ready,
  nothing is left.
- **EDDN quiet.** The toolbar's EDDN item says **EDDN quiet**, with an amber dot, when the live market feed is
  connected but nothing at all has arrived for two minutes. A stream that normally carries hundreds of messages a
  minute going silent usually means the game's servers are down (the weekly maintenance) or EDDN itself has stopped;
  the tooltip says so, says since when, and that Elite Nexus can't tell the two apart: it asks no server, it only sees
  the silence. A slow minute never shows it, and connecting or a dropped connection shows **EDDN connecting** (spelled out now: "EDDN…" read as a label cut short). The
  silence and its end are one alert each (**EDDN quiet**, **EDDN is back**) in the alert history; they're low
  priority, so they're spoken only if you lower Speak from priority, and Settings › Voice › Speak these has a new
  System group to switch them off.

- **Fleet › Plan a loadout is a map of the ship.** Every slot of the hull is a part you can tap: hardpoints under
  the nose, utility mounts, core internals and bulkheads down the middle, optional internals on the wings, each sized
  by its slot, with its class and rating, its engineering and a bar for the rating. The map is drawn from the hull's
  slots, the same way for all 49 hulls; it isn't the real ship's shape, and a note on it says so until you close it.
  A card beside the map shows the part you tapped: its ratings as buttons that each say what picking them gains or
  costs, the modules that fit, and the engineering as plain picks (blueprints with what they gain, grade, roll,
  experimental effect, engineers, materials, your module's real figures). **Same on the other N** plans the same
  engineering for every module of that kind, and **Lightest (D)**, **Best (A)** and **As it was** fit all core
  modules at once. Six figures stay in view under the map (jump range, speed, shields, armour, power, cost): point
  at a choice and they show what it would do before you pick it; click one for its detail, which holds everything the
  old panels did (Overview, Defence, Weapons, Power & heat, Travel, Compare). New: **Undo** and **Redo** (Ctrl+Z,
  Ctrl+Y) step through your changes (a drag of a number is one step), and **Against** picks what every change is
  measured from, Overview's differences too. Save, Share and Where to buy are in the row over the map; Where to buy
  still searches in one click. The figures and their sums are unchanged. Two things work differently: a module you
  swap in keeps the engineering planned for the one it replaces where the game offers that blueprint for it (another
  rating of the same drive), with its experimental effect only where the new module takes it, instead of coming plain;
  and other bulkheads drop the engineering planned for the old ones, while going back to the bulkheads the plan started
  with brings theirs back.
- **Find commodity's summary and Abnormal prices answer in about a second**, where with the Spansh import they took
  seconds to minutes: a commodity's galactic average now comes from a small price index instead of hundreds of
  thousands of market rows (on a 6.7 GB database, gold's summary straight after a start went from 20 to 0.6 seconds,
  Abnormal prices within 100 ly from almost two minutes to under half a second). The first start after this update
  prepares that index once, in the background: about two minutes on a full database (well under a minute if Windows
  still holds the file), while the window works as usual. A banner on those two tabs says so; until it's done they
  still answer, the slow way. Closing Elite Nexus meanwhile is safe: the next start begins again. The database grows
  by about 19 MB.
- **Abnormal prices within 100 or 500 ly** reads only the markets in range, with the same results: prices up to 30
  days old within 100 ly take under a second straight after a start (over three minutes before), and a few seconds
  within 500 ly. The whole galaxy still reads the indexes of unusual prices: under half a second for 72 hours, a few
  seconds for 30 days.

- Overlay: while a cockpit panel or the station's menus are open, the small island keeps its words instead of
  turning into an empty capsule; it still doesn't open there.
- Overlay: **Keep it when idle** now keeps your next jump or a pinned market in view, not only an empty capsule.
- Overlay: the carrier's island stays through the cooldown after a jump, and opens for five seconds at each
  departure when nothing else is going on.
- Overlay: the trade stop's small island leads with the order ("Buy Tritium") rather than the station's name.
- Overlay: an arrival's small island says how many planets are worth mapping ("2 worth mapping") before "First
  discovery".
- Overlay: the island opens only for the moment it is showing; an opening for something it isn't about no longer
  opens it on something else.
- Overlay: the small island shares its width differently in every moment: the part on the right can always take at
  least half when it needs it, where it used to get at most 60 %.
- **Mining hotspots moved to the Mining page** (GitHub issue #4, asked for by nhok0169): Market › Mining hotspots is now
  Mining › Ring hotspots, beside the Rhino's Where to mine, now called Where to mine (Rhino). The search, its results,
  the pins and the links to a buyer's market work as before, and a "where to get it" panel's Ring hotspots link opens
  it there. Each finder now says before its first search what it finds and from where: Ring hotspots, rings for
  mining from your ship, from Elite Nexus's own database; Where to mine, bodies for the Rhino, from Spansh. Left open
  on the Market page, it opens on the Mining page next time.

- **Roomy is a header of its own again**: **Settings › Display › Header and tabs** now has two choices. **Compact**,
  the default, is the header bar, tighter with More in a small window as Automatic was; **Roomy** puts the page's
  title large with its line under it and the toolbar at its right, and the page's tabs under that as words with the
  one you're on underlined in orange, on as many rows as they need, never under More. A settings file that says
  Automatic, or Compact, keeps the bar; one that says Roomy gets the new Roomy header.
- **Market › Sell my cargo warns when the best buyer wants less than you carry**: in Best buyer per commodity, a
  demand below the tonnes in your hold shows in yellow with a warning sign. Its tooltip says how many of your tonnes
  that buyer wants, that the price it pays falls once its demand is met, and which buyer in range takes the whole lot,
  at what price, or that none does.

- **Grey text is lighter and easier to read**: labels, captions, units and card titles now use a light grey
  (`#BEBEC2`) instead of a dim one, so small text no longer looks washed out, as it did at 100 % on a Windows screen.
  Values stay white and bolder, so the two still read as two levels. Lines and marks that should stay quiet (Mining's
  map scale and landing rings, the trailing side of a conflict) keep the old grey.
- **Market › Find commodity's summary is one slim row**: the commodity's name, its galactic average, the cheapest and
  best prices in range and how many markets sell and buy it sit side by side in about a third of the height they took,
  so the list shows two more markets (at 1600 × 1000, seven rather than five). What the whole database knows sits
  beside them, or behind an info icon at the row's end in a narrow window.
- **The page's header is one bar**: the title, your figures beside it, the page's tabs and the toolbar sit in one
  panel level with the top of the sidebar, so the page starts much higher (at 1600x1000, Market 58 pt and the
  Dashboard 38 pt higher). The tabs are pills, the one you're on highlighted as the sidebar highlights your page; when
  everything fits they share the title's line, otherwise they take a second line inside the bar. What a page is for
  is now in its title's tooltip.
- **Fold the sidebar by hand**: a small arrow on the sidebar's edge, halfway down, folds it to icons or opens it to
  page names, in any size of window, and the choice is remembered. Folded in a wide window, the page gets about
  180 pt more width. **Settings › Display › Sidebar** chooses Automatic (icons in a window narrower than 1180 pt, as
  before), Page names or Icons only. With icons only, the app's version and a newer version's arrow are there too.
- **More room for the page in a small window**: in a window narrower than 1200 pt or lower than 900 pt (a laptop,
  or larger text) the bar is tighter, and tabs that don't fit go under **More** at the end of their row; the tab
  you're on always stays in view. **Settings › Display › Header and tabs** chooses Automatic, always Compact or
  always Roomy.
- **Explanations fold into their cards**: where a card's figures come from, what it can't show and how it works now
  sit at the end of that card as a line with an info icon and a short title ("Where these figures come from"); a click
  opens the whole text, and the app remembers what you opened. Nothing was cut. Warnings that change what to do now
  stay in view. On Mining › Where to mine, Statistics, Colonisation, Combat, Fleet › Where to buy and Market.
- **Market's tables end more quietly**: the live feed's line ("Live · 12 msgs/min …") is gone from every table; the
  feed's state stays in the toolbar and on Database & feed. A table with an Updated column ends with what its dots
  mean, small. Database & feed's cards are as tall as their content, and its latest messages scroll in a box of their
  own, so the page no longer jumps as messages arrive.
- **A quieter, clearer look** (docs/DESIGN.md): card titles are small and grey
  instead of coloured with an icon, so what a card holds reads first; figures set their unit smaller and grey
  (`19.6 ly`, `35.5 M Cr`); meters are slim, with an amount beside them instead of inside; badges are small rounded
  tiles, tinted only when the colour means something; buttons have rounded corners, a delete button says so in red,
  and keyboard focus shows a ring. Cards sit a little further apart, and source notes start with an info icon.
  In a switch between views, the highlight slides to the one you pick. The
  tables on Market and Fleet › Plan a loadout draw a hairline between rows instead of stripes, under small grey
  headings, and outline the selected row. The notices at the top of the window (a settings file that couldn't be
  read, an unclean exit, running from the zip, an old cockpit-light dimmer) are yellow banners: what happened and
  what to do in one paragraph, their buttons at the right.
- **The window's frame, redrawn**: the sidebar is a flat panel with grey group names, roomier rows that close up in
  a short window before the list has to scroll, and at its foot your commander with **In game** or **Offline** and
  the current system. The fuel gauge that was there has gone; your fuel is on the Dashboard's ship card.
  The toolbar is quieter: credits in white, the EDDN rate with a small line showing how it went over the last ten
  minutes, uploads as **Sent n** with an amber dot when a service is paused or rejecting, and flat round buttons; the
  bell shows an orange dot for alerts you haven't seen instead of a number (hover it for how many).
- **Charts** (Statistics, BGS & Powerplay, a market's price history, Fleet › Plan a loadout's firepower) are drawn one
  way: a quiet grid with round amounts up the side, thin lines and narrow columns with rounded tops in one blue (a
  legend names each colour where there are more), the last point or the best day labelled. Hovering a chart, or
  Tab and the arrow keys, snaps to a day and lists its figures. Each chart has a **Chart** / **Table** switch
  (remembered) for its figures as a table: the balance at the end of each day with its change, every day's jumps,
  light years, credits and time, merits a day, each recorded price change. A market's price history steps from one
  reported price to the next and runs to the latest report, with whole credits up the side, where "12 k" on every
  line hid the change; the damage types on the Firepower card keep a colour each.
- **The Dashboard is redesigned.** Your balance is the one big figure, with its change this session under it; ranks
  (with how far you are to the next one), your ship's figures and its fuel, hull and cargo, the system's facts and the
  station's services are laid out in clear blocks, and each card ends with a link to where there's more
  (Engineering, Fleet, Find valuable bodies, Open the logbook). The line under the title says where you are, your
  carrier by its name. Activity shows the last 12 events with an icon each and a copy button beside every system
  name; Logbook › Activity still has them all. Fuel and hull turn red and say **Low** under a quarter. The Commander
  card no longer runs under the Ship card in windows about 1,300 px wide. Activity lines for docking and undocking now
  say the system.
- **Navigation is redesigned.** The planners are cards to pick from, and each planner's form is a card with labelled
  fields. The route is a card of its own: its figures, a ribbon of its stops showing where you are (between
  waypoints too, on a neutron route), and a table of waypoints with copy buttons and their state (done, you are here,
  next). **Next** copies the next system and says "copied" while that is the last thing Elite Nexus copied. The line
  under the title says where your route goes. The fleet carrier planner shows your carrier and the nearest carrier
  administrations as two cards.
- **Galaxy map**: its controls, its layers and the card of what you pick look like the rest of the app, and a legend
  says what each mark is. Fleet carriers are indigo and squadron carriers gold (green and purple mean other things
  now), and you are orange. Search finds your route's stops, carriers and ships too.
- **Fleet is redesigned.** **Ships** lists your ships beside the one you pick: each with its ident, pad, engineered
  modules, where it is, its value and jump range, the one you fly first and marked Active. The ship's card leads with
  its jump range, value, rebuy and cargo, copies its system with a button, and lists its modules over their slots with
  their engineering as chips. **Plan a loadout** puts the build's name, cost and actions in one card and its slots in
  rows; the pips and discount sit in a card above the panels; each figure says how it changed with an arrow; power is
  a meter that turns yellow past 90 % of what the power plant makes and red over it; the tables line their figures up
  on the right, and a click anywhere on a hull's row in Every hull starts a plan from it. **Where to buy** starts from
  two cards, A ship or module and A whole build; its settings sit in one card above the stations it finds, each with
  its kind, state, system (with a copy button), distance, how fresh its data is and the price; two stops, items no
  station sells and prices Spansh doesn't have are notes among the results. Copying a build says so.
- **Statistics is redesigned.** **Activity** says which days its period covers; its four tiles compare each figure
  with as long a stretch just before and show a trend; Balance fills its card; **Money in and out** is one chart,
  money in to the right of a line and money out to the left, under In, Out and Net, and names every category (no more
  "1 more"); By day names its best day. **Career** shows where your credits came from and went, each activity's rank
  as a meter, who you carried most and rolls by grade as ranked bars, and records and milestones in three cards.
  **Ships** is a sortable table with the numbers lined up, and a click anywhere on a row opens the ship (a click on its
  words used to select them instead). **All statistics** has Find a statistic and Show zeros at the top, and says how
  many figures show.
- **The Logbook is redesigned.** Each tab has its filter at the top and a line saying what the list shows and how
  many. **Activity** is the Dashboard's Activity in full, by day, each system with a copy button. **Every event** says
  how long a search took and shows the event you open as JSON beside the list, with Copy JSON. **Travel** opens with
  your jumps, distance, systems visited and the system farthest from Sol, each system with a copy button; **Docking**
  shows each station over its system and what kind it is; the **Credits ledger** adds up what it lists, in and out.
- **Exobiology is redesigned.** **This system**: the sample you're taking with its three steps, colony range, value
  and a "Too close" meter on the surface, beside what your unsold samples should pay (two lines a sample, the
  first-logged bonus marked); the biological signals as a table whose genera and species are tags: analysed, being
  sampled, predicted. Species you sampled where no DSS map named the genus are listed now. **Find planets**: each
  strategy explains itself; the search's settings sit in one card above the results, each under its label, with Sure
  value's all in view; the bonus hunt's findings are a bar with a line per outcome, and the planets and routes are
  tables with a copy button beside every system. A search that fails says so in a banner, and while a new one runs the
  last results stay.
- **Exploration is redesigned.** The line under the title says what you've explored and what's unsold. **Current
  system**: cards for the system, its value and the bodies worth the most; the bodies as a table with tags (landable,
  high gravity, biology, first discovery and more) that wrap; a body's details beside the table, staying in view as
  you scroll; signal sources with a copy button on every name. **Find valuable bodies**: its settings in one card, the
  tour as a table. **Unsold data**: what it's worth together and what you've sold, then the systems; **History**: pick
  what to show above the list. **Codex**: each entry over its system, New marked; a click opens the system with the
  body. Every system name has a copy button, and so has a body's in its details; values worth the high-value amount
  are bold instead of gold.
- **Fleet carrier, Colonisation and Missions are redesigned.** **Fleet carrier**: your carrier and your squadron's
  are tabs; the Carrier card leads with its name, its system with a copy button, its tritium, cargo and jump range;
  the jump countdown or cooldown is the Jump card's big figure; finance is a row of figures with the tariffs under it,
  and market orders, services and the jump history are tables and an activity list. **Colonisation**: each depot is a
  card with its progress as figures and a meter, and what it still needs as a table beside them (above it in a narrow
  window), with how far along each good is; a depot out of date says why in a note; where to buy lists each good's
  nearest seller over its system, with a copy button and how fresh the price is; your claims and the depots you hid
  are cards of their own. **Missions**: a massacre stack shows the kills to go beside each issuing faction's share;
  active missions are a table with each mission over its faction, the destination system with a copy button over its
  station, and the time left in yellow under six hours and red under one, with an icon; the goods your missions ask
  for are rows with their tonnes; the history is a table with each outcome as a dot and a word.
- **Engineering is redesigned.** The **Blueprint planner**'s choices sit in one card above everything they scope
  (module, blueprint, the grade to reach and to start at, modules, experimental effect, Add to wishlist), with a line
  saying the plan and its rolls; under it the blueprint, its effects at that grade as green and red tags, and **What
  it needs**: what you hold and what you're short of as figures over a meter, then a table of each material with what
  you have, need and lack; **Where to get it** opens right under its row. Who can do the grade and what a roll takes at
  each grade are in view under it, no longer a click away. Beside it: upgrades from your ship, the wishlist and the
  shopping list, each a table. **Materials** lists each kind in a table, every count beside a small meter that stays
  grey until 90 % of what you can hold and then turns yellow with "Near cap" or "Full". **Engineers** opens with how
  many are unlocked, invited and known, then a table with a copy button on each system; one engineer's card shows your
  rank as a meter. **Suits & weapons** and **Synthesis** show what each recipe takes as tags, what you have against
  what it needs, the ones you're short of in yellow. **Where to get it** (Engineering and Missions) is one table of
  places, each with its system's copy button, distance and how fresh the report is.
- **Mining is redesigned.** **Sessions and sites**: the live session is a card with where you are (the body, its
  system with a copy button, the mining locations the Rhino worked as tags), the tonnes refined as its big figure with
  the rate, duration and prospects under it, and what came out as a table beside it with the richest prospect of each
  material. The **surface radar** has a legend: you in orange, the deposits in blue with their numbers and the ground
  the Rhino refined on, your ship and where it landed in grey; under it the marks are a table with their distance,
  bearing and your note. **Placing rigs** shows how many rigs fit as figures. **Surface mining sites** is a table (the
  location over its system with a copy button, what came out as tags with your note under them, how many of the body's
  locations you've worked, the last visit, a route there), with **Gave** above it to show only the locations that gave
  a commodity; **Previous sessions** is a table too. **Where to mine**: its filters sit in one card ending with Search
  (the distance from the star, the distance from the line and the stops are no longer under Options; the last two are
  fields you step or type, up to 1,000 ly and 2,000 stops), with how many it found and how long Spansh took under it;
  the bodies and the stops are tables with a copy button on every system and a stop's bodies as tags; **In this
  system** and **Your grounds** are tables under the results.
- **Combat and BGS & Powerplay are redesigned.** **Combat › Fights near you**: being wanted, a war where you are and
  an anarchy are red and yellow banners at the top; your system's card has its name with a copy button, the combat
  sites your scans logged as tags, and its conflicts as a table beside them; the search choices are a card above the
  list, with a line saying what it shows and how many it found; the fights are one table, each system with its copy
  button and its government and security as tags, the conflict and its state as a dot and a word, the sides with
  their days won and stakes, the distance, how fresh the report is and **Plot route**. **How to fight legally** opens
  with the coming rule change as a banner; each topic is a card with its icon, and your first conflict zone is four
  numbered steps side by side. **BGS & Powerplay**: the period and the tick hour are a card above the page, with a
  line saying what's counted; the Powerplay card leads with the merits you earned in the period as its big figure,
  your rank, all your merits and the time pledged under it, beside **Merits by day**; each system's card has a copy
  button and its merits as a tag, its factions a table with the harmful work in red (in a narrow window, each
  faction's work as tags beside its name).
- **HUD & cockpit and Bindings are redesigned.** **HUD colours**: the preview has a card of its own beside the
  controls in a wide window (above them in a narrow one), with what each standard colour becomes as a row of tags
  under it and anything the colours put at risk as a yellow note; **In the game** names the theme in use in large type,
  with Apply, Undo and "Not applied yet" under it; the themes to start from are tiles in their colour; Saturation and
  Brightness are number fields with − and +; **Matrix**'s nine numbers and a theme you paste in are monospaced on a
  dark well. **Glare and exposure**: the three presets are cards that say what each one does (it was only on hover);
  what the game uses now is a row of tags. **Cockpit lights**: the calibration is a card of its own (when, for which
  game, what it found), Light kept and Reach are number fields, Remove is a red button that still asks first, and a
  key something else uses has a yellow note under it. EDHM or another mod in the game folder, a game folder that
  wasn't found and the game running are banners at the top of the tab. **Bindings**: your presets, conflicts, missing
  essentials and devices in four cards, each count over its list, then one card of filters over
  the actions table, each action over its category; the page scrolls as a whole, and the warning that the bindings
  shown aren't the ones the game uses is a yellow banner.
- **Settings, Accounts & sync, the welcome and Ask are redesigned.** **Settings**: each section is a card in two
  columns, every row a setting with a line saying what it does and its control at the right; folders and the voice go
  across the card under their label, so a long path wraps instead of being cut off, and a folder's field has
  **Browse…** beside it. The journal's figures head its card, with its state as a dot and a word. Speech rate, volume,
  how long banners stay, the high-value threshold and the planet-view height are number fields with − and +, and what
  happened (a voice test, a folder you entered, the last screenshot) is a note in the card. **Accounts & sync**: the
  promise (off until you switch it on, keys kept on this PC, history never uploaded) is a banner at the top, and each
  service is a card with its state as a tag (Off, Sharing, Syncing, Paused, Error) and what it sends and never sends as
  tags; a key is a masked field with **Save** and **Remove**, and the last upload, a pause or an error is a note in the
  card. Before a commander is loaded, the journal problem is a banner over the journal folder's card. The **welcome**
  shows what your journals hold as figures. **Ask**: your questions are tinted bubbles at the right, the answers sit at
  the left with the sources each used as quiet rows over them, and the question box stays at the bottom; setup is a
  card with numbered steps and a masked key field.
- **Monospaced text** (the HUD colour matrix you paste in, a Logbook event's JSON, the likelihoods of a body's
  predicted species on Exploration) is set in Hack, the font that comes with Elite Nexus, on Windows too. It was
  Cascadia Mono or Consolas from Windows, so it looked different there than on Linux and macOS.
- **The licence says what a changed version may call itself.** Elite Nexus stays free software under the GPL,
  version 3 or later: anyone may run, change and share it. From this version on, two terms the GPL's section 7 allows
  come with it (`LICENSE-ADDITIONAL-TERMS.md`): a changed version must say that it is one and must not be presented
  as Elite Nexus or as its official successor, and the licence gives no trademark rights to the name or the icon.
  `NAME-POLICY.md` says how the name may be used: unchanged copies keep it, a fork takes a name and an icon of its
  own.

### Fixed

- **Stuck FSD target in the overlay** (Forum #146/#148): jumping to a targeted system or deselecting/replacing a
  single-hop FSD target in-game now clears the stale target immediately instead of leaving it stuck in the overlay
  until restart.
- **Own Fleet Carrier market orders & docking access in Market searches** (issue #64): setting or cancelling
  non-black-market `CarrierTradeOrder` orders and reading `CarrierStats` now update the local galaxy database
  immediately (so 0-stock buy orders appear right away and own carriers show their real docking access instead of
  "Docking unknown"; local database only, never uploaded to EDDN).
- **Colonisation › Carrier hold drift warning** (Forum #131–#133): when your carrier hold list diverges from carrier
  management's total, Colonisation now shows a warning banner with a one-click **Check carrier cargo** jump to
  Fleet carrier › Cargo.
- **Segmented control & sidebar hitboxes** (issue #49): clicking anywhere within a segmented button's capsule or
  sidebar item registers cleanly with a pointing-hand cursor.
- **Long-session scroll stutter.** Scrolling Logbook, Exploration, Missions and Market no longer slows down over a long
  session: stale tooltip layers are pruned while the window is idle (keeping `ui-state.ron` and per-frame layer lookups
  bounded), UI state autosaves every five minutes instead of every 30 seconds without re-serialising unchanged
  `settings.json`, changing systems or logbook rows reuses fixed scroll IDs instead of leaking persisted scroll states,
  and Logbook (Activity, Travel, Docking, Ledger), Exploration (History, Unsold data), Missions history and the page
  header cache their work instead of rebuilding or relocking on every scroll frame.
- **Docked on foot.** Walking around a station concourse, hangar or carrier interior no longer drops the docked status
  when `Status.json` clears the ship's docked flag, so the Docked overlay, Vista Genomics / Universal Cartographics
  reminders and station context stay accurate while on foot.
- **Mining sessions.** Ring mining sessions started by launching a prospector or collector limpet now record their
  system and ring instead of "Place not recorded". Active mining sessions also end on log-out, returning to the main
  menu, ship destruction or starting a new game session, so offline hours between runs in the same ring are no longer
  counted in the duration or tonnes per hour.
- **Mission material and commodity rewards.** Ship engineering materials (`Raw`, `Manufactured`, `Encoded`) and
  commodities earned from completing a mission now update your inventory immediately instead of waiting for the next
  login.
- **Massacre mission stacks.** Completing the oldest mission in a massacre stack no longer redirects the stack's hunting
  system to the hand-in system while other missions in the stack still have kills to go.
- **Ask › Exobiology.** Expected exobiology payouts for the current system now honour populated systems and species
  already logged (`WasLogged`), matching the Exploration and Exobiology pages instead of applying the 5× first-logged
  bonus everywhere a planet had no footfall.
- **Cockpit lights calibration.** The count of recorded shaders now updates live while calibrating (unlocking **Finish
  calibration** without leaving and re-entering the tab), and closing the game finishes the calibration automatically
  even when you have switched to another page or tab.
- **Community goals.** Pinning a seller before your first hand-in now keeps the commodity's symbol and display name on
  the Market page and the overlay, instead of pinning an unnamed entry.
- **Market › Sell my cargo.** Best single-stop recommendations for mixed holds now look up the full market of each
  candidate station for every commodity you carry (instead of missing commodities where a station ranked outside the top
  60 buyers), and the summary line notes when the 15-station or 60-buyers-per-commodity caps apply.
- **Fleet › Plan a loadout.** Engineering material totals now use the per-grade roll counts from Engineering › Blueprint
  planner (1 at G1 up to 5 at G5 by default, or your custom counts) instead of a hardcoded 3 rolls at every grade.
- **Overlay › Jump countdown on planned routes.** On a multi-jump leg of a planned route (such as a Spansh neutron
  route), jumps remaining and "Neutron in N" now count down on every intermediate jump using your live in-game route
  instead of staying frozen at the leg's initial count until arrival.

A code audit of everything since 0.8.2, before the test in the game. Found by reading and by test runs; not yet
tried in the game.

- **Uploads.** When Elite Nexus starts, starts again after an update or reads the journals again while you're inside
  an Operation or crewing another commander's ship, nothing goes to EDDN, EDSM, Inara or EDAstro until the game says
  you're back in the main game, the crew ends or the game starts again. Before, such a start sent Operation play as
  main-galaxy play, and crew events under your name. Accounts & sync now says when nothing is uploaded, and why.
- **Voice and alerts.** A planet's biological signals and mapped genera are announced once. The game writes them again
  whenever you come near the planet (an approach, a login, stepping out of a lift at a station in its orbit), and
  each time the voice read them out again, also on a planet you had finished (reported by NetworX on the Frontier
  Forums).
- **Uploads.** When a commander plays for the first time beside another, EDSM and Inara now always wait for you to
  say whose account it is. For a moment, the other commander's events queued just then could still go out as before,
  and the new commander's first events were dropped instead of waiting.
- **Inara.** The profile sync no longer brings back a ship you sold earlier in the session, no longer puts a
  transferred ship back at its old station, and no longer re-creates a deleted suit loadout or undoes a rename. It
  sends your state as the session ended.
- **Ask.** Picking another provider under Other providers and model now removes the saved key, so a key only goes to
  the service it was saved for. It used to be sent to the new one: to Anthropic, to a local model's address, or to any
  address typed. Changing another service's Address to a different host or port removes its key too; changing only
  the path keeps it. A local model is never sent a key, and its card says "Nothing leaves this computer" only while
  its address is this computer.
- **Cockpit lights.** An install that finds a file in its way (such as a d3dcompiler_47.dll left by an EDHM removed by
  hand) now changes nothing and names that file. One that fails part-way takes back what it added. A 3Dmigoto
  d3d11.dll left without its configuration by an earlier failed install is named as such instead of being taken for
  another mod.
- **Commanders.** Playing both the live galaxy and Legacy (Horizons 3.8, a galaxy of its own since November 2022) no
  longer mixes the two. Legacy play since then is its own profile, "CMDR Name · Legacy" in the commander list, with
  its own credits, ships, unsold data, missions and statistics: a death in Legacy no longer clears your live unsold
  data, and the Dashboard and Statistics no longer show Legacy's credits or jumps. Legacy play is never sent to EDSM,
  Inara or EDAstro and never counts as a second commander on Accounts & sync; EDDN, if you share with it, still gets
  Legacy's game data marked as Legacy, as EDDN asks. Journals from before the split stay with your commander as
  before. Tested on made-up journals only: if you play Legacy, please say how it looks.
- The commander list no longer shows a second commander who never played, such as a name your journals only mention,
  and never says "Last played 1 January 1970" (reported by AsmoBlack on the Frontier Forums). A name from journals
  before December 2018 without a Frontier ID isn't counted beside a commander who has one, as uploads already did.
- Closing Elite Nexus now writes what its galaxy database still held and folds the database's journal file into it,
  so the next start opens it faster. It never holds the closing up for more than a second, and an update's Restart
  now not at all.
- Market › Database & feed says why it has no figures when counting them failed; a folder picker that stopped
  unexpectedly says so under its Browse button.
- Mining › Where to mine › Along a route: after switching commanders, the Mined tags on the stops are the shown
  commander's, also when both had mined as many sites.
- Exploration: a populated system opened from History or Unsold data no longer counts the first-logged bonus (5×) in
  its planets' biology values. Elite Nexus asks its galaxy database whether the system is populated; where it can't
  tell, the values leave the bonus out and say why. Long signal names on Current system wrap in a narrow window
  instead of being cut off.
- Fleet › Plan a loadout no longer lets you fit a second shield generator; a build saved with two still opens with
  both and says which one the shields count. It writes the landing pad as "Small pad", "Medium pad" or "Large pad".
- Amounts under 10,000 credits have a thousands separator ("6,600 Cr", not "6600 Cr"), as do Plan a loadout's
  figures (shields, armour, mass, ranges).
- With an update waiting, Settings › About no longer shows a second orange button next to the update banner's own.
- Statistics: an empty period says why on one line ("You last played on 04 Nov 2026.").
- **Starting and reading journals.** Elite Nexus started in the first minute after Windows booted no longer loses
  every live journal update for the rest of the run.
- A hand-edited banner time or text size in settings.json can no longer stop Elite Nexus from starting.
- A journal with a damaged byte in it no longer has its whole session replayed as new at the start (twice the
  ledger, jumps and alerts). The first journal in a new folder is read from its first line, and a journal saved with
  a byte order mark reads too.
- Selling a long trip's exploration data no longer freezes the window, and loading the journals at the start is
  faster for explorers.
- settings.json is flushed to disk before it replaces the old one, so a crash or power cut can't leave it empty;
  it's written only when something changed.
- After a graphics card reset, Elite Nexus restarts with the same options (a test run stays a test run) and doesn't
  show the support card again.
- A search, update check, download, folder picker or faction lookup whose background job fails says so and can be
  tried again, instead of spinning for good; Ask answers with an error instead of "Thinking…" for ever.
- The welcome sheet's "Share my station data" and "Receive the live market feed" take effect at once, not at the
  next start.
- **Uploads.** Reloading the journals or choosing another journal folder no longer sends the new folder's first
  events to EDDN, EDSM or Inara as the commander played before.
- Inara: a second commander's profile no longer gets the first commander's engineers, ship or ranks, and the profile
  sync no longer sends another commander's last session.
- Accounts & sync says that a beta build's EDDN messages, and Test mode's, go to EDDN's test schemas, which other
  tools ignore; EDSM's and Inara's tag says "Waiting for you" while you need to choose whose key it is.
- "EDDN quiet" no longer flashes (with its alert and voice) after the PC wakes from sleep or the network changes.
- The upload queues survive a damaged line and a file another program holds, without losing or repeating uploads.
- **Updates.** Updating by click now also installs LICENSE-ADDITIONAL-TERMS.md and NAME-POLICY.md, and Cancel stops
  a download that has stalled.
- With an update out, the full sidebar names the new version beside yours, so Settings no longer drops off the list.
  In a narrow window Settings › About puts the update buttons under the explanation; after a failed update About
  says "Try again" like the banner, and the warning stays until you try again or open the release page.
- **BGS & Powerplay › Faction.** Conflicts and Go first no longer list a conflict whose report is too old for it to
  still be running (reported by Falcon911, GitHub discussion #29, who saw 12 where the game had two): a conflict is
  fought for seven days at most, so one from a report older than that, less the days it showed as fought, is left
  out. Go first, the headline and Copy as orders say when a score is from before the last tick.
- The chart on your first days (reported by Falcon911): with a large faction just followed, the chart drew an empty
  plot over one row of dots on top of each other. While next to no change is known for the period it now draws your
  influence in each system instead, and says why change can't be drawn yet. When some changes are known, the systems
  without one are stacked under the plot so every dot shows.
- In the chart and on the Map, names no longer lie on each other, on a Go first number or on your own mark; a name
  that fits nowhere is left out and shows when you hover its dot. The chart is taller in a very wide window, its last
  axis figure is no longer cut off, and the legend explains the selected system's white ring.
- Each conflict says when its system was last reported, in yellow when that was before the last tick, and the
  Conflicts figure counts the same conflicts as the card under it.
- Systems known only from an imported factions dump no longer show the faction at 0 % (no false "about to retreat"
  or "reported 20,000 days ago"); the page says how many systems are known only by name. Stop following stops
  following its rivals too.
- No danger banner while the database opens; unknown distances show "—"; days kept can pass 30; "Counting from"
  names the time zone; a faction search says why it found nothing when no database is open.
- **Overlay and voice.** The overlay's "Next jump" no longer stays on an old target after you clear the route, log
  in again or ride a carrier's jump; "Jumping to" ends when you drop out, dock, land or near a body even if the jump
  never happened.
- VR's panel keeps what the side capsule shows over the game (the other carrier's countdown, a carrier beside
  sampling) and an approach card's pinned order; the planets worth mapping and the Rhino's hold fit too.
- A long alert puts where to go on a line of its own ("Hand in at Tarn's Port", the goal a reward is for) instead of
  cutting it off; a long pinned commodity no longer pushes the island off its window.
- The Sampling card on another body no longer measures from the first body's samples; the island doesn't open for
  things already going on when Elite Nexus starts; alerts held behind station menus for minutes are dropped; "on
  your clipboard" shows only when that system was really copied.
- The route no longer says "Neutron star" and "Neutron next" side by side; the compass's count shows its seconds
  once; a passenger's arrival time says what it is; text cut short no longer leaves a space before "…".
- Voice: lines that waited more than half a minute are skipped (critical ones never are), switching voice off stops
  speech at once, a speech engine that failed at the start is tried again, and repeated alerts aren't spoken again.
  Bodies announced earlier aren't announced again after a restart when High-value body is below 1 M Cr.
- Linux (Wayland): a monitor going away no longer freezes Elite Nexus or switches the overlay off; the overlay comes
  back by itself. Copy next system recovers after a clipboard error.
- **Surface compass.** Stopping on the ground (landed, SRV parked, on foot) no longer says "No position", so "You
  are there" completes; the glide's aim stays within 15° to 60° and says when the place lies outside them; "-12,43"
  is refused as a decimal comma rather than read as two numbers. Navigation › Surface follows the commander in the
  game; Share the plan as text keeps each place on one line.
- **Community goals.** Round trips are timed within one session; two goals at one station each get their own
  hand-ins; a goal that ended below its first tier says there's nothing to collect instead of waiting for a reward;
  a goal with no known end stops running six weeks on; a voucher warning crossed while the history loaded still
  sounds live.
- Community goals no longer say a reward waits when the game paid it by itself (reported by NetworX). Some goals'
  rewards arrive with no line in the journal, so the page says just that ("no reward line") and offers **I have it**:
  the goal then leaves the page, the voice and overlay stop calling the reward a jump away, and Ask counts it as
  done. A goal that a later reading of your goals no longer lists counts as settled (paid or lapsed; the journal
  doesn't say which), and after two weeks with no line the route to the station is no longer the main button and the alert is silent.
  The alert itself no longer says the reward "is waiting": it says your journals show no payment, and that the
  reward is at the station unless the game has paid it (Settings › Voice calls it "Community goal reward nearby").
- "Nearest full hold" is the nearest to the goal, as its table measures; pinning goods when 24 pins are already set
  says there's no room.
- **Market.** Price alerts: "Measure it against" no longer shows the previous commodity's or side's prices while the
  new ones load, so a click can't set an alert at the wrong price.
- Find commodity: a picked market's card is read again when you search again, after a jump or when you pick it
  again; a sort by Commodity from Rare Goods no longer carries over to single commodities; on Every rare good the
  filters that don't apply are greyed out, with the reason in their tooltips.
- Abnormal prices scans again after a jump or a ship swap, so its distances and ranking are from where you are and
  for the hold you fly. Find routes and Find hotspots show "Finding…" while they search instead of starting another
  scan with each click.
- With 24 pins, a pin says there's no room and that you can unpin one, instead of doing nothing.
- Market › Station: a list of markets that can't be read says so instead of spinning, and a fleet carrier you're
  docked at is listed once.
- Shopping trip and Run planner: Follow counts the first stop as a stop, with the jumps to each stop estimated from
  your jump range; goods that don't fit in a pasted list stay in the field and are named. Fleet › Where to buy no
  longer offers an unrelated station as a second stop when the first sells everything.
- **Exploration, Exobiology and Navigation.** The sampling radar no longer slows the app after you take off and fly
  round a planet with a sample in progress.
- Exploration no longer opens a body from the previous system after a jump, no longer counts the first-logged bonus
  in populated systems, counts explored systems as History does, and keeps a busy system's fleet carriers in a short
  list that scrolls.
- The fleet carrier planner plans with the space your carrier uses (services, cargo and packs) and the tritium in
  its tank. Routes sent to Navigation from the galaxy map, Fleet carrier, Community goals or a tour open on the
  Routes tab.
- Bonus hunt says when it couldn't check which planets are in populated systems. The galaxy map has no lighter strip
  above and below the galaxy.
- **Fleet, Engineering, Mining and the rest.** Fleet carrier › Cargo: a count you set right after "Start from empty"
  now shows; Covered for says "In debt" below zero and "< 1 week" under a week.
- Mining's rate an hour shows "—" for a session's first five minutes, instead of thousands of tonnes an hour; Guide
  on your ship's mark guides back to the ship.
- Plan a loadout keeps your plan when Plan changes can't read the ship, says "No figures" instead of "Too heavy"
  without thrusters, shows a big hull's scroll bar and whole bulkhead names, puts "near limit" or "over" beside a
  yellow or red power meter, and drops the previous commander's ship picks.
- Engineering: Still to find lists each material once and says when part of it is over what you can hold; engineer,
  material and suit recipe names are no longer cut while the next column has room. Where to get counts the places it
  actually found.
- HUD colours and Glare keep changes another tool made to the graphics override since the page opened; HUD colours
  warns when a theme turns hostile contacts green.
- Logbook › Every event stays quick with years of journals. Statistics books a balance change on the day it
  happened, not today.
- The sidebar fits more pages in a short window and shows an arrow when more are below. Icon buttons show their
  tooltip when disabled.
- The Copperhead is shown by its name, not as "Mediumsmuggler01" (reported by NetworX), with its medium pad. Its hull
  figures (hull value, Plan a loadout) wait for the ship data to carry it.
- Smaller wording, plural and number fixes across the pages.

- **EDSM and Inara: with two commanders, one could upload into the other's account.** An EDSM account or Inara key
  went to the first commander Elite Nexus saw with it, for good. If that was your second commander (it played
  first after you entered the key, or, for Inara, it was the last one played when the app started, even with the
  game closed), its events went to your main account, and your main commander was refused after that. Now Elite
  Nexus knows whose account it is only from a name: the EDSM commander name, or the commander Inara names for the
  key. When neither is one of your commanders, Accounts & sync asks which commander the account is for, and nothing
  goes to that service until you answer. The EDSM and Inara cards say which commander a key uploads for, with
  **Change** and **Reset**; events that wait for the answer are kept for 7 days. While nobody knows whose an Inara
  key is, the key check names no commander; a wrong or revoked key still shows Inara's own words, not the question.
  Two commanders of one name are told apart by when each last played and in which ship. Players with one commander
  see no change, unless an older version bound a key to a commander their journals no longer hold, or to their name
  before a rename in game: then the card asks once. A name only your oldest journals hold (from before Frontier IDs,
  such as the name you had before a rename) doesn't count as a second commander. If your EDSM name isn't your
  in-game name and you have two commanders, uploads to EDSM wait for that one click, even where they went to the
  right account before.
- **Two copies of the game at once could mix their shared files into uploads.** With two accounts running on one PC,
  each game writes its own journal but both overwrite `Cargo.json`, `ShipLocker.json`, `Market.json`, `Status.json`
  and the like. Elite Nexus follows the game started last; while the other is still writing its journal, nothing is
  uploaded from those files (EDSM gets cargo as the journal states it, EDDN no market, outfitting or shipyard), and
  `Status.json` changes nothing uploads depend on. Accounts & sync says so while it lasts. A later journal part that
  doesn't follow its own `Continued` line is treated as a new session, never as the previous file's commander.
- **Long lists scroll smoothly again** (reported by NetworX on the Frontier Forums). Logbook › Activity and
  Exobiology's unsold samples lay out only the rows in view, as Activity did before 0.9.0: every frame laid out all of
  them, up to 300 lines in the Activity and a thousand samples after a long expedition.
- **The window opens at once, however big the market database** (reported by Winblows on the Frontier Forums). The
  database opens in the background: with a 6.4 GB one on a cold disk the window drew nothing for 27 seconds in one
  test (122 seconds in another), and now draws in about a second. Until the database is open, the pages that need it
  say it's still starting.
- **Market › Station: Demand no longer hides** (NetworX on the Frontier Forums). A market now shows only the columns
  its goods fill: no empty Buy and Stock under Sell here or at a carrier that only buys, no empty Avg where no good
  has a galactic average. As a market narrows, long commodity names end in "…" before a column goes, and Demand,
  then Stock, stay longer than Avg. In a small window with the list of markets open, the filters above the markets
  take another row instead of pushing them past the window's edge, where Demand was cut off.
- **Market › Station** no longer sorts and filters every open market again on each frame: it does so when the
  prices, the filters or the sort change, which keeps scrolling smooth with several markets open.

- **A long search held up the others**: while Abnormal prices scanned the galaxy, a market report from the live feed
  made every other search, and the feed itself, wait until the scan was done (half a second with the database in
  memory, several seconds straight after a start). Searches and the feed no longer wait for each other.

- **Overlay: a fleet carrier's planned route on the ship's jump island**: a route planned on Navigation for your
  carrier fed the ship's jump island its next system, jumps left and where the route ends, and the trade island its
  "Then" stop. Only a route planned for your ship does now.
- **Scan alerts ignored High-value body**: Settings › Exploration › High-value body says bodies worth at least it are
  announced, but the scan alert counted from a fixed 1 M Cr, and so did Exploration's and the Dashboard's "High value"
  tag. Alert and tag now both use the setting (bold values already did). With the setting under 1 M Cr, bodies worth
  more than it are now announced: class II gas giants, metal-rich bodies and plain high metal content worlds, as a
  banner, in the alert history and on the overlay, not only spoken. With it over 1 M Cr, bodies worth between 1 M and
  the setting no longer are (an Earth-like world is still announced for its kind). At the default 1 M Cr nothing
  changes. A low setting speaks a lot in a busy system: Settings › Voice › Speak these › "Bodies over High-value
  body" switches that off. A hand-edited setting outside 0.1 to 10 M Cr is read as the nearest end.
- **A body was announced again on every scan of it**: the game writes a body's scan more than once (a nav beacon's,
  the scan after mapping, the FSS's after the discovery scan's), and each spoke again. A body is now announced once,
  and again only when something new makes it notable: its kind becomes known, or it reaches High-value body.
- **BGS & Powerplay: the merits chart's tooltip no longer grows as the pointer moves** (GitHub issue #4, reported by
  nhok0169): it no longer happens since the chart was redrawn in 0.9.0-beta.1; a test now holds each tooltip to its
  words.
- **Market › Station: a long station kind hid how old its prices are** (GitHub issue #4, reported by nhok0169): the
  line under a market's name now shortens the kind and keeps the age whole, "Last market you opened" keeps its time
  whole the same way, and a name or line cut short shows whole on hover.
- **History from before December 2018 was missing** (GitHub pull request #33 by CallumCarmicheal): journals written
  before Elite Dangerous 3.3 name the commander without a Frontier ID, so Elite Nexus kept what they hold as a second
  commander that never showed, and Statistics, the Logbook and the ledger began in December 2018. When later journals
  give that exact name one Frontier ID, the older journals now count for that commander. A name with no ID, or with
  more than one, stays apart as before. The journals themselves are never changed, and none of it is uploaded.
- **Exploration: scans that name no system** (found while checking the fix above): older journals write a scan, a
  discovery scan or a mapping without the system it belongs to. Those were filed together as one nameless system,
  and its data stayed "unsold" for good. Each now goes to the system you were in when you made it. Scans older
  still, from journals that give bodies no number, can't be told apart and are left out of Exploration.
- **Systems from your oldest journals counted as one** (found the same way): the game's early journals name a system
  without its address, so all of them shared one place among your visited systems: one dot on the galaxy map and one
  system in "Systems visited" and in Statistics › Activity. They're now kept apart by name, a system you came back
  to later counts once, and the stations of those journals count by name in a period's figures too.
- **Inara: a valid key rejected with commander identity protection on** (GitHub pull request #34 by
  CallumCarmicheal): asked on its own who the key belongs to, Elite Nexus left out the commander's name and Frontier
  ID, which Inara wants from accounts with that protection. The check now carries them, from your journals, and waits
  until they are known; the Inara section says so while it waits. **Check again** retries a rejected check too,
  within Inara's request spacing and rate limit.
- **"Jumping to" that stayed after the jump** (GitHub issue #35, reported by zykzv8bmpz-blip): the overlay could keep
  saying "Jumping to" through supercruise and up to docking, and the Dashboard "In hyperspace", until the next jump
  ended, or for good when you fly within one system. Elite Nexus took the jump flag in the game's status file for a
  hyperspace jump, and only an arrival in a system ended it; the reporter saw it on entering supercruise without
  having jumped at all. Whether you are in hyperspace now comes from the journal alone: from the start of a
  hyperspace jump to the arrival. Entering supercruise is never shown as a jump.
- **Dashboard › Ship in an Apex taxi or a Frontline dropship** (reported by NetworX on the Frontier Forums): it
  showed your own ship's name with the taxi's fuel, as the game writes the ride's tank, hold and hull while you're
  aboard. Your own ship now keeps its fuel, cargo and hull as you left them, the card says you're aboard a taxi, a
  dropship or another commander's ship (and where your ship is, when your journal says), the overlay leaves out the
  fuel then, and the ride's tank sets off no fuel-low or "next star is not scoopable" alert. Crewing another
  commander's ship counts from joining their crew to leaving it; hosting a crew in your own ship changes nothing.
  Killed aboard a ride, the activity feed and the alert say "Died aboard an Apex taxi" (and so on), not "Ship
  destroyed", and your ship's hold stays as it was.
- **"Name:#index=1" for Operations' ships** (reported by NetworX on the Frontier Forums): the Frontline Runner, the
  Derelict Megaship and other stations the game names by a symbol showed that symbol's end in the activity feed, the
  docking log and the Dashboard. They now take the game's own name for them, and a line without one shows the
  symbol without its number; station names from the live feed (the market database, the lines of the live EDDN feed) are
  cleaned the same way. Uploads still send the name as the journal writes it.

- **Market › Station: one or two markets ran under the legend in a low window**: a single row of markets kept the
  height of five goods rows even when the window couldn't give it, so a market ran past the bottom with its rows under
  the freshness legend (one market in a 1000 × 760 window under the Roomy header, for one). A single row now takes the
  height there is and its goods scroll inside the market; markets in rows of two or more keep five rows each and
  scroll as before. The markets and the Markets list also end 16 points above the legend now, as the page's other
  blocks are apart.
- **Market's lists ran 11 points past the cards above them**: on Find commodity, Abnormal prices, Run planner,
  Trade routes, Services, Mining hotspots, Sell my cargo and Price alerts, a list's card ended to the right of the
  header and the filters. It now ends with them.
- **Logbook and the Galaxy map ran 12 points past the header**: their cards and the map now end where the header bar
  and every other page's cards end.
- **Elite Nexus could open as a tiny window in the screen's corner**: closed while minimised, it saved a window with
  no size, and every start after that opened it 64 points square until it was dragged bigger. A minimised window now
  keeps the size and place it had before, and a copy that saved the tiny one opens at the usual size.
- **The same gap between cards on every page**: cards, the filters and the line under them, banners, rows of tabs and
  choices are now 16 points apart everywhere. Some pages had 24 between their cards (Dashboard, Exploration › Current
  system, Exobiology › This system, HUD colours, Mining › Where to mine, Missions, Fleet carrier, Combat, Bindings,
  Logbook, Engineering, Market › Database and Station), and the line under a page's filters sat 8 to 20 points under
  them depending on the page. A closed explanation no longer leaves a double gap where it was, and Navigation's and
  Exobiology › Find planets' choice cards sit 16 apart too.
- **Cards past the header's right edge**: Accounts & sync's cards stopped 12 points short of it; in a narrow window
  Fleet › Plan a loadout's Defence, Power & heat and Compare cards and HUD colours' Adjust card ran past it. They all
  end with the header bar now.
- **Fleet › Plan a loadout: an open slot ran under the right column in a narrow window**: with a module's list open
  and engineering planned for it, the slots card was laid out about 86 points wider than its column (in a 1000 × 760
  window), so the roll's values beside Its figures, the modules' prices and Where to buy it went under the right
  column. In a narrow column the roll's value now goes under its field, a slot's chips go under the module's name,
  Rolled moves down with its field, and a module's figures wrap instead of being cut. A wide window looks as before.

- **The window grew and closed when moved between screens** (Windows 11): dragged between monitors set to different
  display scales, the window could get bigger with every move until Elite Nexus closed. It now takes the size and
  place Windows suggests. Older Windows versions keep the old behaviour.
- **Exobiology › This system with many samples** (reported by WadRail in GitHub discussion #21): a long list of unsold
  samples made the Unsold Vista Genomics data card so tall that the biological signals were several screens down, and
  a body with many genera had its genus and species chips cut off at the edge of the table. The list now scrolls
  inside its card, and the chips wrap onto more lines, each row as tall as they need.
- **Fleet › Plan a loadout: the list of modules a slot opens was tiny** (reported by MightyHalfGinger in GitHub issue
  #30): it took its height from the room left in the window, so a slot near the bottom, or any slot in a small window,
  opened a list only a module or two tall. The list now keeps its height and may reach past the bottom of the window;
  the planner scrolls to it.
- **Galaxy map**: the distance to what you pick is the real one; it was measured across the flat map, leaving out how
  far above or below the galactic plane it is. Shinrarta Dezhra was drawn in the wrong place, and a second landmark for
  Colonia, under its old name, is gone.
- **Cards ran under the scroll bar**: on a page that scrolls, the bar sat on top of the cards' right edge. Pages now
  keep a gutter for it.
- **Scrolling past a tall table jumped** (Engineering › Synthesis, Suits & weapons): once a table with rows of
  different heights had scrolled out of view above, it lost its height for a frame, and the page leapt. It now keeps
  it.
- **Bindings' table scrolled in a small window of its own**: the page now scrolls it, so the whole window shows rows.

## [0.8.2] - 2026-11-25

Elite Nexus now says when a new version is out and installs it with a click, and sold exobiology data no longer stays
on the unsold list. On Windows it draws with DirectX 12 now, and starts again by itself if the graphics card resets.
The other fixes are mostly for games that run in a language other than English.

### Added
- **Updates** (asked for by Alvarrune on the Frontier Forums, and by many of you): Elite Nexus now tells you when a new version is out. A minute after it
  starts and every 12 hours, it asks GitHub which version is the newest, a download that sends nothing about you
  (Settings › About › **Check for updates** switches it off, **Check now** asks once). A banner above every page says
  what's out, with **What's new** from the changelog. On Windows and Linux, **Update** downloads it, checks it against
  the release's signed manifest, and puts it in place when you close Elite Nexus, so nothing stops while you play, or
  at once with **Restart now**. Your settings and data stay as they are, and the next start says what's new. A copy
  that can't replace itself (on a Mac, in a folder it can't write to such as Program Files, run from inside the zip)
  says why and offers the release page. This is the first version that knows about updates: earlier ones have to be
  updated by hand this once.

### Fixed
- **Crashes after the graphics card resets** (reported by yqol in GitHub issue #22): when Windows or the graphics
  driver reset the card (after sleep, a driver update, or the card stopping under load), Elite Nexus closed with
  "Failed to create staging buffer" in crash.log. The window can't draw on a reset card, a limit of the UI library it's
  built with, but on Windows it now draws with DirectX 12 where the computer has it, where this hasn't been reported,
  instead of Vulkan. If the card is lost anyway, Elite Nexus starts again by itself and says why (at most once a
  minute), and nexus.log names the graphics card and driver it draws with.
- **Exobiology › Unsold Vista Genomics data** (found while looking into GitHub issue #20): samples you had sold could
  stay on the list, and in the estimated payout, when the sale named a species differently from the scan (the names
  are in the game's language). A sale now takes each sample off by the species' codex id, which is the same in every
  language. Samples left behind by earlier sales come off the next time Elite Nexus starts, since the list is rebuilt
  from your journals.
- **Exobiology › Unsold Vista Genomics data: Clear list** (reported by WadRail in GitHub issue #20): the game sometimes
  logs a sale at Vista Genomics without listing the samples it sold (81 samples sold in four pages: three of the four
  sales listed none). Those samples stayed on the list, and in the estimated payout, for good: no journal says which
  they were. The card now says when the game logged such a sale, and **Clear list** (it asks first) empties the list
  once Vista Genomics has nothing left to sell. It changes only this list in Elite Nexus, nothing in the game or its
  journals, and the list stays cleared when Elite Nexus starts again; samples you analyse afterwards are listed as
  usual. The activity feed now says such a sale came without its samples, instead of "Sold exobiology data: 0 Cr".
- **Exobiology › Unsold Vista Genomics data** on a long trip (reported by nEo-1664 in GitHub issue #24): the list grew
  with every sample and pushed the rest of the page further and further down. From about eight samples on it now scrolls
  inside its card, newest first, so the biological signals under it stay where they are.
- **Exobiology › Sampling** in a game that names species in another language: a sample's value (and with it the
  estimated payout) and its colony range are now found by the species' codex id. Before, they were looked up by the
  English name, so another language left the value at 0 and the sampling radar without its colony-range circle.
- **Predicted species after a DSS scan** in a game that names genera in another language (Exobiology, Exploration,
  Ask): the predictions take each genus the scan found by its codex id, so they name the likely species and their
  values as they do in English. Before, every genus came out as "(unknown species)" worth nothing, and the body's
  expected value with it. In English, the Exobiology page now also shows its guess for Brain Trees and the other
  genera the game names in the plural.
- **Fleet carrier › Market orders** (found while looking into GitHub issue #20): an order you had cancelled could stay
  on the list for good when the game logged the cancel without the commodity's name in its own language, or after you
  had switched the game to another language. Orders now go by the game's own symbol for the commodity, which is the
  same in every language, so a cancel always takes its order off. Orders left behind come off the next time Elite
  Nexus starts, since the list is rebuilt from your journals. An order the game logs without a translated name, such
  as tritium, now shows the commodity's English name ("Tritium") instead of the journal's "tritium". The card also
  says now that it shows orders as you set them: the journal doesn't record what other commanders buy or sell, so
  what's already filled doesn't show.
- **Mining › live session: high / med / low** in a game in another language: every asteroid you prospected counted as
  low, because the count read the material content ("High") from the text the game shows, which is in its language.
  It now reads the game's id for the content, which is the same in every language.
- **Exobiology › Unsold Vista Genomics data**: a sale of only some of your samples of one species could take the wrong
  one off the list, one without the first-logged bonus instead of one with it (or the other way round), so the
  estimated payout was off by that bonus. A sale now takes off a sample whose expected bonus agrees with what the sale
  paid.
- **Ask: "where did I mine …?"** in a game in another language: asked for a commodity by its English name, the
  assistant found none of your Rhino mining sites, because the refinery names what it made in the game's language. It
  now also matches the commodity by the game's id for it, which is the same in every language.
- **Combat › your current system** in a game in another language: conflict zones lost their intensity, resource
  extraction sites their grade, and a compromised nav beacon showed as a plain nav beacon, because the page read the
  signal names the game shows, which are in its language. It now reads each signal's id, which is the same in every
  language.
- **Predicted species in a system where you logged a codex entry** in a game that names regions in another language
  (Exobiology, Exploration, Ask): the codex entry tells the system's galactic region, which rules some species in or
  out. The predictions now take the region by its codex id, the same in every language. Before, a region named in
  another language wasn't recognised, so species that grow only in other regions stayed among the likely ones, and
  thinned out the predictions, their expected values and the alerts. The Codex tab still names the region in your
  game's language.
- **Exploration and Dashboard: the Guardian/Thargoid signals tag** in a game that names signals in another language:
  a body with Guardian or Thargoid signals is now tagged by the signal's journal id, the same in every language.
  Before, the tag looked for the English word in the signal's name, so in a language that calls them something else
  it never showed. The body still lists its signals as your game names them.
- **Exploration › Unsold data and History** after you come back to a system you sold: mapping one planet there, or
  probing a ring, put the whole system back among the unsold data, bodies already sold included, and into the
  "Unsold data lost" figure when the ship was destroyed; its history went from Sold to Unsold, then to Lost or Not
  sellable. Universal Cartographics buys data by the body, and now only what you scanned or mapped since the sale
  counts as unsold. A planet mapped after you sold its scan counts at its full mapped value (what Universal
  Cartographics pays for it then isn't known); probing a ring, or mapping again a planet whose map you sold, adds
  nothing. History shows such a system as **Partly sold**, and as sold if the new data is lost with the ship. The same
  goes after a loss: a system whose data went with the ship counts only what you scanned there since, not again what
  was lost.
- **Missions › Active missions**: a mission whose objective you had completed kept showing its original deadline,
  then "expired" in red, even when the game had dropped that deadline (it pays such a mission when you hand it in,
  after that deadline too). When the game lists a completed mission with no deadline at login, it now shows no expiry;
  Progress still says "Complete — hand in". Some missions, such as on-foot ones, keep their deadline after you complete
  the objective; the game lists that at login, and the page shows it.

## [0.8.1] - 2026-11-11

A small fix: the neutron planner now plans with the Caspian's FSD Mk II.

### Fixed
- **Navigation › Neutron: Neutron boost** (asked for by vjt960 in GitHub issue #19): Normal (×4), or Overcharge (×6)
  for the Caspian's FSD Mk II, which Spansh calls Overcharge Supercharge. It follows the drive of the ship you fly
  until you change it, so a Caspian with the Mk II gets the shorter route without a click. Before, Neutron always
  planned with ×4; the exact plotter already took the boost from the loadout. Routes Ask plans with the neutron
  planner use it too.

## [0.8.0] - 2026-11-05

**This was going to be a beta.** 0.8.0-beta.1 went out earlier today. This time, though, everything was fixed and
polished the way a main version should be, so I'm releasing it as 0.8.0. That way the next big release can come
sooner.

Everything since 0.7.2: the overlay, a new Combat page, Plan a loadout, a rebuilt Statistics page, and the fixes from a
long play-test on 4 November, with ideas from GitHub and the Frontier Forums. In short:

- **Overlay** (new): a small island at the top of the game's screen. It says what's going on in a word or two and opens
  up for the moments that need you:
  - the next jump, and where the route ends;
  - arrival, approach and sampling;
  - Rhino mining and trade stops;
  - docking granted;
  - your carrier's countdown and important alerts.

  It fits what it shows, and See-through really is see-through. Alerts can also go to XSOverlay in VR.
- **Combat** (a new page): the nearest wars and civil wars, with days won, what each side stands to lose and a route
  there, and a plain guide to fighting without a bounty.
- **Fleet**:
  - **Plan a loadout** plans modules and engineering and shows jump range, speed, shields, armour, weapons, power and
    heat as you go, with saved builds and Compare.
  - **Where to buy** finds the nearest stations for one ship or module, or for a whole build.
  - Every ship shows the landing pad it needs, and a build pasted from Coriolis opens in EDSY.
- **Market**:
  - Up to eight stations side by side.
  - A **shopping trip** for several goods.
  - Trade routes for any cargo space, with stock, demand, pins and routes from where you're docked.
  - Find commodity browses every commodity from its search field.
  - Every search's settings are in view.
  - Carriers say who may dock and how long a price has stood.
  - The live feed sits in a slim bar at the bottom.
- **Statistics**: rebuilt as Career, Activity, Ships and All statistics, in plain words.
- **Engineering**:
  - Rolls at each grade, and a number of modules.
  - Merc blueprints.
  - Where to get what you're short of.
  - The whole way to each engineer, checked against every game update since August 2024.
- **Navigation and Exploration**:
  - Back to your carrier in one click, and the nearest Fleet Carrier Administration.
  - Planners that say what each one is for.
  - A system's signals by kind.
- **Mining**:
  - Rhino surface mining sites, with the number to pick in the navigation panel.
  - A surface radar with numbered deposits, rings and rig spacing.
  - Where to mine, with the odds of each material.
- **Missions**: clear the recent history, find where to get mission goods, and see why a wingmate's shared mission
  isn't counted.
- **BGS & Powerplay**: the merits you earned in each system, with bounties and every data sale counted.
- **Ask and AI agents**:
  - Ask can be stopped, and it lists what it can see and do.
  - It knows your fleet, engineering, mining sites and where to buy.
  - It plans shopping trips and searches your whole journal.
  - AI agents such as Claude Code can use Elite Nexus's read-only tools (off by default).
- **The app**:
  - An alert history behind a bell.
  - A pause for EDSM, Inara and EDAstro.
  - Follow my flight.
  - Screenshots saved as PNG.
  - A choice of speech engine and voice.
  - The Cockpit lights dimmer no longer uses F10.
  - Inara's developer mode is gone.
  - A support card at start.
- **Fixes**: more than 40, from charts that cut off their numbers and tables too wide for a narrow window to older
  journals that are now read in full.

<details>
<summary><b>Everything in full</b> (113 changes)</summary>

### Added
- **A support card at start**: each start shows a small card in the middle of the main
  window with the **GitHub Sponsors** and **Buy Me a Coffee** buttons, why support matters and what it pays for, and
  the same thanks to supporters and contributors as the release notes. It can be closed
  after a 10-second countdown, which runs only while you can see it (minimised or behind the game, it waits). Elite Nexus stays free with no ads, and nothing in it depends on support. The card
  never appears on the overlay or in VR, and never takes focus from the game; on a first start it waits until the
  welcome is done. A later version will skip it for supporters and everyone who bought a coffee.
- **Missions › Recent mission history** can be cleared (asked for by Asmodeus on the Frontier Forums): **Clear**
  hides the missions in the list, so it starts fresh with the next one you complete, fail or abandon. They're hidden
  from this list only: the game, its journals and every other page of Elite Nexus still have them (Statistics still
  counts them), and your active missions are never hidden. **Undo**, right after, takes back the last Clear, and
  **Show them again** brings back every mission you cleared. Each commander's history is cleared on its own and
  stays cleared after a restart. The list also says when it shows only the newest 40.
- **Market › Trade routes**: a **Cargo space** you set. It follows your ship's hold until you set another, so you can
  check routes for a trade ship before you board it (set its landing pad too); the one you set is remembered, and the
  ↺ beside it goes back to your ship's. Each route shows the **Stock** where you buy and the **Demand** where you
  sell, as Find commodity does (the trip profit's tooltip says how many tonnes a trip takes), and its pin puts both
  ends in the **Run planner**: buying at its start and selling at its end (a second click unpins both). Ask's trade
  routes carry the stock and demand too. Thanks to nhok0169 for the ideas.
- **Market › Shopping trip**: one trip for several goods, a mission's or a build's. Add up to eight (several at once
  with commas between), with the tonnes if you like, and it plans the shortest trip it finds that buys them all: the
  nearest seller of one, then the nearest seller of the next from there, or a shorter order when there is one, with
  a station that sells several of them as one stop. It uses Find commodity's landing pad, price age, fleet carrier
  and planetary filters, counts what's already aboard, says why a good has no seller, warns when the goods won't fit
  your hold or your credits, and **Follow this trip** sends the stops to Navigation. It plans from each good's 200
  sellers nearest you in the database, and says so. Thanks to nhok0169 for the idea.
- **Ask** plans a shopping trip too: "where do I buy 20 t of Cobalt and some Micro Controllers?" chains the stops
  from one to the next, as Market › Shopping trip does, instead of finding each good near you. Its trade routes take
  another ship's cargo space when you name one.
- **Statistics › Ships**: the period you pick, ship by ship. Everything your journals hold counts for the ship you
  were in at the time: time in the game, jumps and distance, what it earned (trade profit, bounties and bonds at the
  kill, data, mined cargo, missions), kills, deaths and what it cost (fuel, repairs, restocking, rebuys), with when you
  bought and sold it. What you do on foot beside a ship (sampling on its planet, selling at Vista Genomics) counts for it;
  time in taxis or crewing for others has a row of its own. Sort the table by any heading and click a ship for it in
  full; ships you sold keep their names. The Federal Dropship and Assault Ship are no longer mistaken
  for a taxi when you log in aboard one.
- **Combat**, a new page (under Commander) for commanders who want a fight without a bounty. **Fights near you**
  lists the nearest wars and civil wars, the fights with conflict zones: how far, active or pending, the two
  factions with the days each has won and what each stands to lose, the system's government, how old the report is,
  and a **Plot route** button. Choose how far to look and how old a report may be; elections can be shown
  too. Your current system comes first, with its wars, the combat sites your scans logged there and a warning in an
  anarchy. The list comes from the galaxy database, which now keeps each system's conflicts as the game reports them
  through EDDN and your journal, so it fills while Elite Nexus runs, and the page says how many systems it has fresh
  reports for. **How to fight legally** explains where killing isn't a crime and how to pick a side, what makes you
  wanted, and when you end up in the detention centre. Ask can answer "where's the nearest war?" from the same list.
- **Alert history** (GitHub issue #4): the bell at the far right of the toolbar lists every alert since Elite Nexus
  started, newest first, with its time and what it said, so one you missed while its banner was up can still be
  read. A number on the bell counts the alerts that came in since you last looked. It holds the last 200, while
  Elite Nexus runs.
- **Pause EDSM, Inara and EDAstro**, as you could pause EDDN: Accounts & sync has a pause switch for each service you
  share with, and the toolbar's button (now **Pause uploads**, or **Pause EDDN** and so on when you share with only
  one) pauses or resumes them all. As with EDDN, what happens while a service is paused is dropped, not sent later,
  and the page says so; when Inara resumes, your profile is brought up to date as it is then.
- **AI agents** (Settings › AI agents, off by default): Claude Code, Claude Desktop and other AI programs that speak
  MCP can use the tools Ask uses, to read only: your commander, fleet, materials, ranks and engineers, journal, the
  market database, engineering, where to mine or buy, and Spansh. Copy buttons set them up. The program the agent
  starts (`EliteNexus --mcp`) opens no window and reaches the Elite Nexus you have running over a pipe on this
  computer, never the network; it answers one call at a time, at most 30 a minute. The user guide's Data & privacy
  section lists what an agent can read.
- **Ask** says what it can see and do: **What I can see and do**, under the suggestions or behind the list icon at the
  top, lists every tool it has, from the same list its model gets, grouped by what it reads, what it asks Spansh or
  EDGalaxyData, and what it changes (route plans for Navigation), with what AI agents may read besides.
- **Ask** can be stopped: while it answers, the round button becomes **Stop**, and **New conversation**, now there
  while it works too, stops it as well. A slow model no longer leaves you waiting with no way out, and a stopped
  question changes nothing, not even a route it was planning.
- **Ask** knows more: it can list your whole fleet (where each ship is, even when you left it to ride an Apex taxi,
  when a transfer arrives, jump range, cargo, value, rebuy and the engineered modules with their blueprint, grade and
  experimental effect, from the last loadout the game reported for that ship) and tell you how far you are on every
  rank, which engineers you've unlocked, your superpower reputation, Powerplay, squadron, and whether the game is
  running or at the main menu. It also knows your engineering materials (each with its grade, storage cap and whether
  it's full), by their English names on a game client in another language too, and where to find a raw material: the
  landable bodies that hold it most, or the nearest, within a distance you name (100 ly unless you say otherwise),
  from the scans commanders shared that Spansh holds.
- **Ask** knows engineering, from the Engineering page's data: name a module and it lists the blueprints, experimental
  effects and engineers for it; name a blueprint and it works out what each grade takes against the materials you
  hold, what you're short of, the material-trader swaps that cover it (as the Blueprint planner does) and which
  engineers offer that grade, how far they are and what unlocking them takes. It starts from the grade your current
  ship's module already has of that blueprint, unless you say otherwise.
- **Ask** searches where to surface-mine with the Rhino, as Mining › Where to mine does: landable bodies with
  planetary mining locations near you (nearest first, or the most locations first) or the best system in each stretch
  of the way to a system, by class, volcanism or a material (with each body's odds of it), with what your own runs
  gave on each ground. It says where the counts and odds come from and that nothing records what a location holds.
- **Ask** finds where to buy a build, as Fleet › Where to buy does: the nearest stations that sell all of one of your
  ships' builds (the one you fly unless you name another), a pasted build, some of its modules or a hull ("where can
  I buy a 6A FSD?"), with what it costs there and how old the station's list is; or, when no station has everything,
  the stops that cover it between them. Modules in your storage and a hull you own aren't searched for.
- **BGS & Powerplay** shows the merits you earned in each system, on the system's card beside its factions'
  influence, bonds, profit and data (asked for by NetworX on the Frontier Forums). The journal doesn't say which
  system a merit award counts for, so each award is placed in the system you were in when the game awarded it. The
  page is read from your journal, so merits you earned before this version are placed too.
- **Engineering**: Merc blueprints, bought from engineers with Merc Coins, are in the blueprint planner: Extended cargo
  racks, Heavy Duty module reinforcement, Balanced and Support Focused power distributors, the Merc weapons, seeker
  racks and mining tools, Plasma Conversion for lasers and Scoop Rate Enhanced for fuel scoops. Each grade shows its
  Merc Coins per roll, and the shopping list adds them up against your balance at your last login.
- **Engineering** and **Missions**: where to get what you're short of (asked for by nhok0169 in GitHub issue #4). In
  the blueprint planner and its shopping list, the pin at the end of a material you're short of opens, under it,
  the nearest material trader of its kind, for a raw material the three landable planets within 100 ly richest in
  it (from Spansh), and for a commodity the nearest markets that sell it and rings with hotspots for it. The Missions
  page lists the goods your missions ask you to source, mine or donate, each with the same pin. Every answer says
  where it comes from (Elite Nexus's market database, or Spansh's shared scans) and what it can't know, and a button
  opens the full list on the Market page.
- **Fleet** shows the landing pad each ship needs (S, M or L), in the ship list and on its Loadout card (asked for by
  Alvarrune on the Frontier Forums).
- **Fleet › Where to buy**: paste a ship build (a SLEF export from EDSY or Coriolis, a journal Loadout or an import
  link) or pick one of your ships, and Elite Nexus finds the nearest stations that sell all of it, modules and hull:
  starports, outposts, settlements and fleet carriers with a pad your ship fits. Modules in your storage and what a
  new hull comes with (its bulkheads, and its standard modules where the build keeps them) start unticked, and
  unlocks (tech brokers, Powerplay) are marked; a hull no station
  prices in credits is flagged as possibly ARX-only. Every station shows how old its outfitting list is and what the
  build costs there, with a route button. Spansh can't tell a fixed weapon from a gimballed one, so each station's own
  list is checked for the exact modules. When no station sells everything, it suggests two stops, or the nearest
  seller of each missing piece.
- **Fleet › Plan a loadout**: plan a ship's modules and see what they come to as you change them: jump range (the
  game's own "max", with a full tank, laden, and on one tank), speed and boost, shields and armour with their
  resistances, power drawn retracted and deployed against what the power plant makes, mass, cargo and fuel, cost and
  rebuy. Start from a new hull with the modules the shipyard sells it with, one of your ships or a pasted build; each
  figure says how it changed against your ship as it is, or against the hull as a shipyard sells it. A slot lists only
  the modules the game lets you fit there: its size (life support, sensors and supercruise overcharge drives only
  their slot's own), military and named slots their kinds, fighter hangars and luxury cabins only on hulls built for
  them, no thrusters or shield generator the hull alone is too heavy for, and one fuel scoop, refinery, Guardian FSD
  booster, surface scanner or hangar of each kind per ship. **What's new** (for a new hull, **What to buy**: the hull
  at a shipyard's price, then what you change) adds up what you'd buy at list prices and takes it to Where to buy,
  which searches at once and leaves out what you have; a slot's **Where to buy it** finds one module. Plan
  engineering for a module or the bulkheads (a blueprint, the grade to reach, how far its rolls get, an experimental
  effect) and the figures follow, worked out from each grade's range as the game applies it; **Materials for the
  engineering** adds up what it takes against the materials you hold. Beside the Overview's tiles, **Defence** shows
  shields and armour against each damage type, regeneration, and how long shields take to recharge and to come back
  from broken; **Weapons** each weapon's damage a second (with reloads), damage type, draw on the weapons capacitor,
  heat, range and ammunition, how long the capacitor lasts, and how long a target's shields and hull last against
  them (a ship as a shipyard sells it, a saved build or one of yours); **Power &
  heat** the five priority groups (what switches off first), each module's group and switch, and heat; **Travel**
  jump range with the cargo and fuel you set, fuel a jump, one jump boosted by a neutron star, a white dwarf or FSD
  injection, speed by pips, boost interval and turn rates; **Compare** puts the plan beside your ship as it is, the
  hull as a shipyard sells it, a saved build or another of your ships, figure by figure. The game's pip buttons set
  the pips these use, and a **Discount** brings the prices and rebuy down. **Save** keeps a plan on this computer,
  with its planned engineering, to open, rename or delete from the start screen, where **Every hull** also lists the
  hulls to sort by price, speed, shields, armour, mass or slots. **Share** opens the plan in EDSY or Coriolis, or
  copies it as the game's Loadout or a SLEF export, with its engineering, planned engineering too. Engineering to plan
  names the engineers who offer the grade, yours first, and lists the figures it changes, where you can type a real
  module's values. The figures come from EDCD's coriolis-data: an unengineered
  Kestrel Mk II comes to the unladen mass and jump range its journal reports, and engineering on your ship counts with
  the game's own values. On a ship's Loadout card, **Plan changes** replaces Where to buy (a ship you own has nothing
  to buy), and **Copy JSON** is now **Copy build**.
- **Fleet › Where to buy: one ship or module.** Type a ship or a module ("Anaconda", "6A FSD", "gimballed
  multi-cannon"), pick it from the suggestions, and Elite Nexus finds the nearest stations that sell it, with its
  price there and how old the station's list is. A module is searched where the ship you fly can land; a hull, where
  it can. A whole build is one click away, under **A whole build**.
- **Market** › Find commodity: browse every commodity from the search field. Empty, or with its new ▾, its list shows
  the commodities you opened lately, then every commodity under its category's heading, and **Rare Goods** as one
  entry: one page lists every place selling or buying any rare good, each row naming its rare good and comparing it
  with that good's own average. Typing still finds every commodity, a rare good by its name too. Rare goods are marked
  ★ in yellow. Clicking into the field selects its text; Tab takes the highlighted entry. The retired event rares
  (Classified Experimental Equipment, Galactic Travel Guide) are left out.
- **Market**: fleet carriers say who may dock right in the lists (Find commodity, Abnormal prices, Sell my cargo,
  your pins and the Station tab's carriers): **open**, **friends**, **squadron**, **squadron, friends** or **owner
  only**, as last reported with the carrier's market, or **?** when no report has said. Until now it showed only
  after clicking a row (asked for by hangerhead in GitHub discussion #1). The owner can change it at any time, so
  it may differ when you get there.
- **Market** › Find commodity: click a fleet carrier's row and it says how long its order's price has stood, up to
  the carrier's latest report: "Price unchanged in every report from 23 Oct to the latest, 4 Nov" (with what the
  report before had), "For sale" or "Wanted at this price" from a date when the report before had none for sale or
  no buy order for it, or unchanged as far back as Elite Nexus's price history reaches. It keeps 30 days of price
  changes, from the first report of that carrier it received; neither the game nor the live feed says when an order
  was set up (asked for by hangerhead in GitHub discussion #1). The price history now also records when a commodity
  first appears on a fleet carrier's market.
- **Market** › Trade routes, while you're docked: **From this station** lists only the routes that start there, what
  to buy at this station and where to sell it within the distance you set (asked for by NetworX on the Frontier
  Forums). Open the commodity market in the game first, so Elite Nexus has the station's latest prices.
- **Mining** › Surface radar numbers the deposits (an idea from Chequers2): 1, 2, 3… on each body in the order the
  Rhino records them, kept between runs, beside each deposit on the radar, in the list under it and on the overlay's
  radar. Each deposit in the list takes a note of your own, such as how many rigs fit, so two deposits of the same
  commodity can be told apart. Deposits kept by 0.7.3-beta.1 are numbered too, oldest first.
- **Mining** › Where to mine shows the odds of each material. Pick one (Monazite, Platinum, Iridium…) and the page
  shows the grounds where it turned up, each with the share of the mining locations read there that listed it
  (Monazite: 58 % of rocky magma locations, 41 % of metallic magma ones), from a survey of 1,131 locations commanders
  read in the game up to 11 October 2026; click a ground to search it. With no class picked, the search asks Spansh
  only for the classes where it turned up, each body shows its odds and about how many of its locations would list
  it, **Best odds** sorts by that, and along a route each stop is the system likeliest to have it. **In this system**
  shows what each body's ground listed most. The page says what the odds rest on: a listing says the material is
  there to find, not how much, few locations were read on some grounds, and the game's own target panel shows what a
  location holds.
- **Mining** › Surface radar helps with rigs. Each deposit gets a ring: the ground the Rhino refined on there, where
  your rigs most likely stood. A north-up minimap beside the radar frames the deposits near you with their rings, the
  places the Rhino refined, your ship, where it landed and you. **Placing rigs** says how far apart rigs go and how
  many fit a deposit: about 75 m apart and, commanders report, up to six at once, so a round deposit takes 2 from 75 m
  across and 6 from 150 m. Frontier hasn't published these, so the page says they're what commanders report. In the
  Rhino it shows before your first deposit too.
- **Mining** › Surface mining sites: a Rhino dropped from a hovering ship, for which the game names no location, takes
  the planetary mining location you had targeted. It's read from Status.json, so only while Elite Nexus runs, and kept
  for later starts.
- **Overlay: where the route ends.** On a plotted route (the galaxy map's, or one planned on Navigation), the open
  island names the route's last system and how far it is in a straight line ("Orrere · 23.4 ly away"), under the
  next jump, and the small island adds the distance to the jumps left ("2 jumps · 23.4 ly"). It showed only the
  next jump and the jumps left.
- **Overlay: docking granted.** When a station grants you docking, the island opens with your landing pad and the
  station, as it did only when docking was denied, then keeps the pad ("Pad 36") until you dock, the permission
  runs out or you leave. The banner in Elite Nexus says it too. A denied request now says why in plain words ("too
  far away: ask again within 7.5 km") instead of the game's code ("Distance"). An alert that comes while a cockpit
  panel is open (docking is usually requested from one) now waits until the panel closes, instead of running out
  while the island is kept small.
- **Settings › Follow my flight** (off by default) changes the page as you fly: it reads what you're doing from
  the game's Status.json and switches when that changes. Flying a system opens Exploration; getting below
  **Planet view below** (150 km by default) over a
  planet, landing, or stepping outside on foot opens Exobiology when the planet has biological signals you haven't
  finished analysing (Exploration otherwise); climbing back to a tenth above it returns to Exploration, so hovering
  around that height doesn't switch back and forth; the galaxy map, a charging hyperspace jump or a finished system
  (every body found, every planet worth the high-value threshold mapped, a species analysed in every genus the
  biological signals stand for) opens Navigation, and so does arriving in a system you finished before or leaving a
  planet in one. Exploration opens on the current system and Exobiology on This
  system, whichever tab you left open there. It only ever moves between those three pages: on any other page it
  leaves you alone; docked, in an SRV or on foot inside, only opening the galaxy map changes the page, and it reacts
  only to what happens while the game runs: never to the journals read at start, nor to loading another commander.
- **Settings › Screenshots** (off by default; asked for by Alvarrune on the Frontier Forums): **Save screenshots as
  PNG** saves each screenshot you take while Elite Nexus runs (F10, or Alt+F10 at high resolution) again as a PNG,
  every pixel of the game's uncompressed BMP kept, named after the system, the nearest body and the time, such as
  `Sol (Earth) 2026-11-04 14-32-05.png`. It goes next to the BMP or into a folder you choose, never over another
  file, and **Delete the BMP afterwards** removes the BMP once its PNG is saved. Screenshots already in the folder
  stay as they are.
- **Mining** › **Where to mine** (asked for by NetworX on the Frontier forum): which bodies are worth landing on for
  Rhino surface mining. **Near you** lists landable bodies with planetary mining locations within 25 to 1,000 ly,
  nearest first or most locations first, with each body's ground (its class and its volcanism, as the game reports
  them), its number of mining locations, its distance from the star and its gravity. Narrow it to a class
  (metal-rich, high metal content, rocky, rocky ice, icy), a volcanism (none, metallic or rocky magma, silicate
  vapour geysers, water magma or geysers, carbon dioxide geysers, ammonia, methane or nitrogen magma) and a least
  number of locations; **Tour 10 systems** plans a route through the first ten systems. **Along a route** finds
  stops on the way to a destination (the end of your route, or one you type): the system with the most mining
  locations in each stretch of the trip, up to 1,000 ly from the line, then **Follow this route** puts them on the
  Navigation page. **In this system** lists the landable planets your own scans described, and **Your grounds** what
  your own Rhino runs gave on each ground. Counts come from scans commanders share through EDDN (EDMC,
  EDDiscovery…), collected by Spansh, and only scans since the Rhino update carry them; no journal or feed says what
  a mining location holds, and the page says so.
- **Speech engine and voice** (Windows, Settings › Voice and alerts): speak through Windows speech, as before, or
  through **SAPI**, Windows' classic speech engine, which also has the voices other programs install for it (IVONA,
  CereProc, …). **Voice** picks one of the engine's voices instead of always the Windows default.
- **Back to your carrier**: Navigation › Fleet carrier shows where your carrier is (the system the game last reported,
  and when) and how far that is from you, with **Route my ship here**: one click plans every jump there for your ship.
  While the carrier has a jump scheduled, **Route to** its destination is there too. The Fleet carrier page has the
  same button.
- **Fleet Carrier Administration**: Navigation › Fleet carrier lists the stations with that service nearest your
  carrier, or nearest you, from Spansh's station search, with the nearest picked: plan a route there for your ship or
  your carrier in one click, or pick another station. Without Spansh it falls back to the local database and says what
  that one knows.
- **Engineering › Blueprint planner: rolls at each grade** (GitHub issue #4; thanks to nhok0169 for this idea and the
  next two). Each grade now has its own number of rolls, shown as chips under the grade to reach.
  - Since the game's August 2024 update, every roll fills a fixed share of its grade, set by the grade and your rank
    with the engineer. The planner starts from an engineer's top rank: 1 roll at G1, 2 at G2, up to 5 at G5.
  - The pen opens all five grades to change. At a lower rank a grade takes up to 5 rolls, as commanders report, and a
    button sets the counts for the rank your journal reports with the engineer for the plan.
  - Your counts are kept for later plans.
- **Engineering › Blueprint planner: number of modules**. Plan one blueprint for several modules at once, such as four
  hull reinforcement packages. The materials, Merc Coins and experimental effects count for every module, and so do the
  wishlist, the shopping list and the trader plan. **From your ship** puts identical modules (same blueprint, same
  grade) in one row with their count, and adds them as one plan.
- **Engineering › Engineers: the whole way to each engineer**.
  - The list shows your next step with each one in plain words, from your journal, or what an unlocked one works on.
    Three dots show where you stand: heard of, invited, unlocked.
  - Click an engineer for the whole way to them, with the step you're on: who tells you about them and at what grade,
    what earns the invitation, and what they want before they work for you. The panel also says how to raise your rank,
    who they lead to and what they work on.
  - The old table showed only the last step: for Selene Jean, "Provide 10 units of Painite". The whole way is grade 3
    and a third of grade 4 with Tod 'The Blaster' McQuinn, then 500 tons of ore mined, then the 10 Painite.
- **Alerts in XSOverlay** (Settings › Overlay, off by default): the important alerts also appear as XSOverlay
  notifications in your VR headset, sent only to XSOverlay on this computer. The user guide lists the tools that
  mirror the overlay into VR (Desktop+, OVR Toolkit, XSOverlay, SteamVR's desktop view, OpenKneeboard, Meta Quest
  Link's Pin to Experience, WayVR).
- **Mining › Surface mining sites** (an idea from Chequers2): every planetary mining location the Rhino refined at, with
  its system, its body and the number the game's navigation panel shows for it (Planetary Mining Location 4), what
  came out there by commodity (by-products included), visits and the last visit. To go back, jump to the system,
  target the body and pick that location. The number is the location the game names nearest to where your ship lands
  or lifts off, read from the journal, so runs from before this version are listed too. Pick a commodity to see only
  the locations that gave it; copy the system or plot a route there; see how many mining locations your scans found
  on that body; keep a note on each. The live session and earlier ones say where they were.
- **Surface radar** on the Mining page and in the compact view, near a body you've mined: the deposits the Rhino refined
  at, your ship and where it landed last time, with distance and compass bearing, "up" the way you're facing. It
  works from orbit and in glide too. Deposit positions come from Status.json while Elite Nexus is running (the journal
  records none) and are kept between runs; rigs aren't in the journal, so they aren't shown.
- A quiet reminder when your ship lands by a mining location you worked before: what you got there and when. It's a
  banner, spoken only if the voice threshold is set to Low.
- **Ask** knows your surface mining sites ("Where did I mine Iridium?") and the basics of Rhino surface mining.

### Changed
- The compact view is now the **overlay**: one small black island at the top of the game's screen, in a window of its
  own beside the main window, instead of the whole window turning into a panel. It says what's going on in a word or
  two ("2 of 3 samples · Far enough", "Scoopable · 12 jumps left", "Carrier → Colonia 7:42"), opens up for the moments
  that need you and fades away when nothing does. Its moments: **Next jump** (opens while the FSD charges, in
  hyperspace and in the galaxy map), **Arrival** (opens when a system is worth it, and in the FSS and system map),
  **Approach** (conditions, the genera there, likely value and where to land), **Sampling** (how many samples and how
  far to walk, with a radar of your earlier samples), **Rhino mining** (the nearest deposit and which way), **Trade
  stop** (a pinned market or carrier in the system), **Docked** (the data this station buys), your carrier's countdown
  and important alerts. It's an empty capsule while a cockpit panel is open, gone in danger, and shows only while the
  game or Elite Nexus is in front. Locked, clicks go through it and it never takes the focus from the game; unlock it
  (the lock in the toolbar) to drag it, and a click then opens its page. Settings › Overlay sets where it sits, its
  size (100 to 250 %), whether it stays when idle, a **see-through** window (after a restart; off, an opaque black
  panel) and a **VR mode** for mirroring it into a headset. The user guide says what each system can do.
- **Statistics** is rebuilt in three tabs. **Career** turns the game's own statistics into plain words: time in the
  game and what you earned an hour, your wealth, the distance you jumped; where your credits came from and where they
  went, as bars of their shares; a card per activity (trade, combat, exploration, exobiology, passengers, on foot,
  engineering, fleet, carrier and more) with its rank and only the figures that aren't zero; your records, and the
  round numbers coming up on your counters. **Activity** counts what your journals hold over the period you pick:
  time in the game, money in and out by category with trade counted by its profit (and cargo you buy but don't sell,
  such as a construction's, at cost), a chart by day of jumps, light years, credits or time, a card for each thing you
  did, and arrows against the period before. An empty period says why. **All statistics** replaces the old list of the game's raw names, mostly zeros:
  every figure in plain words, grouped, searchable, with the zeros put away.
- **Market › Station** compares markets side by side: up to eight open at once, tiled to the window, each with a close
  button, and still open next time. The list on the left uses the page's whole height: a search for any station or
  carrier the database knows, the station you're docked at, your system's stations and carriers (only those with a
  market in the database, unless you ask for the rest) and the markets you opened lately; **Open all** puts your
  system's markets side by side. **Filter goods** narrows every market at once, **Buy here** and **Sell here** show one
  side, and where several open markets trade a good, the cheapest to buy and the best to sell stand out. A market you
  open in the game opens there by itself, and the open markets update as new reports arrive.
- **Market › Services** says how far it reaches: the nearest stations with the service among every station Elite
  Nexus knows, with no distance limit, so one 3,000 ly away is listed once the nearer ones are, and **Show 25 more**
  goes further (it used to stop at 25). It says how many stations the database knows and, while that's few, that the
  Spansh import searches the whole galaxy. Its settings sit in a bar: the landing pad, and whether fleet carriers (left
  out by default: they move) and planetary ports count.
- **Market › Price alerts**: a new alert is set in a bar like the other tabs' settings. Its price can still be typed,
  and − and + step it by an amount that fits its size (1,000 Cr around 48,000 Cr, 100,000 Cr around 1.5 M Cr); **Within**
  can be **Anywhere**. Under it, the commodity's galactic average and the best price in the alert's range right now,
  with its filters, each set the price in one click. Your alerts are a list with a switch and a delete button on each.
- **Engineering** › Blueprint planner is easier to read. Pick the grade to reach with plain controls, and it says at
  once what you're short of, with what you already have folded into one row. Each grade's
  recipe and the engineers who can do it are one click away, and the shopping list sits under the wishlist.
- **Engineering** › Suits & weapons and Synthesis read the same way: each recipe (a grade, a modification, a
  synthesis) is one row that says Ready or how many materials you're short of, with its price or effect, and opens
  into each ingredient against what you have, instead of a run of "3× Vanadium (0)" in coloured brackets.
- **Market**: the four lines of live-feed messages under every tab are gone, so each tab starts higher up. The feed's
  state sits in a slim bar along the bottom of the page instead: the **Live** badge, the feed's rate, what the
  database holds and, on the right, the feed's newest message. Click it for Database & feed, which lists the latest
  messages.
- **Fleet › Where to buy: a build for a ship you own is a refit of it.** Modules already fitted on your ship of that
  type count as yours, like those in your storage, and start unticked ("Fitted on your Python"). A build of one of
  your own ships says you have all of it, instead of listing every module to buy again. Ask's where to buy counts them
  the same way.
- **Fleet › Where to buy says it in plain words.** It asked for "a journal Loadout event"; it now names what to paste:
  a build exported from EDSY or Coriolis, a link from either that opens a build, or one of your ships' builds copied
  on the Ships tab. The search's settings (near which system, fleet carriers, how old a station's list may be) are
  all in view instead of behind **Options**, and changing one searches again.
- **Fleet › Where to buy offers every ship to start from.** It offered only ships whose modules the game had recorded,
  one of seventeen in a play-test. The others are listed too, greyed, saying why: the game writes a ship's modules to
  its journal only while you fly it.
- **Navigation** says what each planner is for: four cards replace the tabs. **Exact plotter** plans every jump for
  your ship and suits most trips; **Neutron** is for long trips, with only a jump range and no fuel planning; **In-game
  route** says it mirrors the galaxy map's route, and that it's empty because nothing is plotted there. The planners'
  settings are in view under them instead of behind **Options**, and the Fleet carrier planner, which had none, no
  longer offers an empty Options. **From** follows you as you jump (the carrier planner's follows the carrier) until
  you type another system.
- **Exploration** › Current system lists a system's signals by kind (stations, installations, megaships, conflict
  zones, carriers…) with counts, plain names and callsigns, in columns that use the page's width, and says where they
  come from. Signals kept from earlier visits show when they were seen, since carriers come and go. Click one to copy
  its name.
- **Exploration** › Find valuable bodies shows its settings in a bar under the search, each once: Within, Stops, Jump
  range, Bodies worth at least, Furthest from the star, and Values (if you map them, or from the scan alone). Type a
  value or step it with − and +.
- **Typed values** in search settings and price alerts read a k, M or B after the figure as thousands, millions or
  billions: a price alert set to 50k means 50,000 Cr, not 50 Cr. In a field already in millions (Bodies worth at
  least, M Cr), 500k is 0.5. A decimal comma works too (19,6).
- **Mining** › Surface radar is scaled to what's near you (deposits, your ship, where it landed): one deposit far away
  no longer squeezes the rest into the middle. On the Mining page anything further out waits on the rim, in its
  direction, with its distance, and labels stay inside the radar instead of being cut off (seen by Chequers2). The
  overlay's radar uses the same scale and keeps anything further out at its edge.
- **Overlay with See-through off: the island fits what it shows.** It was a fixed black panel of 408 × 168 points
  whatever it said, mostly empty for a word or two. It's now a window the island's own size: a small capsule for a
  word or two, larger only while it's open, and it floats a little below the top of the screen as the see-through
  island does. On Windows it has the island's rounded shape; elsewhere its corners are square. It switches size
  only when the island changes shape and draws nothing while it's still, so it costs no more than before. A place
  you dragged it to keeps the island where it was. On a PC without DirectX 12, where see-through can't work, the
  island is now its own window too (it was a black rectangle), and Settings › Overlay says why.
- **Cockpit lights: the dimmer's keys in the game are F7, F8 and F9.** F10 stepped the light kept, but F10 is also
  the game's screenshot key, so every screenshot changed the dimmer too. Now F7 steps the light kept, F8 the reach,
  and F9 still switches it on and off; none of the game's built-in control presets uses F2 to F11. A dimmer
  installed earlier keeps F9, F10 and F11 until you click Save on the Cockpit lights tab, which says so. The tab
  also checks the dimmer's keys against the game's screenshot key, which isn't among its controls.
- **Inara**: Developer mode is gone from Accounts & sync (Inara options). Elite Nexus no longer marks what it sends
  as "in development", so Inara now takes the community goals you're part of, and your progress in them, as it does
  from any approved app. A settings file that still has the switch reads as before.
- **Market › Find commodity**: the search's settings are in view, in a bar under the search field, instead of behind
  an **Options** click: how far to look, the landing pad (Any, S, M or L; it follows your ship until you pick one),
  how old prices may be, the least stock or demand, fleet carriers and planetary ports, and the order. Click a number
  to type it, or step it with − and + through round values (50, 75, 100, 150 ly…); a reset button appears once a
  filter differs from the defaults.
- **Market**: Trade routes, Mining hotspots, Abnormal prices and the Run planner set their searches in the same bar as
  Find commodity: each setting a caption over its controls, numbers to type or step with − and +, the landing pad as
  Any, S, M or L, fleet carriers as a chip. What a search is for (your ship's hold and credits, the pad it needs)
  reads in the bar beside the settings. Mining hotspots says what to do before its first search.
- **Market › Sell my cargo**: its settings sit in a bar above the lists (how far to look for buyers, how old prices may
  be, the pad your ship needs), and **Best buyer per commodity** is a table like Best single stop: the station,
  system, distance and demand in columns of their own, sortable, with the next best buyers on the price's tooltip.

### Fixed
- **Engineering › Engineers**, checked against every game update since August 2024 and current guides:
  - Bill Turner comes through Selene Jean's referral. The data, and so Ask, said every commander knows of him from
    the start.
  - On-foot engineers no longer carry hand-ins from before 2024 (15 Settlement Defence Plans and the like) into what
    Ask says. The game's current, lower requirements were already shown.
  - On-foot engineers' modifications show by name instead of the game's codes (`suit_improvedarmourrating`).
- **Ask** plans engineering with each grade's own rolls (1 at G1 up to 5 at G5, unless asked otherwise) instead of 3 at
  every grade, can plan several modules at once, and gives the whole way to an engineer, step by step, marking the steps
  done and the next one.
- **Exploration** › Current system scrolls as a whole: a long list of signals (124 in a busy system) was cut off at
  the window's edge, and the bodies table scrolled in a box of its own.
- **Inara**: switching sync on, or starting Elite Nexus during a game session, no longer sends missions you handed
  in, failed or abandoned, or ship transfers you made, earlier in that session. The profile sent then is your state
  as it is (credits, ranks, reputation, ship, cargo, materials, location), and it brought those along with it.
- **After the game crashes, Elite Nexus no longer says it's running.** A crash leaves no Shutdown in the journal, so
  the toolbar kept saying Live, the overlay and Follow my flight went on as if you were in the game, HUD & cockpit
  said the game was running and Ask told you it was, even when you started Elite Nexus the next day. Elite Nexus now
  looks for the game's program on this computer (Windows and Linux): once it has seen the game running and it's gone,
  the game has stopped, and on Windows, with the journal folder Elite Nexus finds by itself, a game that isn't running
  when you start Elite Nexus has stopped too. Otherwise a game that has written nothing since Elite Nexus started
  counts as stopped once its journal and Status.json have been quiet for 15 minutes.
- **Copy the next system** no longer copies one by itself when you pick another journal folder or log in with
  another commander: when the journals read then held more jumps than a moment before, that counted as a jump just
  made, and the next system went on your clipboard.
- **Voice (SAPI)**: a voice installed while Elite Nexus runs shows up in Settings › Voice when you open Settings or
  the list; it used to appear only after switching the speech engine. A new voice, speed or volume no longer waits
  until the line being spoken, and every alert queued before it, has been said: a new speed or volume applies at
  once, even to the line being spoken, and a new voice from the next line.
- **Overlay: See-through is see-through.** Only the island is drawn now, and the game shows all around it. On Windows
  it sat on a white rectangle the size of its whole window (GitHub issue #4). On X11 with no compositor running, where
  nothing can be see-through, the island is its own opaque window, as on a PC without DirectX 12, and Settings ›
  Overlay says why.
- **Overlay: Keep it when idle works with See-through off.** It kept nothing there: with nothing to say, the opaque
  panel hid anyway, and switching the setting on didn't bring it back. The small empty island now stays, as it does
  see-through, and so does the small island while a cockpit panel is open.
- **Market › Sell my cargo**: commodity names in **Best buyer per commodity** no longer end in "…" while half the card
  stands empty, and the "planned in … ms" note no longer hides behind the top of the card under it (it's at the end
  of the settings bar now).
- **Market › Sell my cargo** plans again when how old prices may be changes, also when it's changed on Find
  commodity, which shares the setting: the plan could have used the old age while the bar showed the new one. Its
  refresh button no longer does nothing while a plan is being made.
- **Market › Database & feed** fits a narrow window: the box for a downloaded Spansh dump kept a fixed width, so in a
  window about 1,000 pixels wide its Import file button pushed the whole right-hand column past the window's edge.
  The box now takes the width its button leaves, and Enter in it starts the import too.
- **Market › Trade routes** fits a window about 1,000 pixels wide: its columns added up to more than the window, so
  the Hop column ran past the edge. Buy at and Sell at now share the room the numbers leave.
- **Engineering** › Materials: the three cards fit the window. Long manufactured and encoded names ("Guardian
  Sentinel Wreckage Components") widened their cards, so at about 1,600 pixels wide the Encoded card ran past the
  window's edge with its counts cut off. A long name now ends in "…" and shows whole when you hover it.
- **Missions** › Recent mission history: a long mission title no longer widens the card past the window. The date,
  outcome and reward come first, and the title takes the room left, ending in "…" (whole on hover).
- **Missions** › Recent mission history: a failed or abandoned mission no longer shows a reward of "0 Cr". It says
  "no reward", or the fine it cost when the game fined you.
- **Market**: the live feed's "updates stored" counts only what the database kept. It counted every item a message
  turned into, so every body scanned anywhere, though from the feed Elite Nexus keeps only bodies with biology,
  Earth-like, water and ammonia worlds and terraformables, and every market report, even one older than the market
  it already had.
- **Ask**: the line under an answer names each source once. Two tools that use the same source (Spansh) made it read
  "Spansh · your journal · Spansh".
- **Ask** answers questions about a page of Elite Nexus from that page's part of the user guide. The guide's section on
  the pages is longer than an answer may be, so Ask was handed only its first part, and most pages' rows never reached
  it. Long sections are now cut to the lines about what was asked. A system with many planets with biology no longer
  makes "Exobiology where you are" too long either: the most valuable come first.
- **Ask**: going back to Gemini or Claude after another OpenAI-compatible service or a local model no longer sends
  your questions, and your key, to that service's address, which made Ask say "The model service rejected the API
  key". Switching provider under "Other providers and model" also clears the old provider's address and model.
- **Journals from older versions of the game are read in full.** They name a system's or a station's faction on its
  own, where newer journals give it with its state, and Elite Nexus couldn't read such lines at all: the jumps,
  arrivals and dockings in them were missing from Statistics, the Logbook and the galaxy map.
- **BGS & Powerplay counts every sale of cartographic data.** A sale in the older form those journals hold
  (`SellExplorationData`) reached Statistics but not the page's Exploration data column, nor the activity feed; it
  now counts for the faction of the station you sold it at, like any other. The page is read from your journal, so
  older sales show too.
- **BGS & Powerplay counts your bounties.** Bounty vouchers you handed in never reached the page, so its Bounties
  column stayed empty: the journal names each faction's share of a voucher differently from the bounty itself, and
  every share was read as 0. Each faction now gets its share, in the system where you hand the vouchers in. The page
  is read from your journal, so bounties you handed in before this version show too. Combat bonds and Statistics
  were counted right.
- **BGS & Powerplay: "All time" says what it counts.** It said "Counting from 01 Jan 02:00", the date computer
  clocks count from (1 January 1970) in your time zone. It now says it counts all your journals, and the date of
  your first activity in them.
- **BGS & Powerplay: a system's factions fit the window.** The table on each system's card had a column for every
  kind of activity, and in a window about 1,000 pixels wide it ran past the edge: Missions failed and Murders were
  cut off. It now has a column only for each kind of activity the system saw in the period, and where even those
  don't fit side by side, each faction lists its activity under its name.
- **Statistics and BGS & Powerplay: every chart labels its side.** The Powerplay merits chart could have "0" as its
  only label when your best day was a few hundred merits, and so could Jumps per day with up to about nine jumps a
  day: the marks went by tens, hundreds and thousands, and the ones close enough together had no room for their
  labels. The charts are now marked in round steps (1, 2, 2.5 or 5 times ten, a hundred, …), as fine as their labels
  have room for. On the Credits chart's **Log scale**, a balance that stayed between two powers of ten (2 to 5
  billion, say) had no label at all; it now gets 2 B, 3 B, 4 B and 5 B.
- **Statistics: the Credits chart's dates are your own.** Its dates stood at midnight UTC, which west of UTC (the
  Americas) is the evening before: your balance from the morning of the 3rd showed just after the mark for the 2nd.
  Each date now marks your own midnight, as on Jumps per day.
- **Statistics and BGS & Powerplay: a bar's number is no longer cut off** (GitHub issue #4, with a screenshot).
  Hovering a tall bar in Jumps per day or the Powerplay merits chart wrote its number above the bar, where the chart's
  edge cut it off (the last day's too). The day and its number now show in a tooltip by the pointer, which always
  fits, and the merits chart no longer slides away from its bars when dragged.
- **Statistics: the Credits chart's axis reads right when your balance stays put.** When your balance didn't change
  over the period, every label up its side was the same ("1.23 B" eleven times): the chart spanned a tenth of a
  credit. A flat or nearly flat balance now sits in a band of a tenth of its value above and below it, with labels
  that differ.
- **Statistics and BGS & Powerplay: per-day charts go by your own days.** Jumps per day and the Powerplay merits chart
  cut the days at midnight UTC and named each after your date when that midnight came, which west of UTC (the
  Americas) is the day before: most of a day's jumps and merits showed under the previous date, on the axis and when
  you hovered a bar. Both now count your calendar days, midnight to midnight on your clock, under the dates it shows,
  and the merits chart no longer writes the same date on every tick when your merits fit in a day or two.
- **Fleet: long module names stay in their column** (GitHub issue #4, with a screenshot). A name such as "8A Mk II
  Supercharge Optimised Frame Shift Drive (SCO)" ran over the module's value. The Module column now widens to the
  longest name when the window has room, and a name that still doesn't fit ends in "…" and shows whole when you hover
  it.
- **Fleet: engineering badges stay inside the loadout table.** In windows about 1,250 to 1,470 pixels wide, a module
  with a long blueprint and an experimental effect ("G5 Power Distributor High Frequency" and "Stripped Down") ran
  past the table's edge. The Engineering column now takes the room its badges need, and where the two don't fit side
  by side, the experimental effect goes under the blueprint. The ship list sits beside the loadout only once the
  window leaves the loadout enough room; in a narrower window the ships are a row of names above it.
- **Fleet: EDSY opens a build pasted from Coriolis.** On Where to buy, a build pasted as Coriolis's SLEF export opened
  in EDSY as "Import failed: Unrecognized JSON format / No builds found": Coriolis leaves out the field that marks a
  ship's build (`"event":"Loadout"`), and EDSY looks for it. The EDSY and Coriolis buttons now always send the build
  marked as one, on Where to buy and on the Ships tab alike.
- **Fleet › Where to buy lists every module of a Type-11 Prospector, Panther Clipper Mk II or Anaconda Mk II.**
  Modules in slots that take only one kind of module (the Type-11's mining hardpoints, limpet controller and hangar
  slots, the cargo slots of the Panther Clipper Mk II and Anaconda Mk II) were left off the shopping list as if they
  came with the ship, and Ask didn't see them in a ship's loadout either. They're listed now, under Hardpoints and
  Optional internals, and the Ships tab names those slots ("Large mining hardpoint 1", "Limpet slot 1").
- **Fleet: a ship's name and its buttons no longer overlap.** In a narrow window the Loadout card ran a long ship
  name under its Where to buy, Copy JSON, EDSY and Coriolis buttons. Where the two don't fit side by side, the
  buttons now sit under the name.
- **Fleet: engineering badges use the game's names.** A blueprint showed as the journal writes it, "G5 FSD Long
  Range" or "G5 Power Distributor High Frequency", where the game, the Engineering page and Ask say "G5 Increased FSD
  Range" and "G5 Charge Enhanced". An experimental effect the journal gives only as a code (special_fsd_heavy) now
  shows its name too (Mass Manager), on the Fleet page and in Ask.
- **Missions and Statistics say why a wingmate's shared mission isn't counted** (GitHub issue #4). Your own missions,
  wing missions included, are counted as always. When a wingmate hands in a mission they shared with you, though, the
  game writes nothing about it in your journal, reward included, so there is nothing for Elite Nexus to count. The
  Missions page and Statistics › Income and spending now say so; the credits still show in your balance.
- **Missions: the Active missions table fits the window.** Below about 1,450 pixels wide it was wider than the window:
  Expires and Progress were cut off, and the cards under it ran past the window's edge too. Its columns now fit any
  window size, and a mission, faction or destination too long for its column ends in "…" and shows whole when you
  hover it.
- **Ask can look back through your whole journal** (GitHub issue #4). Its journal search returned only the newest 15
  matching lines (40 at most, fewer when they were long), so a question about last week's jumps saw only the last day
  or two, and nothing said so. It can now search a period you name ("where did I go from 22 to 29 October?") and page
  back through it, says when it left older matches out and from which day your journal folder starts, and gives times
  in your local time.
- **Mining** › Surface mining sites: a Rhino run in which you sent your ship away (or called it back) is credited to
  the mining location your landing named. When the ship lifted off or landed by itself without naming a location,
  Elite Nexus took that for a landing far from every location and listed the run as "location not named". The list
  is read from the journal, so earlier runs move to their location too. The game names a location only when the ship
  touches down or lifts off within 50 km of one, so a Rhino dropped from a hovering ship gets no number from the
  journal (it takes your target instead, see Added). An unnamed site now says so: target the location, or touch down
  by it, before you deploy. A drop after you lifted off is no longer credited to the location you left. A body you
  mined where the game named no location no longer says "you've worked 0": it says "at least 1". Reported by
  Chequers2.
- **Navigation**: once every stop of a planned route was reached, the page kept showing "Route complete" and hid the
  route plotted in the game afterwards (so did "Copy the next system", the auto-copy after a jump and the overlay's
  next jump). The game's route now takes over, under the finished tour's summary.
- The **Anaconda Mk II** is known by name, with its bulkheads, and as a large ship: until now the Fleet page showed
  its raw game name and market searches offered it stations with only small and medium pads.
- **Fleet: the ship you fly is where you left it, not where you are.** Once you stepped out of it and took an Apex
  taxi or a dropship, or crewed another commander's ship, the Ships list put your ship wherever you went. It now
  shows where you left it (on your own or your squadron's fleet carrier, wherever the carrier has jumped since). A
  ship you transferred showed "In transit" until the game next listed your stored ships; it now arrives when its
  transfer time is up.
- **Dashboard: no stale rank progress after a promotion.** The game reports your progress towards each rank when you
  log in. Promoted during a session, the Commander card paired your new rank with the progress you had made towards it,
  a bar near full. That rank's bar now stays empty until the game reports it again at your next login, and says so
  when you hover it.

</details>

## [0.7.2] - 2026-10-24

A hotfix: Exobiology no longer promises the first-logged bonus (×5) for species that won't get it.

### Fixed
- **Exobiology** no longer promises the first-logged bonus (×5) for nearly every species you analyse. It used to
  trust the game's `WasLogged: false` alone, which doesn't mean the bonus is coming: across one commander's sales it
  was false for 67 species and the bonus came for 2, never in a populated system. The bonus now counts only in an
  uninhabited system, on a body nobody had set foot on when you first scanned it, for a species not marked as logged,
  as the user guide always said. A species nobody sold on an already-visited body can still pay it; that shows up as
  a good surprise at Vista Genomics rather than a promise the sale breaks. Thanks to Nillecram for the analysis and
  the fix.

## [0.7.1] - 2026-10-24

A small fix: the BGS & Powerplay page now remembers your tick hour.

### Fixed
- **BGS & Powerplay** remembers the tick hour you set and the period you picked; the tick hour used to go back to
  13:00 UTC at every start. Thanks to NetworX on the Frontier Forums for the report.

## [0.7.0] - 2026-10-23

Elite Nexus for Mac, and fixes for what commanders reported after 0.6.0: a settings file that can't be read no
longer costs you your settings, the journal folder can be set right where a journal problem is shown, the in-game
route counts down again, the window no longer freezes with the live market feed on, and a crash log says what went
wrong if it ever closes unexpectedly. Thanks to leodesca01 for the Mac port, and to everyone who reported these on
the Frontier Forums and GitHub.

### Added
- **macOS**: a native `Elite Nexus.app` (Metal rendering, its own icon). Each release now has an Apple Silicon zip:
  unzip it and drag the app to Applications. It isn't notarized, so macOS asks you to allow it once (System Settings ›
  Privacy & Security › Open Anyway). On an Intel Mac, `tools/macos/build-app.sh --install` builds it from the source
  and puts it in Applications. Thanks to leodesca01 for the port. The game runs under NotProton
  (Steam Play for the macOS Steam client), CrossOver or Whisky; Elite Nexus finds its journals in the game's prefix
  in every Steam library (NotProton keeps Proton's `compatdata` layout), then in CrossOver's bottles and `~/.wine`,
  and in Whisky's bottles only when none of those has one (macOS asks before an app looks into Whisky's container).
  Data lives in `~/Library/Application Support/EliteNexus`, never inside the app. Voice alerts use the system's
  `say`. API keys aren't encrypted on macOS (no DPAPI), and the app says so. Cockpit lights under CrossOver is
  untested; the tab names the Steam launch option it may need.
- **Crash log** (after a Frontier Forums report of the window vanishing). A crash is written to `crash.log` in the data
  folder, with where it happened, and the next start says Elite Nexus didn't close normally and where to look. Nothing
  is sent anywhere. Settings › About › Data folder has an **Open** button. A journal entry Elite Nexus can't handle is
  now skipped and listed under Settings › Journal, instead of silently stopping it from following the game.
- Started from inside its zip file, Elite Nexus says so: Windows unpacks it to a new temporary folder each time, so
  settings and the market database didn't last.

### Changed
- The Linux notes (README, user guide, website) say what has been confirmed with the game under Proton so far, and
  link GitHub issue #3, where Linux reports are collected.
- A cockpit-light dimmer still installed by Elite Nexus 0.3.0 (whose patterns crash the game near the newer fleet
  carriers) is pointed out by a notice at start, with a button to Cockpit lights, instead of only on that tab
  (a Frontier Forums report of the game crashing at launch came from such an install).

### Fixed
- **A settings file that can't be read no longer costs you your settings** (a Frontier Forums report). When
  `settings.json` couldn't be read (typically after editing a folder into it by hand with single backslashes, which
  JSON doesn't allow), Elite Nexus started with the default settings and saved them over the file within half a
  minute: API keys, the journal folder and everything else were gone, without a word. Now the file is kept as it was
  (`settings-unreadable-<date>.json` in the data folder), every setting that still reads is kept (from a file that
  isn't JSON at all, the EDSM and Inara keys, and the Ask key with the service it belongs to; uploads stay off until
  you switch them on again), and a banner
  above every page says what happened and how JSON writes a folder. A file that can't be opened at all isn't saved
  over until the next start.
- **A journal folder that can't be read no longer locks you out of Settings** (a Frontier Forums report: a laptop
  reading the main PC's journals over the network). When the journal folder couldn't be read, or held no commander,
  every page showed only the problem, Settings included, so the folder couldn't be changed. Now the journal folder
  setting (with Browse…) is right under the problem on every page, Settings opens as usual, and the message says
  plainly that the folder doesn't exist on this PC and what to do when the game runs on another PC.
- **Navigation's in-game route counts down again** (a Frontier Forums report). After the first jump, the system the
  route was plotted from came back as the next stop: the remaining distance grew instead of shrinking, distances were
  measured from that system, and "copy the next system" copied it after every jump. Arriving on the route now leaves
  every system up to there behind, and the Dashboard's jump count no longer counts the system you plotted from.
- **The window no longer freezes for a second or two with the live market feed on** (GitHub issue #4). While the
  Market page was open, the database counters it shows were counted on the window's own thread every two seconds, and
  one of them, the price history, grows with every live price change: after a few weeks, counting it froze the
  window. The counters are now counted in the background every ten seconds, and the price history count is kept as
  prices are stored. A frame that still takes over a quarter of a second is noted in `nexus.log` with its page.
- **Market › Services shows results as soon as it opens** (GitHub issue #4). It searched only when a service was
  clicked, so the first visit showed nothing, and the list stayed where you were when you clicked. It now searches when
  it opens, when you pick a service or pad, and after every jump, and says so when no known station has the service.
  It has its own landing pad filter; before, it quietly used the pad picked on other Market tabs.
- **Linux: Test voice says why it's silent** (GitHub issue #3, Nobara on Wayland). When speech-dispatcher's
  `spd-say` was missing or failed, alerts stayed silent and nothing said so. Settings now shows, under Test voice,
  which program spoke, that none is installed, or what the program said when it failed (speech-dispatcher also needs
  an output module, such as `speech-dispatcher-espeak-ng` on Fedora and Nobara). Without `spd-say`, Elite Nexus uses
  `espeak-ng` or `espeak`, and a speech program that hangs no longer holds up the alerts after it.
- **Engineering › Synthesis: the Basic grade of every recipe no longer draws over itself** (GitHub issue #4, with a
  screenshot). Basic grades have no effect text, and the empty line sent the materials back over the recipe's name.

## [0.6.0] - 2026-10-18

A live jump timer for your fleet carrier and your squadron's, colonisation that keeps other commanders' depots
apart from yours, journal and game folders you can type or pick, and a Sponsor link. If you tried
0.6.0-beta.1, this is the same plus the Sponsor link.

**Linux:** the Linux build is built and tested on Ubuntu, but nobody has tried it yet with Elite Dangerous itself
running under Proton or Wine. If you play on Linux, please say what works and what doesn't in a GitHub issue.

### Added
- **Fleet carrier jump timer** (asked for on the Frontier Forums): a live countdown to your carrier's scheduled jump
  (time left, destination, departure time, until when you can cancel, when the pre-flight lockdown starts), then the
  cooldown until it can jump again. It's on the Fleet carrier page, next to the Navigation › Fleet carrier planner and
  on the Dashboard. With a carrier route active, Navigation also shows the next leg and an estimate of the time to the
  destination, and the route ticks off its stops as the carrier arrives, wherever you are. The departure time comes
  from the journal; the 5-minute cooldown is Frontier's figure, and the timer's tooltip says where each number comes
  from and what it can't know.
- **Game folder setting** (Settings › Game, and **Choose the game folder…** on HUD colours, Cockpit lights and
  Bindings when the game isn't found): the folder holding the game, its Steam, Frontier or Epic folder, or its
  `Products` folder. HUD & cockpit and Bindings' built-in presets use it.
- **Sponsor link**: Settings › About, the README and the website link the developer's GitHub Sponsors page. Elite
  Nexus stays free with no ads; sponsoring is optional.

### Changed
- Cockpit lights says up front that the game gets every press of F9, F10 and F11 too, so a key your controls use on
  its own does both.

### Fixed
- **Squadron carriers and decommissioned carriers** (reported on Reddit): a commander who had decommissioned their
  own carrier and now uses their squadron's saw the old carrier marked "DECOMMISSIONING" forever, and never the
  squadron carrier, even as its owner. Elite Nexus now reads decommissions from the journal: a carrier is shown as
  decommissioning with its scrap date and refund, and as gone once that date has passed. The squadron carrier is
  tracked on its own (stats, position, jump timer, orders, jumps) and shown on the Fleet carrier page (a switch picks
  which carrier when you have both), on the Dashboard, on the Galaxy map and in Navigation's fleet carrier planner,
  which plans with the picked carrier's tritium and cargo and Spansh's squadron carrier mass. The journal records only
  the jumps and orders you make yourself, and the pages say so for squadron carriers. Credits you give a squadron
  carrier now count as spending (they're the squadron's), unlike transfers to your own carrier.
- The Windows download's checksum file (`….zip.sha256`) ends its line the Unix way, so `sha256sum -c` checks it on
  Linux too; it used to report the file as unreadable although the checksum matched.
- **Colonisation: a depot you only docked at no longer becomes your construction for good** (a Frontier Forums
  report: someone else's colonisation ship at 0 %, in a system the commander never claimed). A depot is now placed
  only by the station you're docked at with its market ID, never by wherever you happen to be. Your constructions
  (in a system you claimed, or that you delivered to) come first; depots you only docked at are kept apart, closed
  by default. A depot not updated for four weeks is marked out of date (the game updates one only while you're
  docked there), and the eye button hides any depot (Hidden, at the bottom of the page, brings it back).
- Station names such as `$EXT_PANEL_ColonisationShip; Hind's Pride` show as "Hind's Pride" in the situation line,
  the activity feed and the Colonisation page.
- **Settings › Journal › Custom journal folder can be typed in again.** Spaces vanished as you typed, so only a
  pasted folder worked (every journal folder has spaces: "Saved Games"). The text now stays as typed and is read when
  you press Enter or leave the field; quotes from Explorer's "Copy as path" are removed. A **Browse…** button picks
  the folder. Elite Nexus then looks for journals in it and reads them at once (using the game's folder inside if
  you picked one above it); a folder without journals is saved, and the page says the old folder stays in use until
  Reload journals. Network folders (`\PC\…`) work as before.
- **HUD colours, Cockpit lights and Bindings find the game when Steam is installed on another drive.** Elite Nexus
  read Steam's library list only from Program Files; it now also asks the registry where Steam is, and looks at
  Windows' list of installed programs (Steam's and the Frontier launcher's entries for the game). Steam's pre-2021
  library list is read too.
- **Bindings says when it isn't showing the bindings your game uses.** When a preset the game uses couldn't be read
  (typically a built-in preset such as KeyboardMouseOnly while the game's folder wasn't found), the page quietly
  showed another preset, which looked as if your bindings had changed. A warning now names the presets the game
  uses, why one couldn't be read and which preset is shown instead. The page also says that Elite Nexus never changes
  your bindings. Cockpit lights' check of F9, F10 and F11 against your controls uses only the presets the game uses,
  and says when it can't read them.

## [0.5.0] - 2026-10-17

Elite Nexus now runs natively on Linux, next to Elite Dangerous under Proton or Wine.

### Added
- **Linux build** (`EliteNexus-…-linux-x64.tar.gz`, 64-bit; X11 or Wayland, Vulkan or OpenGL). The game runs under
  Proton or Wine; Elite Nexus finds its journals in the game's Proton prefix in every Steam library (native, Flatpak
  and Snap Steam), then in Lutris's and Heroic's usual prefixes. For any other prefix, set Settings › Journal ›
  Custom journal folder: Bindings and HUD colours then use the Options folder in that same prefix. Voice alerts use
  speech-dispatcher's `spd-say`. API keys aren't encrypted on Linux (no DPAPI), and the app says so: the settings
  file is readable only by your user account. Cockpit lights under Proton is untested; the tab names the Steam
  launch option it may need. Settings › About › App menu (or `./EliteNexus --install-desktop`) adds Elite Nexus and
  its icon to your desktop's app menu, in your own folders. On Wayland the compact HUD can't stay on top (Wayland
  doesn't allow it); its button says how to run through XWayland instead. Built and tested on Ubuntu; not yet tried
  with the game itself under Proton.

### Changed
- Bindings finds the game's built-in control presets in every Steam library and the Epic and Frontier folders,
  instead of four fixed Windows paths.

## [0.4.0] - 2026-10-13

A rebuilt Market (a page for every commodity, pins, a run planner, lists you sort by clicking a heading), a readable
Statistics page, and a cockpit-light dimmer that no longer runs patterns inside the game, which could crash it near
the newer fleet carriers.

### Added
- Market: click a column heading (price, demand, distance, updated, ...) to sort any list by it; click again to
  reverse it, a third time for the usual order. Each list remembers how it was sorted.
- **Market › Find commodity is a commodity page**: suggestions as you type ("ltd" finds Low Temperature Diamonds,
  "thar pro" Thargoid Probe, "salvage" lists all salvage), the galactic average, how many markets sell and buy it,
  and three lists: where to buy, where to sell, and the latest prices of every market trading it. Click a row for that
  market's details and this commodity's price history there. An empty list explains why ("Nobody in range buys
  Thargoid Probe"), names the nearest market your filters left out and widens them in one click.
- **Pins**: pin any entry (commodity lists, Abnormal prices, a station's market) and it stays on top of the Market
  page with its latest price, distance and age. In a pinned fleet carrier's system, the pin says whether the carrier
  is really there, from the carriers the game listed since you arrived; the Station tab lists them with their markets.
- **Market › Run planner** fills the pinned orders: where to buy what each pinned buyer wants (cargo aboard first),
  a buyer for each pinned seller, what fits the hold and credits, and the stops in an order that buys before it
  sells. Follow this run puts the stops on the Navigation page.
- Clicking a commodity anywhere on the Market page (Abnormal prices, trade routes, Sell my cargo, a station's market)
  opens its page; clicking a station opens its whole market on the Station tab (formerly This station).

### Changed
- **Statistics** reads at a glance: pick 7 days, 30 days, 90 days or all time and every chart fits that period;
  amounts show as B and M instead of "20000 M Cr"; income and spending are one row per category with their amounts
  (a 30 B trade total no longer flattens the rest), moving credits to your own carrier isn't counted as spending, and
  the credits chart has a log scale for climbs from millions to billions.
- Market remembers your last commodity, recent ones, filters, pins and tab between runs. Find commodity re-runs as
  you change a filter, and its defaults are wider: 100 ly, any quantity.
- Price alerts: the commodity field suggests names as you type.
- **Inara sync works**: Inara approved the app name "Elite Nexus" on 13 October 2026, so your personal Inara API key
  is all it needs (0.3.0 already sends the right name). Accounts & sync no longer reads as if approval is pending,
  and still explains if Inara ever refuses the app.
- Rebuilt the GitHub Pages website with a complete feature directory, dedicated exploration, commander and
  companion pages, and trading content focused on the app's trading tools. Screenshots now open in a full-size
  viewer with zoom and keyboard navigation. Added responsive navigation, a product tour and clearer setup guidance.

### Fixed
- **HUD & cockpit › Cockpit lights could crash the game** when it loaded the newer fleet carriers: the dimmer (and
  the HUD colour protection) ran a pattern inside the game on every shader it loaded. Now a one-time **calibration**
  (start the game, get into your cockpit, quit) finds the shaders it needs among the ones your game loaded, and in
  the game 3Dmigoto only swaps exactly those, by fingerprint; anything else, such as a new carrier, is left alone.
  The tab shows which game build it was calibrated for and asks for a new calibration after a game update (until
  then the dimmer is simply off). Installs from 0.3.0 get **Update and calibrate**, which also puts back a
  d3d11.dll renamed to switch the hook off.
- Accounts & sync: an upload error a service has recovered from since (it accepted uploads again) now shows dimmed,
  with its age, instead of staying red until the next error.
- Market: stations listing a good they produce (the game gives it a token demand of 1, "no demand") no longer show
  as buyers of it in searches, Sell my cargo, trade routes or alerts. Existing data is corrected once on start.
- Market › Find commodity no longer finds nothing without saying why: an unknown name says so, and a search with
  no results shows what is out of range.
- Accounts & sync › EDAstro: uploads no longer pause with "unreadable response" when EDAstro writes its reply's
  status as text (`"200"`), the way EDMC already accepts it; any reply that still can't be read now shows what
  EDAstro sent.
- Accounts & sync › Inara: "Check again", or a new key, within 35 seconds of the last Inara request no longer
  leaves the check spinning until your next sync; it now goes out as soon as Inara's request spacing allows.

## [0.3.0] - 2026-10-13

The HUD & cockpit page: HUD colours that keep hostile red, a cockpit-light dimmer, and glare and exposure. (The
v0.2.3 download already had these, but still called itself 0.2.2 and had no release notes.)

### Changed
- **Elite Nexus is now free software** under the GNU General Public License, version 3 or later: use it, share it
  and change it, as long as what you pass on stays under the same licence with its source. The licence is in the
  download (`LICENSE`), and Settings › About says so.
- Each release now has a `.sha256` file next to the zip, so you can check your download
  (`Get-FileHash EliteNexus-…-windows-x64.zip` in PowerShell shows the same value).

### Added
- **HUD & cockpit** (System), tab **HUD colours**: recolour or dim the HUD with the game's own colour setting. Start from the standard
  orange or a community theme (credited to its author), turn the colour wheel, lower saturation or brightness, or set
  the nine matrix numbers; a live cockpit preview shows the result, the swatches show what hostile red, friendly
  green and shield blue become, and the page warns when friend and foe would look alike or the HUD gets too dark.
  Applying edits only the colour lines of `GraphicsConfigurationOverride.xml`, keeps everything else in it, never
  touches a malformed file, and copies your original aside first. Share themes as the `<MatrixRed>` lines forums use,
  and save your own. The page explains what the setting can't do (cockpit lights, single elements) and warns when
  EDHM is installed, since EDHM needs it left at the standard colours.
- **HUD & cockpit › Glare and exposure**: Odyssey's auto-exposure darkens everything outside when the cockpit lights
  fill the view, and it can't be switched off. This tab sets what players change instead, in the same override
  file: glare from lights (`GlareCompensation`), the standard ACES tone curve (the page shows how much brighter darks
  and mid-tones get) and the auto-exposure targets, with presets for the game's values, less glare, and CMDR
  Morbad's 2021 Odyssey settings. The game's own values are read from its install.
- **HUD & cockpit › Cockpit lights**: dim the cockpit's own lights, which the game has no setting for. Elite Nexus
  installs 3Dmigoto (downloaded from its official release and checked against pinned checksums) with a pattern
  that adjusts the game's light shader as it loads, so lights within a reach of your eyes keep only part of their
  light; stations, carriers, planets and the HUD are untouched. Set the light kept, the reach and on/off in the
  tab or with F9, F10 and F11 in the game (the tab warns when your controls use one of those keys too); Remove
  takes out exactly what was installed, and Delete them clears frame captures and exported shaders left over from
  setting 3Dmigoto up. The game's code is never copied, so most game updates don't break it. Leaves EDHM and other
  3Dmigoto mods alone.
- **HUD & cockpit › HUD colours: Keep hostile red, friendly green and shield blue.** The game's colour matrix moves
  every HUD colour together, so a blue theme turned hostile contacts blue too. With Elite Nexus's graphics hook
  (installed from Cockpit lights), a pattern on the HUD shaders that apply the matrix applies it only to the HUD's
  orange: hostile red, friendly green, shield blue and white keep their colours. The preview, swatches and warnings
  follow the same rule; the thresholds sit under Options, because Frontier documents none of this.

## [0.2.2] - 2026-10-12

### Added
- **Exploration › Find valuable bodies**: Spansh's Road to Riches, moved here from Navigation. Spansh skips
  populated systems, so a search from the bubble used to come back empty; it now widens itself (100, 250, 500,
  then 1,000 ly) until it finds something and says so. Pick Earth-likes, ammonia worlds or rocky and metal-rich
  worlds, how far, how many stops, and whether you'll map planets.
- **Exploration › History**: every system you scanned and what became of the data: sold (and when), unsold, not
  sellable, or lost with your ship. Data sales are recorded.
- **Exobiology › Find planets** with two strategies side by side. **Bonus hunt** looks for planets with no record of
  anyone sampling them and spells out what it found: how many planets suit the species, how many already have
  samples on record, were mapped without the genus, are in populated systems or were landed on. Filters for
  evidence, chance, distance from the star and gravity apply instantly, and **Tour the best 15** plans a route
  through them. **Sure value** (moved from Navigation) lists planets where commanders already logged valuable
  species: certain, but expect the base value.

### Changed
- Navigation keeps the travel planners (neutron, exact, fleet carrier) and links to the pages that plan scan
  tours; every tour, and every route the assistant plans, shows up there.
- "Mapped, no samples" planets (formerly "Mapped, not sampled") are hidden by default, with the reason: a sample
  only leaves a record when it adds a codex entry for that commander.
- Limits follow what the services really allow: Spansh planners take jump ranges of 10-100 ly, a radius up to
  1,000 ly and up to 2,000 stops; market searches reach the whole galaxy; trade routes cover up to 1,000 ly.
- A system you haven't scanned, or a populated one, explains itself on the Exploration page instead of showing
  zeros.
- The assistant's money routes widen their search the same way and say that exobiology values are base values.

### Fixed
- A planned route that starts and ends at your current system (every Road to Riches tour) counted as finished the
  moment it was planned; stops now tick off as you arrive.

## [0.2.1] - 2026-10-12

### Added
- **Exobiology › Find untouched planets**: planets where a valuable species should grow (Stratum Tectonicas by
  default) that no commander sharing data has mapped or sampled, so the first-logged bonus (×5) is likely still
  there. The assistant got the matching `untouched_biology` tool (15 tools).

### Changed
- Accounts & sync explains that Inara accepts only apps it has approved by name, with a link to ask for approval.

### Fixed
- Settings › Text and controls size: the slider ran away to 0.75× or 1.75× while dragged; it now comes in fixed
  steps (90-175 %), and Ctrl + / Ctrl − / Ctrl 0 change it too.
- Long values such as folder paths no longer squeeze a settings row's title to one letter per line.
- The release zip includes the Inter font licence.

## [0.2.0] - 2026-10-12

### Added
- **Market › Abnormal prices**: stations and fleet carriers paying far above (or selling far below) the galactic
  average, 1.5× to 10×, across the whole galaxy or a radius.
- A real **galaxy map**: a painted Milky Way with your travels, route, ship and carrier, search, layers and "Plot
  route" to any system.
- Planets: a footfall-aware bodies table, and the assistant's `system_bodies` tool ("has anyone set foot on
  planet X?").
- Inara: the key check shows which commander it belongs to, and the profile is sent as soon as sync starts.

### Changed
- A redesign after macOS 26: tinted cards, grouped settings rows, segmented controls, a floating glass sidebar and
  a toolbar capsule; every page adapts to the window width.
- The interface is set in Inter, bundled with the app.

## [0.1.0] - 2026-10-12

First release: journal-driven dashboard, exploration, exobiology (sampling radar and species predictions), a
live EDDN market database (commodity search, sell my cargo, trade routes, services, hotspots, price alerts),
Spansh route planners, fleet, engineering, missions, mining, fleet carrier, colonisation, BGS, logbook,
statistics, bindings, opt-in EDDN / EDSM / Inara / EDAstro uploads, voice alerts, a compact HUD and the Ask
assistant (Gemini, Claude or a local model).
