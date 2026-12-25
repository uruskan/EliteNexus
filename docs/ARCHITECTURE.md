# Elite Nexus — Architecture

Native Rust (edition 2024, rustc 1.99, MSVC) desktop companion for Elite Dangerous that replaces
EDDiscovery, ED Market Connector, Odyssey Materials Helper, Observatory, Exploration Buddy, EDCoPilot-style
alerts, OD Elite Tracker and the website tools (INARA/Spansh/EDSM/EDSY/Coriolis/EDAstro/ED Tools/EDRefCard)
with one fast app.

## Build

```powershell
cargo run -p nexus-app                # debug build (deps optimised, fast enough)
cargo build --release -p nexus-app    # → target\release\EliteNexus.exe
cargo test --workspace
```

On Windows, `tools\dev\cargo.ps1` runs cargo at BelowNormal priority (logs in `target\cc\`) so a game on the same PC
isn't slowed, and `tools\dev\shot.ps1` checks the UI with off-screen screenshots; `AGENTS.md` has the working rules,
and `docs/SCREENSHOTS.md` lists every `--page`, `--tab`, `--overlay`, `--demo`, header-mode and HUD-mock hook.
Parallel builds: set your own `CARGO_TARGET_DIR` (e.g. `target-agents\<name>`) to avoid lock contention.
`ELITE_NEXUS_GAME_DIR` points HUD & cockpit at another game folder (one holding `EliteDangerous64.exe`): test the
Cockpit lights installer against a copy, never a real install.

## Crates

| crate | role | depends on |
|---|---|---|
| `nexus-journal` | journal + companion-file I/O: typed events (`Event::parse`), `load_history` (parallel bulk load), `Watcher` (100 ms live tail), NaN-sanitising parser | — |
| `nexus-data` | static game knowledge compiled in: ranks, ships, exploration values, exobiology, commodities/modules/materials names (FDevIDs), engineering blueprints & engineers, material-trader maths, ship fitting (`fitting`: hulls, slots and module figures from coriolis-data; a build's jump range, speed, shields, armour, power, mass and cost) | — |
| `nexus-model` | pure state machine: `Model` (all CMDRs, with post-November-2022 Legacy Horizons play in its own profile) → `GameState` (location, fleet, inventory, missions + massacre stacks, community goals (`community_goals`), exploration, exobio, mining, carrier, colonisation, surface compass (`compass`), history ledger with time in the game and timestamped deeds, session, feed) + `Alerts`; `career`: the game's own statistics in plain words (labels and units for every figure, earnings and spending, records, milestones); `period`: what the commander did over a period, from the journals (money by category with trade counted by its profit, time in the game, per-day series, journal records); `ships`: the same ship by ship, each journal line going to the ship the commander was in (`History::aboard`); `context`: what the commander is doing right now (docked, supercruise, charging a jump, near a body, landed, SRV, on foot, …, the GuiFocus screen, danger), from Status.json and the journal, for anything that follows the game | journal, data |
| `nexus-galaxy` | local SQLite (WAL) galaxy/market DB: one writer thread, pooled read connections, in-memory station index; commodity search, trade routes, nearest services, hotspots, conflicts near a point (each system's `Conflicts[]` kept with its factions; faction states stand in where a report lacked the list), streaming Spansh dump import | journal |
| `nexus-eddn` | EDDN **subscriber** (ZeroMQ relay → decoder thread → galaxy DB), dedupe, watchdog + reconnect, stats & headlines | galaxy |
| `nexus-uplink` | **uploads**: EDDN (schema-validated, strictly compliant), EDSM journal sync, Inara, EDAstro; persistent retry queues (`nexus-data\uplink\*.jsonl`), per-service rate limits | journal |
| `nexus-spansh` | Spansh API client: neutron/galaxy/carrier/riches/exobio/trade plotters, system/station/body search | — |
| `nexus-binds` | `.binds` parser, conflicts/missing essentials, printable reference card | — |
| `nexus-hud` | HUD colour matrix: maths and previews (linear light), surgical edits of `GraphicsConfigurationOverride.xml` (only the `<Matrix…>` rows, backup once, atomic), credited community presets, friend/foe readability checks, game install and EDHM detection, tone mapping (glare, ACES curve, auto-exposure targets in `<HDRNode_Reference>`), Elite Nexus's graphics hook (`dimmer`: 3Dmigoto from its official release with pinned SHA-256s and a pure-Rust 7z reader; `[ShaderRegex]` patterns that patch the game's box-light shader at load (cockpit-light dimmer) and, when switched on, the HUD shaders that apply the colour matrix (keep hostile red, friendly green and shield blue; `palette::is_hud_orange` is the same rule in Rust for previews); install / settings / removal tracked by a manifest in the game folder) | — |
| `nexus-ai` | built-in assistant: providers (Gemini via its OpenAI-compatible endpoint, Claude Messages API with prompt caching, local/other OpenAI-compatible), tool-calling loop, embedded knowledge base (`knowledge/*.md` + `docs/USER_GUIDE.md`, BM25 search) | — |
| `nexus-update` | updates: release versions in semver's order, the signed release manifest (`update.json` + its minisign signature, checked against `src/minisign.pub`), what to take from a release archive (the program and its documents, by name), staging the new program beside the old one and swapping it in at exit, the changelog's sections for What's new; `examples/update_sign.rs` makes the key and writes and signs a release's manifest (release.yml) | — |
| `nexus-app` | egui 0.36 / eframe (wgpu) GUI, services wiring, TTS, toasts; `update.rs` checks for updates, downloads and stages them, and `main.rs` swaps the program once the window has closed | everything |

## Runtime

Before the model replays history, `CommanderIds::from_journals` scans the identity events across the journal files.
`Model::with_commander_ids` uses an exact name-to-FID match only when it is unique and the replayed event lacks an ID.
The chronological replay, original lines, explicit IDs and live event handling are unchanged.

```
journal-watcher thread ──WatchMsg──► nexus-core thread ── write lock ──► Arc<RwLock<Model>> ◄── read lock ── UI (egui)
                                          │  alerts ──► UI toasts + TTS thread
                                          │  history sink (start-up) ──► galaxy-history thread ─┐
                                          └─ LiveMsg (Event | Companion, + EventContext)        │
                                               ├─► nexus-sync thread ──► nexus-uplink (queues)  │
                                               └─► galaxy-feed thread ──► galaxy-live thread ───┤
EDDN relay ──ZeroMQ──► socket task (tokio) ──► eddn-decoder thread ─────────────────────────────┤
Spansh dump (HTTP stream / file) ──► galaxy-import thread ──────────────────────────────────────┴─► galaxy-writer thread ──► galaxy.db
UI pages ──► background jobs (jobs.rs) ──► galaxy read pool / Spansh API (tokio)
```

* `app.rs` owns the services: `Core` (journal → model), `SyncService` (sync.rs → nexus-uplink),
  `MarketService` (market.rs → nexus-galaxy + nexus-eddn, price alerts, Spansh import), `AssistantService`
  (assistant.rs → nexus-ai on a worker thread; `ai_tools.rs` implements its tools over the model, galaxy DB,
  journal and Spansh), Spansh client, TTS. `ai_tools::TOOLS` describes each tool once: name, description, argument
  schema, the words Ask shows while it runs and under an answer, whether it only reads, whether it goes online, and
  whether Ask's model or an MCP agent is offered it. Most tools that can say more than their caller takes
  (`NexusTools::budget`) build their reply through `ai_tools::fit`, which keeps the most detail that fits; `knowledge`
  gives each section a share and cuts a long one to the lines about the question. `NexusTools::call` cuts anything
  still over the budget (`within`), saying so. A tool marked offline answers an agent from local data only: `origin()`
  looks an unknown system up on Spansh for Ask, never for an agent. `mcp.rs` is
  Settings › AI agents: `EliteNexus --mcp` (`mcp/stdio.rs`, started by the agent, before any window, lock or log)
  speaks MCP on stdin/stdout, both the 2026-07-28 revision (`server/discover`, `_meta` on every request) and the
  `initialize` revisions before it, and hands each call to the running app as one line of JSON over a named pipe named
  by the user's SID (`mcp/win.rs`: created with the user as owner and an owner-only DACL, opened at identification
  level and used only if the user owns it; off Windows a Unix socket in /run/user/<euid> or ~/.elite-nexus, found
  without the environment an MCP client may drop, both ends checking the other's uid: `mcp/unix.rs`); `McpService` answers with the read-only tools offered to agents, on one worker
  thread, within a deadline and a calls-a-minute limit, with a Spansh client of its own. `system_bodies.rs` holds what is known of a system's planets and moons before the commander scans them (galaxy database, Spansh's dump of the system, their own scans, merged per body, with likely species and footfall), behind the `system_bodies` tool and Exploration › Current system's Known before you scan (`survey`, asked from `pages/exploration/known.rs`). `finder.rs` holds market lookups shared by pages and tools (sell plan,
  colonisation suppliers, `shopping_trip`: the shortest trip it finds that buys several goods, with `trip_route` for
  Navigation; Market › Shopping trip runs it, and a page with a list of goods can too). `shopping.rs` is Fleet › Where to buy: it finds one ship or module by name (`find_item`,
  `suggest`, shared with Ask's tool) or reads a build (SLEF, journal `Loadout`, EDSY or Coriolis import link), lists
  what to buy against what the commander has (their ship of that type, their storage), and asks Spansh's outfitting search for
  stations that sell all of it, checking each result's exact module symbols (Spansh filters on name, class and rating
  only, and lists MercGear-shared symbols under the MercGear name: `docs/research/spansh.md` §4.8).
  `pages/fleet/plan.rs` is Fleet › Plan a loadout over `nexus_data::fitting`: a `Plan` (hull, bulkheads, the module in
  each of the game's slots, engineering goals) read from and written back to a build; `figures_with`, the game's own
  sums for a `Setup` (pips, cargo, fuel, a discount; its test checks them against a real ship's journal figures); and
  `Hull::fits`, what the game lets go in a slot. `Live` gives a fitted module's figures: planned engineering where it
  has a goal (`fitting/blueprints.rs`: each grade's ranges at the roll, then the experimental effect), else the
  journal's engineered values, else its own. `fitting/combat.rs` has pips, capacitors, weapons, heat and power groups.
  `to_loadout` (Where to buy, saved builds) carries the engineering the game reported; `to_loadout_planned` (Share:
  EDSY, Coriolis, Copy build, SLEF) also writes planned goals as the game writes engineering (`journal_label`, the
  reverse of the labels `from_loadout` reads), marked `EliteNexusPlanned` so `from_loadout` turns them back into goals. The page is a map of the ship
  (`plan/map.rs`: `layout`, a pure function from a hull's slots and the room to a place for each, tested over every
  hull; `show` paints it), a card beside it for the part picked (`plan/card.rs`: ratings, modules, engineering, what
  changed, what to buy, saving; `Gains` caches what each choice would gain) and `widgets::instruments` pinned under
  both, which previews the choice under the pointer. Every change goes through `PlanUi::commit`, so Undo and Redo
  step through them. A figure's detail opens in the map's place (`plan/panels.rs` for Overview, Defence, Weapons,
  Power & heat and Travel, `plan/compare.rs` for Compare); `plan/hulls.rs` is the start's table of every hull. It
  compares with what "Against" names: the commander's
  ship as it is, the hull as a shipyard sells it (`Plan::stock`), a saved build or another ship, and hands a plan to Where to buy as a build,
  where `shopping::needs` leaves out what a new hull comes with. `plan/saved.rs` keeps saved builds in
  `builds.json` in the data folder (each a Loadout with its planned goals and the ship it came from), written whole
  through a temporary file.
  `docs/research/loadout-planner.md` lists what it does next to EDSY and Coriolis, and its formulas.
* The overlay (`overlay.rs`, `overlay/`): one black island at the top of the game's screen, in its own deferred
  viewport (a borderless always-on-top window beside the main one). `overlay.rs` is its view model, pure and tested:
  `Inputs::read` copies what it needs from the model (via `nexus_model::context`), `Rhythm::view` picks the moment,
  its size and its words, and opens it for a few seconds on a trigger. `App::logic` rebuilds it only when its inputs
  change and hands it over through a mutex; the overlay's frames (`overlay/draw.rs`, drawing helpers in
  `widgets::island`) never lock the model and only repaint while it moves. `overlay/window.rs` creates the window
  hidden and inactive, shows it once it has painted, switches click-through on only after that, and hides it while the
  game isn't in front (`overlay/platform.rs`: the foreground window's class on Windows, `_NET_ACTIVE_WINDOW` on X11).
  See-through needs the renderer set up for it at start (`main.rs`; DirectComposition on Windows), and on Windows a
  window that shows nothing of its own (`Desktop::see_through`: no frame, and the surface Windows keeps under the
  island painted black, which composes as nothing); where it can't work (`window::NoSeeThrough`: no DirectX 12, X11
  without a compositor) the island is its own window, as with see-through off. With see-through off the window is
  the island's own (`draw::cutout`): sized to what it shows, where the island would be in the see-through canvas,
  resized from `logic` (which also runs while the main window is minimised or behind the game) only when the island
  changes shape, and on Windows cut to its shape with a window region (`platform.rs`). On Linux Wayland, patched
  `third-party/winit-0.30.13` uses `wlr-layer-shell` (`zwlr_layer_shell_v1`) for undecorated always-on-top overlays
  (disabled with `--no-layer-shell` or in VR mode) alongside its Windows 11 DPI backport (`third-party/README.md`).
* Several commanders and Legacy (`cmdr_switch.rs`): `Model` keeps one `GameState` per commander (and splits Legacy 3.8
  play since November 2022 into its own `"Name · Legacy"` profile). Live events, alerts, voice, overlay, Ask and
  uploads always follow the commander in the game (`Model::active`), while `Switcher` picks whose profile the pages
  display (`Switcher::shown`). `SyncService` tracks which commander owns an EDSM/Inara key and holds uploads when a
  second commander appears, while two copies of the game run, or inside an Operation / multicrew session.
* BGS faction watch (`faction_watch.rs`, `pages/bgs_faction.rs`, `pages/bgs_map.rs`, `pages/bgs_brief.rs`): tells the
  galaxy database which minor faction and rivals to retain tick-day history for from start-up, and loads the faction's
  overview (briefing, conflicts, Go first, 2D spatial map) on worker threads (`jobs`).
* Community goals (`pages/community_goals.rs`, `nexus_model::community_goals`): tracks joined goals as four stages
  (out there, aboard, handed in, yours), round-trip timing, nearest sellers and reward settlement (including goals paid
  without a journal line via `CgPrefs::received`).
* Surface compass (`compass.rs`, `pages/surface.rs`, `nexus_model::compass`): single owner for orbital-to-surface
  guidance fixes, saved per-body plans (`surface-places.json`), overlay calls and spoken cues, ticked each frame by
  `App::logic`.
* Watchdog and support (`hang_watch.rs`, `support.rs`): `hang_watch` logs when `App::logic` or `App::ui` stops
  finishing frames for 5 seconds; `support` shows the start-up support card (immediate close for commanders listed in
  `data/supporters.txt`).
* Alerts: `App::notify` shows each one as a banner and keeps it in `alert_history.rs`, the list behind the bell in the
  toolbar (this run's last 200, in memory; a repeat within 20 seconds is left out of both).
* Whether the game runs: a crash writes no `Shutdown`, so `game_process.rs` looks for the game's process every 5 s
  (Windows: the process list; Linux: /proc) and `App::watch_game` sets `GameState::game_gone` (`game_process::gone`):
  `Process` when it was seen here and has gone, or, on Windows with the journal folder found automatically, isn't
  running while the journal has been quiet since start; `Quiet` when nothing has been written since start and for
  15 minutes; never once the game has written while Elite Nexus runs (other cases), nor in test runs.
  `GameState::game_running` and `nexus_model::context` read it; `GameState::game_stopped` (a `Shutdown` or `Process`)
  is what the cockpit lights' calibration waits for.
* Follow my flight (`follow.rs`, Settings › Exploration): `Follower::step` reduces `nexus_model::context` to the
  page that fits (Navigation, Exploration, Exobiology) and names it when that changes, pure and tested; `App::logic`
  switches to it only while one of those pages is shown and the journal is followed live.
* Routes and tours: Navigation holds one `PlannedRoute` (pages/navigation.rs) that drives the "next system →
  clipboard" automation and the galaxy map. It tracks progress by arrival (`advance`), so a loop that starts here isn't
  finished at once. Navigation plans travel itself (neutron, exact, carrier); scan tours are planned on the page they
  serve and handed over: `tours.rs` wraps Spansh's Road to Riches (Exploration › Find valuable bodies) and exobiology
  planner (Exobiology › Find planets › Sure value), widening the radius while Spansh answers with nothing (it skips
  populated systems), builds nearest-first tours through planets found here, and holds Spansh's own limits
  (`tours::limits`). `untouched.rs` is the bonus hunt: a Spansh body search classified by the evidence of someone
  having been there (genera = mapped, biology landmarks = sampled, footfall), with every exclusion counted in `Stats`
  so the page can say why planets were left out.
* UI rule: simple surface, depth in view. Defaults come from the commander's state. A search shows every setting in a
  `widgets::filter_card` above what it scopes (a label over each control, the limits in its tooltip), once, instead of behind a
  "› Options" click; older pages still use the `disclosure`. Say where data comes from and what it can't show.
* Design system (`docs/DESIGN.md`: neutral charcoal, one accent): `theme.rs` holds the palette (`pal`, and the
  charts' colours in `pal::data`), the type scale (`size`, nothing below 12 pt), the tokens of `docs/DESIGN.md`
  (type roles in `role`, with Inter's tabular figures for columns and axes; `space`; `corner`) and the egui style;
  `widgets.rs` the components: `card` (Health-style
  headers), `cards` (responsive grid with equal-height rows), `split`, `group` rows with switches (System Settings
  style), `tabs`/`segmented` (falls back to pills when too narrow), `choices` (option cards that say what each is
  for), `switch`/`toggle`, `stepper` (a − n + glass capsule), `number`/`whole` (a value to type or step through
  round values), `chip_toggle` (a filter chip that switches on and off), `pill`, capsule `button`s, `search_field`, `badge`,
  `autocomplete`/`combobox` (a search field with suggestions; `combobox_grouped` groups them under headings that can't
  be picked), `th` table headings, `table` (an `egui_extras` table with hairlines between rows; its `flex_column`, or two sharing
  equally, takes the room left). `charts.rs` draws every chart with the painter (lines and areas, columns, in and
  out, parts of a whole, heat maps), each with a table view. Pages use these instead of raw egui widgets so the look
  stays uniform
  and every layout adapts to the window width (the sidebar becomes an icon rail below 1180 px). Where the look is
  going (colour by meaning, neutral card titles, hairline tables, the chart rules) is `docs/DESIGN.md`; the components
  change to match it step by step.
* History is folded with alerts **disabled**; only live events raise alerts or get uploaded. Never upload history.
  Test runs (`--journal-dir`, `--screenshot`) never upload at all.
* The UI never blocks: long work (DB queries, HTTP) runs off-thread and results are polled each frame.
* Data dir: `nexus-data\` next to the exe (portable) — fallback `%LOCALAPPDATA%\EliteNexus`, override `ELITE_NEXUS_HOME`.
  Contents: `settings.json` (API keys DPAPI-sealed), `galaxy.db` (+ WAL), `uplink\` queues and caches.
* The galaxy DB only keeps what queries use: EDDN jumps into unpopulated systems are dropped (populated systems,
  carrier jumps, docked arrivals, stations, markets and ring hotspots are kept); the commander's own journal is kept whole.
  The `bodies` table keeps, from EDDN, only bodies with biology, Earth-like/water/ammonia worlds, terraformables and
  on-foot evidence (`GalaxyOptions::all_eddn_bodies` keeps every landable body); from the own journal also every
  landable body. Footfall flags are dated, monotonic, and the commander's journal wins.
* Abnormal prices: partial indexes (`deals::ANOMALY_INDEXES`) hold only market rows ≥ 1.5× off the galactic average and
  every unpriced (fleet-carrier) order, so a whole-galaxy scan reads just those rows.
* Galactic averages come from the price index (`schema::PRICE_INDEX`, `market_means`: rows that carry an average, by
  commodity and age; `deals::global_average` takes the most common of the newest 64). An empty database gets it in
  `open_writer`; one that holds prices without it gets it from the writer thread after the open
  (`Writer::build_price_index`), never on the UI thread: on a full database the build reads the whole market table for
  minutes, while live items wait in the writer's channel and searches read beside it the slow way.
  `GalaxyDb::price_index` says which, for the pages; dropping the last handle interrupts a build, and the next open
  starts it again.
* The station index and the commodity list (`Shared`) are behind `parking_lot` locks the writer takes after every
  commit. No search holds either across SQL: rows are looked up one at a time (`StationIndex::lookup`) or named once
  they're read, and the writer reads a commit's stations before it locks the index. Otherwise one long scan stalls the
  writer, and with it every search that starts meanwhile (a waiting writer queues new readers behind it).

## Conventions

* Journal timestamps: `nexus_journal::Timestamp` (unix seconds). Commodity symbols: lower-case (`commodity_symbol("$gold_name;") == "gold"`).
* All serde structs for external data use `#[serde(default)]`; unknown fields ignored; never panic on input data.
* No `unwrap()` on I/O or network data. `tracing` for logs. Clippy-clean.
* Research specs live in `docs/research/*.md` (EDDN, EDSM, Inara, CAPI, Spansh, websites, journal, engineering, exploration, HUD colours and cockpit lights, tool feature matrix).

## Licensing notes

* Elite Nexus is free software under GPL-3.0-or-later (`LICENSE`); third-party data and fonts are listed in `NOTICE.md`
  with their licences.
* EDEngineer data (MIT), EDDiscovery sources (Apache-2.0), ed-journal-schemas (Apache-2.0): attribution in data/*/SOURCE.txt.
* coriolis-data (`data/coriolis`): the data is Frontier's, under Frontier's terms, its code MIT (`LICENSE.md` copied next
  to it). EDSY's data is CC BY-NC and is not bundled: Elite Nexus links to EDSY instead.
* Exobiology dataset is a factual compilation incl. facts from GPL tools — no GPL code is copied.
