# Contributing to Elite Nexus

This page is for anyone who wants to build Elite Nexus from the source, report a bug well, or change the code. If you
just want to use the app, the [README](README.md) and the [user guide](docs/USER_GUIDE.md) are for you.

## Building from source

Use stable Rust from [rustup.rs](https://rustup.rs). On x64 Windows (MSVC) and x64 Linux (GNU), the build also
uses a C++17 compiler (Visual Studio C++ Build Tools or g++) to embed the Piper and Vosk workers. Building does
not download speech models. See [Voice](docs/USER_GUIDE.md#voice) for Linux playback and microphone requirements.

```sh
cargo run -p nexus-app                 # debug build, started right away
cargo build --release -p nexus-app     # target/release/EliteNexus (EliteNexus.exe on Windows)
```

* **macOS**: `tools/macos/build-app.sh` builds and packs `target/macos/Elite Nexus.app` and a zip of it (it needs
  Xcode's Command Line Tools); `--install` also copies the app to Applications. Releases carry an Apple Silicon build
  only, so this is how an Intel Mac gets the app.
* **Windows, a release build for yourself**: `tools\build-release.ps1` installs into `dist\EliteNexus`, or stages
  `EliteNexus.new.exe` while the app runs (`Update-EliteNexus.cmd` swaps it in once the app is closed).
  `Start-EliteNexus.cmd` starts that copy, building it first when there is none. Neither touches `nexus-data`.
* Every build keeps its data (settings, galaxy database, logs) in `nexus-data` next to its own executable, so a debug
  build (`target/debug/nexus-data`) never shares anything with the copy you play with. On macOS the app bundle keeps
  it in `~/Library/Application Support/EliteNexus` instead, and `ELITE_NEXUS_HOME` points any build at another folder.

## Command-line options

| Option | What it does |
|---|---|
| `--page <name>` | Start on a sidebar page (`Dashboard`, `Exploration`, `Exobiology`, `Navigation`, `Market`, `Settings`, …), or on `Kit`, the UI kit: every token and component of `docs/DESIGN.md` with sample data, not in the sidebar (`--tab colour`, `type`, `space`, `components`, `choosing`, `data`, `tables`, `messages`, `charts`, `patterns`, `filters`). |
| `--tab <name>` | Open a tab on that page: Market sections (`abnormal`, `database`, …), the whole-galaxy map (`galaxy`), Exploration's `find`, `history` and `unsold`, Exobiology › Find planets (`untouched`, `known`), Fleet › Where to buy (`buy`), Mining › Where to mine (Rhino) (`where`, `where:<material>` such as `where:Monazite`, `where-route`) and Ring hotspots (`hotspots`), Navigation's planners (`carrier`, `exact`, `neutron`; `route-carrier` plots a route for your ship to your carrier on the first frame), HUD & cockpit's `glare` and `cockpit`, or a HUD colours preset to start from (`mocha`, `royalpurple`, …), with `,hue:<degrees>` setting the Colour slider on top of it (`mocha,hue:120`; 0 to 360). |
| `--journal-dir <dir>` | Read another journal folder (a test run; it never uploads). |
| `--mute` | No voice. |
| `--record-status` | The surface compass's recorder: append every Status.json the app reads, with when it was read (`received_ms`), to `status-recording.jsonl` in the data folder, one JSON object per line. For measuring the compass's unmeasured constants on a real descent; never in a screenshot run. The file grows about 1 kB a second while flying: delete it when done. |
| `--demo` | Add a sample Ask conversation, an alert banner, sample alerts in the alert history and ten minutes of the toolbar's EDDN trend line (for screenshots); with `--tab bell` the history is open, the list under the toolbar's bell. |
| `--overlay <moment>` | The overlay with sample content: the main window shows the moment compact and expanded, see-through, as its own window (see-through off) and in VR's panel, and (except in a screenshot run) the overlay's own window turns between the two every four seconds. Moments: `jump`, `hyperspace`, `route`, `arrival`, `fss`, `bio`, `approach`, `approach-trade`, `sampling`, `close`, `mining`, `trade`, `trade-unlisted`, `idle`, `docking`, `docked`, `station`, `carrier`, `cooldown`, `carriers`, `two`, `two-cooldown`, `alert`, `quiet`, `cg-vouchers`, `cg-ending`, `cg-reward`, and the surface compass's `compass-arrive`, `compass-far`, `compass-drop`, `compass-glide`, `compass-low`, `compass-landed`, `compass-srv`, `compass-foot`, `compass-return`, `compass-stale`, `compass-taxi` (AGENTS.md says what each shows). |
| `--screenshot <png> [--shot-delay <s>] [--size <w>x<h>]` | Render the page off-screen after loading, save the PNG and exit. The window is never visible and nothing is uploaded. `--size 1000x760` checks a narrow layout (the size is in points: on a display scaled above 100 % the PNG comes out that much larger, with the same layout, and `tools\dev\shot.ps1` says so); `--shot-delay 8` or more waits for the galaxy image or a Spansh search (5 to 20 s). |
| `--install-desktop` / `--uninstall-desktop` | Linux only: add Elite Nexus and its icon to the desktop's app menu, or take it out. |
| `--no-layer-shell` | Linux Wayland only: keep the overlay as a regular window instead of using `wlr-layer-shell`. |
| `--xwayland-overlay` | Linux Wayland only: force the overlay to run in the isolated XWayland helper process (should not be normally needed - used for testing or forcing the GNOME fallback on other Wayland desktops). |
| `--updated <version>` | Given by an update's Restart now to the new copy: it waits up to 15 seconds for the old copy to let go of the instance lock, says it was updated from that version, and skips the support card. |

The images in `docs/screenshots/` were made this way, e.g.
`EliteNexus.exe --page market --tab abnormal --screenshot docs\screenshots\market.png --shot-delay 8 --mute`. Check a
narrow (1000 px) and a wide window whenever a layout changes.

## Checks

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI (`.github/workflows/ci.yml`) runs both on `windows-latest`, `ubuntu-latest` and `macos-latest` for every push to
`main` and every pull request; keep them green. Tests that need the internet are `#[ignore]`d:
`cargo test -p nexus-app untouched -- --ignored --nocapture`. The Spansh planners can be exercised live with
`cargo run -p nexus-spansh --example smoke -- --only riches,exobio` (all steps without `--only`).

For the optional voice downloads on Windows or Linux x64, point ELITE_NEXUS_HOME at a new, empty test
directory and run `cargo test -p nexus-app package_roundtrip -- --ignored --test-threads=1`. The tests
install and remove both packages. They require internet access and do not open the microphone.

## Developer tools

Each crate ships examples that work on your own journals and database:

| Command | What it does |
|---|---|
| `cargo run --release -p nexus-journal --example scan_journals` | Parse statistics over your journal folder. |
| `cargo run --release -p nexus-model --example summary` | Everything the model knows about your commander. |
| `cargo run --release -p nexus-journal --example replay -- <journal> <dir> [speed]` | Replay a journal into a folder to simulate a live session. |
| `cargo run --release -p nexus-model --example predictions` | Exobiology predictions compared with what you actually sampled. |
| `cargo run -p nexus-model --example status_recording -- <status-recording.jsonl>` | What a `--record-status` recording says about the surface compass's estimates: how often the game wrote Status.json in each phase, the smallest position step, the longest gap, and the altitude, speed and length of the glide. |
| `cargo run --release -p nexus-uplink --example validate` | Every upload your journals would produce, checked against the EDDN schemas. Sends nothing. |
| `cargo run --release -p nexus-galaxy --example seed_journal -- <db>` | Build a galaxy database from your journals. |
| `cargo run -p nexus-eddn --example live -- <db> <seconds>` | Watch the live EDDN feed flow into a database. |
| `cargo run --release -p nexus-galaxy --example perf_audit -- <db copy> --list` | Time every search of the galaxy database on a **copy** of one (it opens the writer; `--writes` changes prices): plans, rows walked, megabytes read, the write path. `tools\dev\perf-audit.ps1` runs it one test per process, cold or cached, several times, and notes the PC's load before each run. |
| `cargo run --release -p nexus-journal --example synth_journals -- <dir> [events]` | Write a made-up explorer's journals of any length, for measuring start-up, memory and frame times. |
| `cargo run --release -p nexus-model --example sizes [-- <journal dir>]` | What the model keeps in memory per record, and how many records a journal folder makes. |
| `powershell -File tools\dev\perf-app.ps1 -Exe <exe> -DataDir <folder> -JournalDir <folder> -Page Market` | Run the app off-screen on one page with a data folder of your own and sample its memory and CPU. |
| `cargo run -p nexus-update --example update_sign -- manifest <dir> <tag> <date>` | Write a release's `update.json` for the archives in `<dir>`; `sign <file>` signs it with the key in `UPDATE_SIGNING_KEY`, `verify <file>` checks it against the key the app has built in (the release workflow runs all three), `keygen <dir>` makes a new key (only to replace a lost or leaked one: every version already out refuses releases signed with another). |

**Testing updates.** `ELITE_NEXUS_UPDATE_URL` points a build at a folder (or an address) holding `update.json`,
`update.json.minisig`, the archives it names and optionally a `CHANGELOG.md`, instead of GitHub; the signature is still
checked against the built-in key, so sign the test manifest with `update_sign`. With the variable set even a debug build
checks by itself; it installs only from a release build outside a `target` folder (copy `EliteNexus.exe` elsewhere),
and never in a test run. `--tab update` (and `update-blocked`, `update-download`, `update-ready`, `update-failed`,
`update-notes`, `updated`) shows the banner's states in a screenshot; with `--page Settings`, the About rows too.

## How it stays fast

Elite Nexus ships as one Rust executable with a GPU-rendered interface (egui/wgpu). The optional Piper and Vosk
features run embedded C++ workers in separate processes. Measured on one development PC:

| | Elite Nexus |
|---|---|
| Full journal history load | **~40–60 ms** for 16.5k events (parallel parse, ~260 MB/s, 600k events/s); EDDiscovery takes minutes on big histories |
| Live latency | journal + Status.json polled every **100 ms** (no missed writes, no notification lag) |
| Market data | **direct EDDN firehose** (~550 msgs/min) into a local SQLite database: prices the moment any commander docks, before websites ingest them |
| Market queries | best price within 50 ly in **~1 ms**, galaxy-wide best price 0.2 ms, trade routes in 8–22 ms on an 80k-station / 4.4M-price database |
| Startup to usable | about one second |

Keep it that way: long work (parsing, database queries, HTTP) runs off the UI thread and is polled each frame, and
the galaxy database has one writer thread with pooled readers. `docs/ARCHITECTURE.md` describes the crates and threads.

## Reporting a bug

Open a [GitHub issue](https://github.com/uruskan/EliteNexus/issues) (questions and ideas go to
[Discussions](https://github.com/uruskan/EliteNexus/discussions)) with:

* the version (Settings › About), your OS, and how the game runs there (natively, Proton, Wine, CrossOver, Whisky);
* what you did, what you expected and what happened;
* `nexus.log` and, if the app closed unexpectedly, `crash.log`, both from the data folder (Settings › About › Data
  folder › Open). Neither is sent anywhere by itself.

What works on Linux and what doesn't yet is collected in [discussion #17](https://github.com/uruskan/EliteNexus/discussions/17).

## Sending changes

* Read [AGENTS.md](AGENTS.md) first: the conventions (no `unwrap()` on external data, `#[serde(default)]` on external
  structs, UI text that says where data comes from and what it can't show, limits that are real, uploads that stay
  opt-in), the build and UI checks, commits and releases.
* Keep pull requests to one logical change. Commit subjects are imperative and about 70 characters, often "Area: what
  changed"; the body says what and why in plain words.
* When behaviour changes, update `docs/USER_GUIDE.md` and `CHANGELOG.md` (under "Unreleased") in the same commit. The
  user guide is compiled into the in-app assistant's knowledge base, so it has to stay true. The website in `site/`
  and its `llms.txt` describe features too.
* Build pages from `widgets.rs` and `theme.rs` (no raw egui styling, no text below 12 pt), and check the UI with a
  screenshot run at a narrow and a wide size.
* Don't run `cargo fmt` over the workspace: much of the code is hand-formatted with long lines. Match the surrounding
  style.
* Never commit `nexus-data`, databases, logs or keys (`.gitignore` covers them; don't force-add).
* Before touching an integration, read its spec in `docs/research/` (EDDN, EDSM, Inara, CAPI, Spansh, the journal,
  engineering, exploration, HUD colours and cockpit lights). The live EDDN service differs from its GitHub docs, for
  one.
* Contributions are licensed under GPL-3.0-or-later like the rest of the code, with the same additional terms on
  origin and the name ([LICENSE-ADDITIONAL-TERMS.md](LICENSE-ADDITIONAL-TERMS.md)): by sending a change you agree
  that they cover it too. Data taken from community sources is credited in [NOTICE.md](NOTICE.md); add a row there
  when you bring in more.

## Releases

Pushing a tag such as `v0.7.2` runs `.github/workflows/release.yml`: it builds the Windows exe, the Linux binary (on
Ubuntu 22.04, so the binary starts on older distributions) and the Apple Silicon Mac app, packs each with the README,
NOTICE, licence and user guide, and publishes a GitHub Release with that version's `CHANGELOG.md` section as the notes,
and `update.json` with its signature, which the app reads to offer the release as an update. A hyphenated version
(`v0.8.0-beta.1`) becomes a pre-release. The steps are in AGENTS.md › Releases.

## Accounts and APIs

* **Inara** only accepts whitelisted app names; it approved "Elite Nexus" on 2026-10-13, so a user's personal API key
  is all sync needs. It sends no `isBeingDeveloped`: test runs never upload, so what it sends is live play. Use an
  Inara test account for development work that has to upload; see `docs/research/inara.md`.
* **Frontier Companion API (CAPI)** needs a client ID approved by Frontier (`docs/research/capi.md`). Not supported
  yet; the journal provides almost everything.
* **EDDN** uploads are validated against the schemas in `docs/research/eddn-schemas/` and must stay strictly
  compliant: `cargo run --release -p nexus-uplink --example validate` checks every message your journals would send.

## Where things are

* `AGENTS.md`: working rules for this repository.
* `docs/ARCHITECTURE.md`: crates, threads, the design system, code conventions.
* `docs/USER_GUIDE.md`: every page explained (also the in-app assistant's knowledge).
* `CHANGELOG.md`: what changed in each release.
* `site/`: the website, published to GitHub Pages by `.github/workflows/pages.yml`, with `llms.txt` for AI assistants;
  `tools/site/` builds and checks it.
* `docs/research/`: verified specs for every integration, and a feature matrix of the tools Elite Nexus replaces.
* `NOTICE.md`: third-party data and fonts, with their licences.
