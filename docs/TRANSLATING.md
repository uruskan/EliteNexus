# Translating the interface

This page is for anyone translating Elite Nexus into another language. It records what a full
translation run actually needed: where the text lives, which parts of the kit to route through a
catalogue, how to check the result, and the traps that cost the most time.

The Russian fork ([Nexus RU](https://github.com/AdmiralMops/EliteNexusRu)) is the worked example;
its conventions are the ones described here.

## The shape of the job

Strings are not all the same kind, and each kind needs different handling:

| Kind | Where it comes from | How to translate |
|---|---|---|
| Interface text | literals in `crates/nexus-app/src/pages/**` and `widgets.rs` | a catalogue keyed by the English text, filled at draw time |
| Counted and formatted text | `format!`/`tr!` with arguments | a template per string, one per plural form |
| Game vocabulary | `data/fdevids/*.csv`, `engineering.json`, journal `*_Localised` | a separate vocabulary table, looked up at draw time |
| Sentences the model builds | `nexus-model` (journal feed, location lines) | a hook the model calls; the app answers with the sentence |
| Game names | systems, stations, ships, modules, Latin species names | leave as the game writes them |

Rough size of a full run, measured on this repository: about 2 600 UI rows, 560 vocabulary rows,
and roughly 40 places in the code that draw text without asking a catalogue.

## Catalogue

A catalogue is a `key<TAB>translation` file, compiled into the binary. Keys are the English text
itself, so wrapping a string needs no invented identifier, and a missing row falls back to English.

```
Buy<TAB>Купить
{} jumps<TAB>{} прыжок<TAB>{} прыжка<TAB>{} прыжков
```

Two rules keep the catalogue honest, and both are enforced by tests:

* placeholders must survive (`{}` count and order), and
* a row that changes nothing is rejected as noise: do not translate `Powerplay` into `Powerplay`.

Counted nouns need three forms in languages like Russian. Put them in a plural table and let one
helper pick the form for a number; then every `1 / 3 / 11` reads correctly without per-call code.

## Draw paths

The single biggest time sink is that **not every widget goes through the catalogue**. Wrapping a
literal in `t()` helps only where that literal is what gets drawn. The kit has helpers that take
text and helpers that paint it themselves; both exist, and each page may also have a local one.

What to look at, in order:

1. `crates/nexus-app/src/widgets.rs` — cards, rows, tables, badges, segments, figures, tiles,
   charts, inputs. Route text through the catalogue inside these helpers, not at every call site:
   one change then covers every page that uses the helper.
2. `crates/nexus-app/src/pages/<page>.rs` — page-local helpers (`planner_cards`, `fact_row`,
   `share_list`, `key_figures`, `legend_of`, `ground_cell` and the like). These are the ones that
   silently keep English.
3. Direct `role::X.text(...)` / `LayoutJob::single_section(...)` / `Label::new(...)` calls. Grep for
   them; a screen that stays English while the catalogue has the row nearly always means one of
   these.

A practical map, from the Russian run:

| Helper or site | Drew text directly? | Where it was fixed |
|---|---|---|
| `card`, `kv_list`, `facts`, `th`, `badge`, `chip_toggle` | yes | `widgets.rs`, once |
| `StatTile`, `StatStrip`, `figure`, `legend_of`, `share_list` | yes | `widgets.rs` / `charts.rs` |
| `segments`, `pill`, `status_dot` | yes | `widgets.rs` |
| `planner_cards`, `fact_row`, `ground_cell`, `key_figures` | yes | the page file |
| `number_field` suffix (`" ly"`) | yes | `widgets.rs` (mind the leading space) |
| table cells that take a name from data | yes | wrap with the vocabulary lookup |

## Vocabulary

Game vocabulary is data, not interface text: commodities, materials, modules, station kinds, ranks,
system states, economies. Two sources:

* the game's own journal fields (`Name_Localised`, `Type_Localised`, …) — the authoritative wording,
  collected by reading the journals a commander already has;
* the CSVs in `data/fdevids` for the symbol → English name mapping, so the key is the same string the
  database and the live feed use.

Translate at draw time only. The name stays a key in every comparison, query and upload; a display
lookup is one function call where the text is painted.

Mixed names are the symptom to watch for: a module shown as `4A Guardian Hybrid Энергоустановка`
means a long name was replaced word by word and one of its parts had no entry. Put longer names
before shorter ones in such a table.

## Sentences the model builds

Journal lines ("Docked at … in …", "Jumped N ly to …", "Bought …") are built while parsing events,
not while drawing. Add a hook the model calls with its parts and let the interface answer with the
finished sentence; if the interface has no answer, the model keeps English. This keeps `nexus-model`
free of UI dependencies and covers the journal page, the overlay and the AI tools at once.

## Verification

* **Compile check** after a small edit: seconds.
* **App tests**: a page's own assertions run in English and must keep passing; that is why the
  catalogue falls back rather than returning a placeholder.
* **Screenshots**: `tools/dev/shot.ps1 -Page Settings -Width 1400 -Height 1000 -Language ru`
  renders a page without touching the commander's settings, and writes a layout dump next to the
  image. Use absolute paths for `-File` and `-Exe`; the page selector takes the internal page id.
* **A screenshot after every batch** is what catches the "row is in the catalogue, screen is still
  English" case; reading the catalogue is not evidence.

Two traps worth writing down:

* when only the catalogue file changes, build systems may consider the binary up to date — touch
  the catalogue files before a release build;
* release folders built locally must not be committed; keep them ignored.

## Release and updates

The update check reads a manifest from the release page and verifies its signature against a public
key compiled into the program. A fork that publishes its own releases needs its own key pair: the
public half in the repository, the secret half kept offline. A new key means already shipped
versions refuse the releases it signs, so replace one only deliberately.

Order of a release: build the archives, write the manifest for the tag, sign it, verify it, then
upload the archives, the manifest and the signature together.
