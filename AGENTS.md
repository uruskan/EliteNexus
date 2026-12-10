# Working on Elite Nexus

Elite Nexus is a native Rust (egui) companion for Elite Dangerous: one executable for Windows, Linux (where the game
runs under Proton or Wine) and macOS that replaces the pile of tools and websites commanders run side by side. This
file is for anyone changing the code. Read it before your first change; several rules protect players' games and data.

## Read first

* `docs/ARCHITECTURE.md`: crates, threads, the design system, code conventions.
* `docs/DESIGN.md`: how the app looks and why: principles, colours, type, components, charts and a checklist for new
  pages. Every UI change follows it; its last section says how far the app has moved to it.
* `docs/USER_GUIDE.md`: what every page does. It's compiled into the in-app assistant's knowledge base, together
  with `crates/nexus-ai/knowledge/*.md`, so the assistant tells users whatever it says. When behaviour changes,
  update it in the same commit.
* `site/`: the website (GitHub Pages, `.github/workflows/pages.yml`) and its `llms.txt`, which AI assistants read.
  They describe features too: keep them true when behaviour changes.
* `CHANGELOG.md`: what changed in each release. Add your user-visible changes under "Unreleased" as you go; the
  release workflow publishes each version's section as its release notes.
* `docs/research/`: verified specs (EDDN, EDSM, Inara, CAPI, Spansh, the journal, engineering, exploration, HUD
  colours and cockpit lights). Check them before touching an integration; the live EDDN service differs from its
  GitHub docs, for one.
* `CONTRIBUTING.md`: building, command-line options, tests, developer tools, how to report a bug and send a change.

## Hard rules

* **Uploads are opt-in and send live events only.** Never switch a service on for a user, never upload history, and
  test runs (`--journal-dir`, `--screenshot`) never upload at all.
* **Never touch a player's game or data without a click.** The game folder changes only through HUD & cockpit ›
  Cockpit lights, with a manifest of what was added; settings files are edited surgically with the original kept.
  Test that code against a copy of the game folder (`ELITE_NEXUS_GAME_DIR`), never a real install. Frontier's
  shader code (3Dmigoto exports, frame captures) never goes into git.
* **Updates take a click.** Elite Nexus asks GitHub for the newest version by itself (Settings › About switches that
  off; it's a download and sends nothing about the commander), but downloads and installs one only on a click, puts
  it in place only once the old copy has closed, never touches `nexus-data`, and test runs never check. Every
  release must carry a signed `update.json` (see Releases).
* Never commit `nexus-data`, databases, logs or keys (`.gitignore` covers them; don't force-add). The update signing
  key (`UPDATE_SIGNING_KEY`) lives only in the repository's secrets and the maintainer's offline backup.
* Never panic on external data: no `unwrap()` on I/O or network data, `#[serde(default)]` on external structs.
* **Be honest in the UI.** Say where data comes from and what it can't show (the Exobiology bonus hunt explains why
  "no record" isn't proof; Find valuable bodies says Spansh skips populated systems). Explain, don't just show
  numbers.
* **Limits must be real.** Spansh planners use `tours::limits` (Spansh's own form bounds: jump range 10-100 ly,
  radius up to 1,000 ly, up to 2,000 stops); local database searches can reach the whole galaxy. Don't invent caps;
  where a cap protects performance, say so in a tooltip.
* Pushes, tags and releases are the maintainer's (see Releases); changes arrive as pull requests.

## Build, test, check

```powershell
cargo build -p nexus-app
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI (`.github/workflows/ci.yml`) runs the same clippy and tests on `windows-latest`, `ubuntu-latest` and
`macos-latest` for every push to `main` and every pull request; keep them green. A push that changes only the website
or documents the app doesn't compile (`site/`, `tools/site/`, `AGENTS.md`, `CONTRIBUTING.md`,
`docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/research/`, `docs/screenshots/`) skips it; the README,
`CHANGELOG.md` (What's new after an update), `docs/USER_GUIDE.md` and `data/` are compiled in, so changes to them
still run it.

* On Windows, `tools\dev\cargo.ps1 -Log build -CargoArgs "build -p nexus-app -j 4"` runs cargo at BelowNormal
  priority and writes the output to `target\cc\<Log>.log`, so a game running on the same PC keeps its frame rate.
  It dot-sources `tools\env.ps1`, which puts a toolchain that isn't on PATH on it through a git-ignored
  `tools\env.local.ps1` (see the comment in `env.ps1`).
* Tests that need the internet are `#[ignore]`d, e.g. `cargo test -p nexus-app untouched -- --ignored --nocapture`.
* Spansh planners, live: `cargo run -p nexus-spansh --example smoke -- --only riches,exobio` (all steps: no `--only`).
* More dev tools (journal stats, model summary, replay, EDDN upload validation) are listed in `CONTRIBUTING.md`.

## Linux

The game runs under Proton or Wine there, so its journals and Options sit in a Wine prefix
(`nexus_journal::paths`: `default_journal_dir`, `options_dir`, `steam_libraries`). Keep Windows-only code behind
`#[cfg(windows)]` with a Linux counterpart (`secrets.rs`, `tts.rs`, `main.rs`), and never link a system library
the Linux binary might not find at start (that's why voice runs `spd-say` instead of the `tts` crate there).

From a Windows PC, `tools/dev/linux.sh` runs the Linux checks inside a WSL distro that has Rust, Xvfb and Mesa's
software Vulkan (an Ubuntu 24.04 WSL1 distro named `EliteNexusLinux` works; pass yours to `wsl -d`). From the
repository root:

```powershell
wsl -d EliteNexusLinux -u root -- bash tools/dev/linux.sh cargo clippy --workspace --all-targets -j 4 -- -D warnings
wsl -d EliteNexusLinux -u root -- bash tools/dev/linux.sh cargo test --workspace -j 4
wsl -d EliteNexusLinux -u root -- bash tools/dev/linux.sh shot --page Settings --out linux-settings --size 1000x760
```

Builds go to `/root/target` inside the distro. CI runs the same clippy and tests on `ubuntu-latest`.

## macOS

The game runs under NotProton (Steam Play for the macOS Steam client, built on CrossOver), CrossOver or Whisky, so
macOS shares the Linux code paths (`cfg(not(windows))`); the differences are behind `cfg!(target_os = "macos")`:
the Steam folder and the bottles in `nexus_journal::paths`, the data folder (`settings::data_dir`: never inside an
app bundle), voice through `/usr/bin/say` (`tts.rs`) and the bundle's own Dock icon (`main.rs`). Prefer `cfg!` over
`#[cfg]` there, so the Linux build type-checks the macOS branches. `tools/macos/build-app.sh` builds, packs and
ad-hoc signs `Elite Nexus.app` (`--install` copies it to Applications); its icon comes from
`crates/nexus-app/examples/macos_iconset.rs`. CI runs clippy and tests on `macos-latest`.

## Checking the UI

```powershell
powershell -File tools\dev\shot.ps1 -Page Exploration -Tab history -Out history -Size 1000x760
```

The window renders at -20000,-20000 (never visible, no taskbar button, so it never pops up over a running game),
saves `target\shots\<Out>.png` and exits; open the PNG to look at it. Check a narrow (1000 px) and a wide size when
a layout changes.

* `-Page`: a sidebar page (`Dashboard`, `Exploration`, `Exobiology`, `Navigation`, `Market`, `Settings`, ...), or
  `Kit`: the UI kit, not in the sidebar, showing every token, type role, component and state of `docs/DESIGN.md` with
  sample data, one screenful per tab at 1600x1000 (`-Tab colour`, `type`, `space`, `components`, `choosing`, `data`,
  `tables`, `messages`, `charts`, `patterns`, `filters`). It needs no journals. Check it after any change to `theme.rs` or `widgets.rs`, at
  100 % and 125 %.
* `-Tab`: `abnormal`, `database`, ... (Market), `galaxy` (whole-galaxy map), `recent`, `find`, `history`, `unsold`, `codex`,
  `body` (Exploration; `recent`: Current system in Newest First order, `recent-body` with its most valuable body's details open too; `body`: Current system with its most valuable body's details open), `carrier`, `exact`, `neutron`, `route-carrier`, `route-neutron`, `plan-carrier` (Navigation: that
  planner; on the first frame `route-carrier` plots a route for your ship to your carrier, `route-neutron` a neutron
  route from where you are to the Witch Head Nebula, `plan-carrier` your carrier's jumps there; `carrier-admin`:
  scrolled down to the nearest carrier administration, `plan-admin`: then its "Plan the carrier's jumps there" pressed), `surface` (Navigation › Surface with the design's sample plan on a sample body, never saved), `carrier-top`, `carrier-cargo`, `carrier-cargo-edit` (Fleet carrier from its top, as a run keeps the last scroll, or scrolled to its Cargo panel; `-edit` with the editor open on its first commodity), `untouched`, `known` (Exobiology > Find planets), `clear-unsold` (Exobiology > This system, with the unsold list's Clear list asking to confirm), `buy` (Fleet > Where to buy, from the current
  ship's build with every row ticked, as for a second ship like it; `buy-build`: nothing loaded), `buy-one` (Fleet > Where to buy, one module: a 6A frame shift drive), `plan`, `plan-fsd`, `plan-new`, `plan-hull` (Fleet > Plan a loadout: the map of the current ship; `plan-fsd` with its frame shift drive picked and engineering planned for it; `plan-new`: its start, with saved builds and every hull; `plan-hull`: a new Python, `plan-hull:anaconda` any hull by part of its name, `plan-hull:python,pick:shield` that hull with the state after the comma (`pick:<words>`: the picker with those words in its search; `doubled`: a second shield generator, as a build saved with two opens, its card open); `plan-armour`, `plan-weapon`: the bulkheads or the first hardpoint picked; `plan-pick`: the first empty optional slot (the last optional one where none is empty) with everything that fits listed; `plan-preview`, `plan-same`, `plan-core`: the pointer held on a blueprint, on Same on the other N, on Lightest (D), so the strip and the map show the preview; `plan-buy`: the lightest core modules fitted and what to buy open; `plan-save`: the name to save under; `plan-overview`, `plan-defence`, `plan-weapons`, `plan-power`, `plan-travel`, `plan-compare`: that figure's detail in the map's place, Compare beside the hull as a shipyard sells it, Weapons against an Anaconda as sold), `materials`, `onfoot` (Materials › On foot: the ship locker's goods, assets and data), `engineers`
  (`engineers:selene`: with that engineer's whole way open, any part of a name without spaces), `suits`, `synthesis`,
  `merc`, `rolls`, `list`, `get` (Engineering; `rolls`: four hull reinforcement packages with the rolls at each grade
  open; `list`: two sample plans shown in place of an empty wishlist, never saved, for the shopping list;
  `get`: four hull reinforcement packages with Where to get open on a material they're short of), `where`, `where:Monazite`, `where-route`, `where-idle` (Mining > Where to mine (Rhino): near
  you, near you for that material, along a route towards Colonia, or near you before Search), `career`, `activity`, `ships`, `all` (Statistics;
  `activity-7`, `activity-all`, `ships-all`: that period; `activity-table`: Activity's charts as tables), `journal`,
  `journal-open`, `journal-search:Sol`, `travel`, `docking`, `ledger` (Logbook: that tab; `journal-open`: Every event
  with the newest event's JSON open; `journal-search:Sol`: with a search of every line for those words, run on the
  first frame), `faction` (BGS & Powerplay > Faction with a sample faction in 316 systems, one tick after the last visit; `faction-more`, `faction-table`: scrolled to the cards under the first or to the table of all systems; `faction-since`: three ticks after the visit; `faction-7d`: over 7 ticks; `faction-war`: a system at war selected; `faction-day1`: the day it was followed, nothing kept; `faction-small`: a faction in 3 systems; `faction-first`: nothing followed, the squadron's faction offered; `faction-crowd`: 178 systems with history kept but no system reported at both ends of a tick, eight conflicts close together (a tester's first day; `faction-crowd-7d`, `faction-map-crowd`: over 7 ticks, as the Map); `faction-strip`: some changes known, the rest stacked under the plot; `faction-map`: the same 316 systems as the tab's Map, two rivals tracked and drawn; `faction-map-war`: the map closed in on a system at war, selected; `faction-map-day1`: the map on the day the faction was followed, no disc coloured; `faction-map-small`: the map of the faction in 3 systems; none of it saved; give each `-Delay 6`: a run keeps the last run's scroll, and the page scrolls to its place over a few seconds), `sync` (Accounts & sync with every service on and sample states, from a copy never saved or
  applied: EDSM asks which of two commanders its account is for; `sync-owner`: EDSM's says whom it uploads for and
  Inara's waits for Inara's answer; `sync-one`: one commander, the cards as they always were; `sync-inara`: Inara refused a check naming no commander and
  its card asks; `sync-twins`: two commanders of one name, told apart by last played and ship; add `,inara` to any of
  them to draw Inara's card first in its column, in the sample only, so a screenful shows it, `,games` for the line shown while two copies of the game run, and `,held` for the one shown
  while nothing is uploaded, inside an Operation), `trade`, `combat`, `several`, `none`, `joined`, `last`, `reward`, `settled` (Community goals: that sample state from made-up journal lines, every goal and station invented: a trade goal, a bounty goal, three goals at once, none joined, just joined, its last hour, its reward waiting, three goals ended three weeks ago with no reward line: one no longer listed, one marked I have it, one still without a line), `welcome` (any page: the first-run welcome sheet), `sidebar-full`, `sidebar-icons` (any page: the sidebar with page
names or as the icon rail whatever the window's size, never saved; add `-hover` for its edge's arrow drawn hovered; combine them with a page's own tab
  or an update state, e.g. `journal,sidebar-icons` or `update,sidebar-full`), `cmdr-open`, `cmdr-other` (any page, with
  a journal folder holding two commanders or more (`-JournalDir`): the commander switcher's list open at the sidebar's foot, or the pages showing a
  commander who isn't the one in the game, with the band and its Back button; combine them with each other and with a page's own tab, e.g.
  `sidebar-icons,cmdr-open` or `journal,cmdr-other`; with one commander they show nothing, as a run without them), `support`, `support-close` (any page: the support card shown at
  each start, which screenshot runs otherwise never show; its countdown running, or over with Close showing; `support-thanks`: as a commander in `data/supporters.txt` sees it), `update`,
  `update-blocked`, `update-download`, `update-ready`, `update-failed`, `update-notes`, `updated` (any page: the update
  banner's states, a next version made up (on a beta build the next beta, as a beta is offered, so the long name shows), the notes from CHANGELOG.md; with `-Page Settings`, About's Updates row too), `display` (Settings scrolled to its Display card: Hide explanations, Show closed texts again), `voice` (Settings scrolled to Voice's Speak these, Exploration open), `glare`, `cockpit` or a preset name such as `mocha` (Hud: that tab, or HUD colours starting from that
  theme; add `,options` to open the protection's options, `,hue:120` to set the Colour slider to 120° on top of
  the theme, `,matrix` for the nine numbers, `,share` for the pasted-theme box or `,bottom` for the page scrolled to its end; `cockpit,install` and
  `cockpit,remove` show what Install and Remove ask first; nothing is written). `find`, `untouched`, `known`, `buy`,
  `buy-one`, the `where` tabs but `where-idle`, `route-carrier`, `route-neutron` and `plan-carrier` start their search on the first frame: add
  `-Delay 15` to `-Delay 25` for Spansh to answer. `routes` (Market › Trade routes) and `hotspots` (Mining › Ring
  hotspots; `hotspots-idle` waits for Find hotspots) search the local database on the first frame too, `station` (Market › Station) opens four markets side by
  side: your system's, then the nearest (`station-5`: the five nearest orbital stations', the list hidden; `station-sell`: under Sell here), `rares` opens Find commodity's Rare Goods on Every rare good, `browse` opens Market › Find commodity with its search field's whole list
  open, `pick` opens it with its first row picked (the market's card), and `trip` opens Market › Shopping trip,
  planned for the goods the settings hold (`market.trip`).
* Every screenshot run also writes `<Out>.layout.json` beside the PNG: the rectangle of every card, filter card,
  results line, banner, tab row and empty state. `tools\dev\spacing-check.ps1 -Exe <build>` runs the views that need
  no Spansh at 1600x1000 and 1000x760 and fails on page-level blocks not 16 apart or on top of each other, a right edge
  off the header bar's or a margin off docs/DESIGN.md's; it sees only hooked rectangles, so it isn't for CI and doesn't
  replace looking. `-Roomy` runs them under the Roomy header, from a data folder of its own (no market database).
* HUD & cockpit with a game folder of your own making: set `ELITE_NEXUS_GAME_DIR` to a folder holding a dummy
  `EliteDangerous64.exe`; add a `d3dx.ini` starting `; Elite Nexus` with a `[Constants]` section (`x1 = 1` switches
  the HUD colour protection on) and an `EliteNexus-3Dmigoto.json` of `{"migoto_version":"1.4.9","files":[]}` for
  the installed state. For README shots, also point `LOCALAPPDATA` at a demo folder holding
  `Frontier Developments\Elite Dangerous\Options\Graphics\GraphicsConfigurationOverride.xml` (a theme, glare values):
  the tabs then show an applied state, and no real paths or capture leftovers. Delete the demo folders afterwards.
* `-Tab more` (any page with tabs): the first compact row of tabs with a More menu opens it (the header bar's own tabs
  on a page that has them). It shows only where the tabs are compact: the header bar (the default) in a window
  narrower than 1200 pt or lower than 900 pt; never with Roomy.
* The header bar: a page's tabs sit in it, on its first row when everything fits there and on a second row otherwise
  (Market at 1600x1000 takes two, Engineering at 1920x1080 one). Check a header change at 1600x1000, at 1000x760 (the
  compact bar), at 125 % and with `-Tab sidebar-icons`; the content starts 16 under the bar (12 compact).
* `-Tab header-roomy` (any page): the Roomy header (Settings › Display › Header and tabs) for the screenshot, never
  saved: the title large over its line, the tabs under it on as many rows as they need. Check a header change in it
  too, at 1600x1000 and 1000x760 (Market's 10 tabs take two rows there); the content starts 16 under its tabs.
* `-Demo` adds a sample Ask conversation, an alert banner, sample alerts in the alert history and ten minutes of the
  toolbar's EDDN trend line; `-Tab bell` with it opens the history (the list under the toolbar's bell).
* `-Tab eddn-quiet` (any page): the toolbar's EDDN item quiet, the stream silent for 14 minutes, whatever the run's
  own feed does (hover it for the tooltip); with `-Demo` the trend line falls to zero. `eddn-live` (512/min),
  `eddn-connecting` and `eddn-off` (the feed switched off: no item) force the other states the same way, since a run's
  own feed may or may not have connected when the shot is taken. No alert fires and nothing is saved.
* `-Overlay <moment>` shows an overlay moment compact and expanded, see-through, as its own window (see-through off) and in VR's panel (`jump`, `hyperspace`, `route` (the stops after the next one, long names, near the route's end), `arrival`, `fss` (every body found, more planets worth mapping than fit), `bio` (the fullest arrival: eight bodies with biology, more chips than fit, two highlights, a first discovery, four planets worth mapping), `approach`, `approach-trade` (a market pinned in the system: the order beside the body's card and at its end), `sampling`, `close`, `mining`, `trade`, `trade-unlisted` (a pinned carrier not listed yet, a long commodity), `idle` (Keep it when idle: a market pinned elsewhere), `docking`, `docked`, `station` (docked where an order is pinned, as it stays in the station's menus), `carrier`, `cooldown` (the carrier's cooldown after a jump), `carriers` (both carriers timing: the squadron's cooldown with your own beside it), `two`, `two-cooldown` (the side capsule during the cooldown), `alert`, `quiet`, `cg-vouchers`, `cg-ending`, `cg-reward` (Community goals' alerts: vouchers worth twice the rebuy, a goal ending with its goods aboard, a reward a jump away), and the surface compass's calls with
  the sample flight's figures: `compass-arrive` (no position yet), `compass-far` (orbital cruise, the place behind the
  planet), `compass-drop` (hold level, the count to nose down), `compass-glide`, `compass-low` (flying in),
  `compass-landed`, `compass-srv`, `compass-foot` (keep going to far enough for the third sample), `compass-return`
  (back to the ship), `compass-stale` (no position for 7 s), `compass-taxi` (distance and arrival only)).
  The overlay's own window never opens in a screenshot run.

egui 0.36 layout lessons learned here:

* `Grid`: set `.max_col_width(ui.available_width())`, or wrapped text keeps a column at its first-frame width. Put
  the column that wraps last; the last column gets the width that's left.
* Settings-style rows (`widgets::Group::row`) reserve the title's width, so long values truncate.
* Don't change the zoom while a slider is dragged: the slider rescales under the pointer and runs away. That's why
  "Text and controls size" uses fixed steps.
* Pages that `app.rs` doesn't wrap in a `ScrollArea` (Exploration, Navigation, Market, Logbook, ...) scroll
  themselves: a `TableBuilder` scrolls on its own, anything else needs an explicit `ScrollArea`.
* Build pages from `widgets.rs` (`cards`, `group`, `tabs`/`segmented`, `toggle`, `primary_button`, `badge`,
  `footnote`, `empty`) and `theme.rs` (`pal`, `size`): no raw egui styling, no text below 12 pt. `docs/DESIGN.md`
  says which component and which colour to use where.

## Working in parallel

* Use your own worktree or branch if you can, and always your own `CARGO_TARGET_DIR` (`target-agents\<name>` is
  git-ignored): a shared `target\` means lock waits and half-built binaries. `tools\dev\cargo.ps1 -TargetDir ...`
  and `tools\dev\shot.ps1 -Exe ...` take it.
* Files most features touch: `crates/nexus-app/src/app.rs` (page wiring), `widgets.rs`, `theme.rs`, `ai_tools.rs`
  (the assistant's tools), `pages/navigation.rs` (`PlannedRoute`), `docs/USER_GUIDE.md`. Keep edits there small,
  commit them early, and rebase often.
* Keep shared crates compiling between edits: someone may be building against them.
* Don't run `cargo fmt` over the workspace. Much of the code is hand-formatted with long lines; a mass reformat
  makes every parallel branch conflict. Match the surrounding style.

## PowerShell 5.1 traps

* `Get-Content`/`Set-Content` use the ANSI code page by default: round-tripping a UTF-8 source through them corrupts
  `·`, `›`, `≈` and friends and adds a BOM. Use an editor tool, or `[IO.File]::ReadAllText`/`WriteAllText` with
  `New-Object System.Text.UTF8Encoding($false)`. Keep `.ps1` files ASCII.
* `git commit -m "..."` breaks on embedded double quotes: write the message to a file and `git commit -F` it.
* With `2>&1`, a native command's stderr shows up as errors even on success: check `$LASTEXITCODE`.

## Commits

* One logical change per commit. Subject in the imperative, about 70 characters, often "Area: what changed"
  (`Settings: size in fixed steps; keep row titles readable`). The body says what and why, in plain words.
* A change made with an AI tool ends with a `Co-Authored-By:` trailer naming the model.
* Update `docs/USER_GUIDE.md` and `CHANGELOG.md` in the same commit as the behaviour they describe.

## Releases

1. Bump `version` under `[workspace.package]` in `Cargo.toml` (the only place it lives; the app shows it), then
   `cargo check --workspace` to refresh `Cargo.lock`.
2. In `CHANGELOG.md`, turn "Unreleased" into `## [x.y.z] - YYYY-MM-DD` and start a new empty "Unreleased". A
   release with more than a few entries opens with a short summary (a paragraph or two, a few bullets) before its
   first `###` group: that summary is the release page. Update README › Thanks (and the website's copy,
   `tools/site/content/thanks.html`) with the new sponsors, pull requests and reporters, then read the page before
   tagging: `powershell -File tools\release-notes.ps1 -Tag vx.y.z -Target main -Out target\notes.md`.
3. Commit as `Elite Nexus x.y.z`, push `main` and wait for CI.
4. Tag `vx.y.z` and push the tag (`git push origin vx.y.z`; GitHub Desktop users create the tag in Desktop, which
   doesn't push tags made on the command line).
5. The tag runs `.github/workflows/release.yml` (about 10 minutes on a cold cache): it builds on `windows-latest`,
   `ubuntu-22.04` (an older glibc, so the binary starts on older distributions) and `macos-latest` (Apple Silicon),
   packs the exe and the Linux binary with the licence and its additional terms (`LICENSE-ADDITIONAL-TERMS.md`,
   `NAME-POLICY.md`), the README, NOTICE, user guide and Inter licence (a zip and a tar.gz) and
   the Mac app with `tools/macos/build-app.sh` (a zip of the ad-hoc signed `Elite Nexus.app`), and publishes the
   GitHub Release with notes written by `tools/release-notes.ps1`: that version's CHANGELOG section if it is short,
   else only its summary with a link to the whole section (the releases page folds a body after 10,000 characters,
   and 0.8.2's page lost its sponsors that way), GitHub's list of merged pull requests under it,
   and the support buttons and supporters at the end: the public GitHub sponsors, read from GitHub's API, and
   README › Thanks, where Buy Me a Coffee supporters are added by hand under **Sponsors**. If the run's own token
   can't read sponsors (the log warns), a `SPONSORS_TOKEN` secret holding a classic token with no scopes can.
   Windows and Linux must build; if only the macOS job fails, the release still goes out, without the Mac zip.
   Before publishing, it writes `update.json` (each archive's name, address, size and SHA-256) and signs it with the
   `UPDATE_SIGNING_KEY` secret as `update.json.minisig`, then checks that signature against the key the app has
   compiled in (`crates/nexus-update/src/minisign.pub`); without the secret, or with another key, the release stops
   there.
6. Check it without credentials (the repo is public):
   `https://api.github.com/repos/uruskan/EliteNexus/releases/latest`, and that
   `https://github.com/uruskan/EliteNexus/releases/latest/download/update.json` names the new version: that's what
   every copy already out reads.

**Updates are a promise to every version already out.** Each one reads `releases/latest/download/update.json` (a beta,
the releases' feed and that release's `update.json`) and checks its signature with the key it was built with. So every
release carries both files, the manifest's fields are only ever added to, never renamed or removed (`schema` goes up
only for a format old versions can't read; they then send commanders to the release page), and the archives stay
`EliteNexus-v<version>-<platform>.zip` or `.tar.gz` with the program at the root or in one folder. The secret key is
in the repository's secrets and in the maintainer's offline backup, nowhere else: a new key (`update_sign keygen`)
means every version out refuses releases signed with it, so make one only to replace a lost or leaked key, and say in
the release notes that this release has to be downloaded by hand.

**Betas** follow the same steps with a hyphenated version: `0.6.0-beta.1` in `Cargo.toml`, `## [0.6.0-beta.1] -
YYYY-MM-DD` in the changelog, tag `v0.6.0-beta.1`. The workflow publishes it as a pre-release, which GitHub never marks
"Latest": the website and README keep offering the last stable version, and testers get the pre-release's own page
(check it at `.../releases/tags/v0.6.0-beta.1`). Fixes go under "Unreleased" as usual and ship as `beta.2`. For the
stable release, merge the beta sections into one `## [x.y.z]` section. Betas don't go to winget.

A local release build: `tools\build-release.ps1` installs into `dist\EliteNexus`, or stages `EliteNexus.new.exe`
while the app runs (`Update-EliteNexus.cmd` swaps it in), and writes `dist\EliteNexus-vx.y.z-windows-x64.zip`. It
never touches `nexus-data`.

## Open decisions

* `GalaxyOptions::all_eddn_bodies` (keep every landable EDDN body, not just biology and valuable worlds) is off.

## Ideas queue

* A panel showing exactly what the Ask assistant can see and do, built from its tool list.
* Retake the README screenshots of Exobiology and Navigation: they predate 0.2.2's tabs. They were made from a
  replay of a real exobiology landing (`cargo run --release -p nexus-journal --example replay`). The replay writes
  only the journal: the sampling radar takes each sample's position from `Status.json` (latitude and longitude at the
  `ScanOrganic`), and the route comes from `NavRoute.json`, so a retake has to write those next to the journal too.
* A copy button next to every system name (a Reddit user's request, 0.4.0 launch thread; Inara has one). Click-to-copy
  already exists on Market, Exploration, Exobiology, Engineering, Colonisation, Galaxy map and Navigation, but it
  is invisible (a plain label with a tooltip) and each page calls `ctx.copy_text` by hand. Missing entirely: the
  Dashboard Activity feed, because `FeedItem` (`nexus-model/src/state.rs`) keeps the system name only inside `text`;
  give it a `system: Option<String>`. Plan: one shared `widgets::system_name` (name plus a copy icon, "Copied"
  flash), used on every page that shows a system; then say so in `docs/USER_GUIDE.md` and `CHANGELOG.md`. Check
  Stats, Missions, BGS, Carrier and Mining too.
* On-foot farming guide, installer. The surface compass's first version is in; its glide and write-rate figures wait
  for a recorded descent (`--record-status`, CONTRIBUTING.md).
