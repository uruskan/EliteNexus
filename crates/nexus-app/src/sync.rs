//! Uploads to EDDN / EDSM / Inara / EDAstro: forwards the core's live events to `nexus-uplink`.
//!
//! Only live events ever reach this (the history load never does), and every service stays off
//! until the user enables it in Accounts & sync.

use crate::core::{Core, EventContext, LiveMsg, Phase};
use crate::secrets;
use crate::settings::Accounts;
use crossbeam_channel::Receiver;
use nexus_model::Model;
use nexus_uplink::{EdsmCredentials, InaraCredentials, KeyService, KnownCommander, Uplink, UplinkConfig, UplinkStatus, UploadContext};
use nexus_journal::{LineSource, RawEvent};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub struct SyncService {
    /// None for test runs: the uplink is never started, so its persisted queues are not touched.
    uplink: Option<Arc<Uplink>>,
    applied: UplinkConfig,
    /// Send the current session's profile to Inara once the journal history is loaded.
    inara_due: bool,
    /// How many commanders the uplink was last told of (None: not yet, the journals are still being read).
    told: Option<usize>,
    /// A core was followed before: the next one's lines may be another commander's (see `attach`).
    attached: bool,
}

/// The commanders the journals hold, for the uplink to tell whose EDSM account and Inara key is whose.
/// Each carries what tells two of one name apart on Accounts & sync (when last played, in which ship): never the FID.
/// The commanders the switcher lists ([`Model::listed`]: a name the journals only mention, never followed by a game, is
/// none), but Legacy profiles: nothing of Legacy is uploaded, so it's never an account's owner nor a second commander
/// to choose from (and its ship and last game must not stand for the live commander's).
pub fn known_commanders(m: &Model) -> Vec<KnownCommander> {
    m.listed()
        .into_iter()
        .map(|(_, gs)| gs)
        .filter(|gs| !gs.cmdr.legacy)
        .map(|gs| {
            let mut note = Vec::new();
            if gs.last_event.0 > 0 {
                note.push(format!("last played {}", gs.last_event.to_iso().get(..10).unwrap_or_default()));
            }
            if let Some(ship) = gs.fleet.current() {
                note.push(ship.display_name());
            }
            KnownCommander::new(&gs.cmdr.name, &gs.cmdr.fid).with_note(note.join(" · "))
        })
        .filter(|k| !k.name.is_empty() || !k.fid.is_empty())
        .collect()
}

impl SyncService {
    pub fn start(core: &Core, acc: &Accounts, data_dir: &Path, rt: &tokio::runtime::Handle) -> SyncService {
        let cfg = config(acc);
        let uplink = Arc::new(Uplink::new(cfg.clone(), data_dir, rt));
        let inara_due = cfg.inara_enabled();
        let mut sync = SyncService { uplink: Some(uplink), applied: cfg, inara_due, told: None, attached: false };
        sync.attach(core);
        sync
    }

    /// No uploads at all (screenshot / replay runs).
    pub fn disabled() -> SyncService {
        SyncService { uplink: None, applied: UplinkConfig::default(), inara_due: false, told: None, attached: false }
    }

    /// Call every frame: once the journal history has been read, tells the uplink which commanders it holds (again
    /// when one is added), and brings the Inara profile up to date when it is due (at start-up and when sync is
    /// switched on or the key changes).
    pub fn tick(&mut self, core: &Core) {
        let Some(u) = &self.uplink else { return };
        if !matches!(core.status.read().phase, Phase::Live) {
            return;
        }
        {
            let m = core.model.read();
            // By the list, not the model's states: a commander's first game lists them without a new state.
            let n = m.listed().len();
            if self.told != Some(n) {
                self.told = Some(n);
                u.set_commanders(known_commanders(&m));
            }
        }
        if !self.inara_due {
            return;
        }
        self.inara_due = false;
        let events = current_session(core);
        if events.is_empty() {
            return;
        }
        let ctx = upload_context(&EventContext::capture(&core.model.read()));
        u.sync_inara_profile(events, &ctx);
    }

    /// Asks Inara again who the key belongs to.
    pub fn check_inara(&self) {
        if let Some(u) = &self.uplink {
            u.check_inara();
        }
    }

    /// Accounts & sync: `service`'s key uploads for the commander called `cmdr` from now on, or (None) is decided
    /// again from scratch.
    pub fn choose_commander(&self, service: KeyService, cmdr: Option<&str>) {
        if let Some(u) = &self.uplink {
            u.choose_commander(service, cmdr);
        }
    }

    /// Follows a (re)started core. The previous forwarder ends when its core stops.
    pub fn attach(&mut self, core: &Core) {
        if let Some(u) = &self.uplink {
            // A restarted core reads the journals again: tell the uplink once they are.
            self.told = None;
            // Another journal folder (or the same read again): its first lines may be another commander's, mid-session,
            // with nothing before them that says so. The uplink forgets the session it followed before they come.
            let reset = std::mem::replace(&mut self.attached, true);
            forward(core.subscribe(), core.model.clone(), u.clone(), reset);
        }
    }

    /// Call after the account settings changed (decrypts the keys, so not every frame).
    pub fn apply(&mut self, acc: &Accounts) {
        let Some(u) = &self.uplink else { return };
        let cfg = config(acc);
        if cfg != self.applied {
            // Switched on, a new key, or resumed after a pause: the profile is brought up to date.
            let inara_key = |c: &UplinkConfig| c.inara_credentials().map(|i| i.api_key.clone());
            if cfg.inara_enabled() && (!self.applied.inara_enabled() || inara_key(&cfg) != inara_key(&self.applied)) {
                self.inara_due = true;
            }
            u.set_config(cfg.clone());
            self.applied = cfg;
        }
    }

    pub fn status(&self) -> UplinkStatus {
        self.uplink.as_ref().map(|u| u.status()).unwrap_or_default()
    }

    pub fn any_enabled(&self) -> bool {
        self.applied.any_enabled()
    }

    /// Sends what is batched now (rate limits still apply; the rest stays queued on disk).
    pub fn flush(&self) {
        if let Some(u) = &self.uplink {
            u.flush();
        }
    }
}

/// The current game session (its Fileheader/LoadGame to now) as raw events. Each journal file is
/// read once and sliced by the index offsets.
fn current_session(core: &Core) -> Vec<RawEvent> {
    let idx = core.index.read();
    let (Some(load), Some(header)) = (idx.id_of("LoadGame"), idx.id_of("Fileheader")) else {
        return Vec::new();
    };
    let Some(li) = idx.entries.iter().rposition(|e| e.name == load) else {
        return Vec::new();
    };
    let start = idx.entries[..li].iter().rposition(|e| e.name == header && e.file == idx.entries[li].file).unwrap_or(li);
    let mut files: HashMap<u32, Vec<u8>> = HashMap::new();
    idx.entries[start..]
        .iter()
        .filter_map(|e| {
            let bytes = files.entry(e.file).or_insert_with(|| idx.files.get(e.file as usize).and_then(|p| std::fs::read(p).ok()).unwrap_or_default());
            let line = bytes.get(e.offset as usize..(e.offset as usize + e.len as usize))?;
            RawEvent::new(String::from_utf8_lossy(line).trim_end(), LineSource::default())
        })
        .collect()
}

/// With `reset`, the uplink forgets the session it followed before this core's first live message: sent from here, not
/// when the core starts, so that it comes after anything the previous core's forwarder was still handing over (the
/// first live message follows the journal history's load, long after the old core stopped).
fn forward(rx: Receiver<LiveMsg>, model: Arc<RwLock<Model>>, uplink: Arc<Uplink>, mut reset: bool) {
    let spawned = std::thread::Builder::new().name("nexus-sync".into()).spawn(move || {
        let mut told = None;
        // Watcher order is preserved (EDSM swaps Cargo/ShipLocker events for their companion files).
        for msg in rx {
            if std::mem::take(&mut reset) {
                uplink.reset_session();
            }
            // Live events come after the history is read: the model holds every commander. The uplink hears of them
            // before the first event and of a new one before its first event, so it never has to guess (`tick` also
            // tells it, for when the game isn't running).
            let n = model.read().listed().len();
            if told != Some(n) {
                told = Some(n);
                uplink.set_commanders(known_commanders(&model.read()));
            }
            match msg {
                LiveMsg::Event(e, c) => uplink.on_event(&e, &upload_context(&c)),
                LiveMsg::Companion(cmp, c) => uplink.on_companion(&cmp, &upload_context(&c)),
                LiveMsg::OtherGame(live) => uplink.set_two_games(live),
            }
        }
    });
    if let Err(e) = spawned {
        tracing::error!("sync: cannot start the forwarding thread: {e}");
    }
}

fn upload_context(c: &EventContext) -> UploadContext {
    UploadContext {
        cmdr: c.cmdr.clone(),
        fid: c.fid.clone(),
        game_version: c.game_version.clone(),
        game_build: c.game_build.clone(),
        horizons: c.horizons,
        odyssey: c.odyssey,
        system_name: c.system_name.clone(),
        system_address: c.system_address,
        star_pos: c.star_pos,
        market_id: c.market_id,
        station_name: c.station_name.clone(),
        ship_id: c.ship_id,
        is_beta: nexus_uplink::json::is_beta_version(&c.game_version),
        crewing: c.crewing,
        game_mode: c.game_mode.clone(),
    }
}

/// The uplink configuration for the user's choices (keys decrypted here, never logged).
pub fn config(acc: &Accounts) -> UplinkConfig {
    UplinkConfig {
        eddn: acc.eddn_upload,
        eddn_test_mode: acc.eddn_test_mode,
        eddn_paused: acc.eddn_paused,
        edsm: acc.edsm_enabled.then(|| EdsmCredentials {
            commander_name: acc.edsm_commander.trim().to_string(),
            api_key: secrets::open(&acc.edsm_api_key),
        }),
        edsm_paused: acc.edsm_paused,
        inara: acc.inara_enabled.then(|| InaraCredentials { api_key: secrets::open(&acc.inara_api_key) }),
        inara_paused: acc.inara_paused,
        edastro: acc.edastro_enabled,
        edastro_paused: acc.edastro_paused,
        ..UplinkConfig::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_upload_nothing() {
        let s = crate::settings::Settings::default();
        assert!(!config(&s.accounts).any_enabled());
    }

    #[test]
    fn edsm_needs_name_and_key() {
        let acc = Accounts { edsm_enabled: true, edsm_commander: "Jameson".into(), ..Default::default() };
        assert!(!config(&acc).edsm_enabled(), "no key yet");
        let acc = Accounts { edsm_api_key: secrets::seal("k"), ..acc };
        assert!(config(&acc).edsm_enabled());
    }

    /// The header's button pauses every service that's on, and resumes them; one that's off isn't touched.
    #[test]
    fn pause_every_upload_that_is_on() {
        let mut acc = Accounts { eddn_upload: true, edsm_enabled: true, edsm_commander: "Jameson".into(), edsm_api_key: secrets::seal("k"), edastro_enabled: true, ..Default::default() };
        assert_eq!(acc.uploads(), [("EDDN", false), ("EDSM", false), ("EDAstro", false)], "Inara is off");
        acc.pause_uploads(true);
        assert_eq!(acc.uploads(), [("EDDN", true), ("EDSM", true), ("EDAstro", true)]);
        assert!(!acc.inara_paused);
        assert!(!config(&acc).any_enabled(), "nothing is sent");
        acc.pause_uploads(false);
        assert!(config(&acc).edsm_enabled() && config(&acc).eddn_enabled() && config(&acc).edastro_enabled());
    }

    /// A commander who plays the live galaxy and Legacy (one FID), and one who plays Legacy alone: the uplink hears of the
    /// live commander only, with the live profile's ship, so EDSM's and Inara's cards never ask which of two.
    #[test]
    fn legacy_profiles_are_no_upload_owners() {
        use nexus_journal::{raw::scan_line, Event, EventCtx};
        let mut m = Model::default();
        let mut quiet = nexus_model::Alerts::disabled();
        for line in [
            r#"{ "timestamp":"2026-10-01T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
            r#"{ "timestamp":"2026-10-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
            r#"{ "timestamp":"2026-10-02T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
            r#"{ "timestamp":"2026-10-02T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":70, "Loan":0 }"#,
            r#"{ "timestamp":"2026-10-03T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 " }"#,
            r#"{ "timestamp":"2026-10-03T10:00:02Z", "event":"LoadGame", "FID":"F7", "Commander":"Old Timer", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "GameMode":"Solo", "Credits":9, "Loan":0 }"#,
        ] {
            let (ts, name) = scan_line(line).expect("a journal line");
            let ev = Event::parse(name, line).expect("parses");
            m.apply(&EventCtx { ts, name, line, live: false }, &ev, &mut quiet);
        }
        assert_eq!(m.commanders.len(), 3, "the live profile and two Legacy ones");
        let known = known_commanders(&m);
        assert_eq!(known.iter().map(|k| (k.name.as_str(), k.fid.as_str())).collect::<Vec<_>>(), [("Jameson", "F1")]);
        assert!(known[0].note.ends_with("Caspian Explorer"), "the live ship, not Legacy's: {}", known[0].note);
    }

    /// A name the journals only mention (a new commander never loaded) is no second commander for EDSM's or Inara's card
    /// to ask about: the uplink hears of the commanders the switcher lists.
    #[test]
    fn a_commander_never_played_is_no_upload_owner() {
        use nexus_journal::{raw::scan_line, Event, EventCtx};
        let mut m = Model::default();
        let mut quiet = nexus_model::Alerts::disabled();
        for line in [
            r#"{ "timestamp":"2026-10-01T09:00:00Z", "event":"NewCommander", "FID":"F9", "Name":"AsmodeusBlack", "Package":"ImperialBundle" }"#,
            r#"{ "timestamp":"2026-10-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"AsmoBlack", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#,
        ] {
            let (ts, name) = scan_line(line).expect("a journal line");
            let ev = Event::parse(name, line).expect("parses");
            m.apply(&EventCtx { ts, name, line, live: false }, &ev, &mut quiet);
        }
        assert_eq!(m.commanders.len(), 2);
        assert_eq!(known_commanders(&m).iter().map(|k| k.fid.as_str()).collect::<Vec<_>>(), ["F1"]);
    }

    /// Two copies of the game on one PC, through the app's own path (the core reading the journal folder, its model's
    /// context, this module's forwarder, the uplink with a fake transport). Alt Account's game started first and keeps
    /// overwriting the shared files; Jameson's journal is the one followed, and the EDSM account and Inara key are
    /// Jameson's. What reaches EDSM and Inara is Jameson's own, from his journal: his docking with his station, his
    /// cargo as his journal states it; nothing of Alt Account's cargo, station or name, and no market from the shared
    /// Market.json goes to EDDN.
    #[test]
    fn two_games_upload_only_the_followed_journal() {
        use nexus_uplink::transport::simulated_response;
        use nexus_uplink::{HttpResponse, RecordingTransport};
        use std::io::Write;
        use std::time::{Duration, Instant};
        Uplink::use_test_timing();
        let root = std::env::temp_dir().join(format!("nexus-two-games-{}-{}", std::process::id(), nexus_journal::Timestamp::now().0));
        let journals = root.join("journals");
        let data = root.join("data");
        std::fs::create_dir_all(&journals).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let file_alt = journals.join("Journal.2026-12-08T100000.01.log");
        let file_jameson = journals.join("Journal.2026-12-08T100500.01.log");
        let now = || nexus_journal::Timestamp::now().to_iso();
        let line = |body: &str| format!("{{ \"timestamp\":\"{}\", {body} }}\n", now());
        let header = r#""event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
        let load = |fid: &str, name: &str| format!(r#""event":"LoadGame", "FID":"{fid}", "Commander":"{name}", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 ""#);
        let alt_location = r#""event":"Location", "Docked":true, "StationName":"Alt Station", "StationType":"Coriolis", "MarketID":222, "StarSystem":"Alt Prime", "SystemAddress":1234567890123, "StarPos":[10.0,20.0,30.0], "Population":0"#;
        let jameson_location = r#""event":"Location", "Docked":false, "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "StarPos":[220.96875,-124.8125,-12.59375], "Population":0"#;
        std::fs::write(&file_alt, [line(header), line(&load("F2", "Alt Account")), line(alt_location)].concat()).unwrap();
        std::fs::write(&file_jameson, [line(header), line(&load("F1", "Jameson")), line(jameson_location)].concat()).unwrap();
        let append = |path: &std::path::Path, text: String| {
            std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
        };

        // Inara names the key's commander Jameson; everything else answers as the services do.
        let transport = RecordingTransport::new(|r| {
            if r.url != nexus_uplink::inara::API_URL {
                return simulated_response(r);
            }
            let sent: serde_json::Value = serde_json::from_str(&r.body_text()).unwrap_or_default();
            let events: Vec<serde_json::Value> = sent["events"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|e| match e["eventName"].as_str() {
                    Some("getCommanderProfile") => serde_json::json!({"eventStatus": 200, "eventData": {"userName": "Test", "commanderName": "Jameson"}}),
                    _ => serde_json::json!({"eventStatus": 200}),
                })
                .collect();
            Ok(HttpResponse::new(200, serde_json::json!({"header": {"eventStatus": 200}, "events": events}).to_string()))
        });
        let cfg = UplinkConfig {
            eddn: true,
            eddn_test_mode: true,
            edsm: Some(EdsmCredentials { commander_name: "Jameson".into(), api_key: "edsm-key".into() }),
            inara: Some(InaraCredentials { api_key: "inara-key".into() }),
            ..UplinkConfig::default()
        };
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let uplink = Arc::new(Uplink::with_transport(cfg, &data, rt.handle(), transport.clone()));
        let core = Core::start(Some(journals.clone()), || {}, None, Default::default(), Default::default());
        let until = |what: &str, secs: u64, ok: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(secs);
            while !ok() {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        until("the journals to be read", 30, &|| matches!(core.status.read().phase, Phase::Live));
        forward(core.subscribe(), core.model.clone(), uplink.clone(), false);

        // Alt Account's game is still writing: its journal grows. The watcher's first look only notes the sizes, and when
        // that look comes isn't known here: the game writes a line every so often until it is seen.
        let end = Instant::now() + Duration::from_secs(60);
        while !uplink.status().two_games {
            assert!(Instant::now() < end, "timed out waiting for the second game to be seen");
            append(&file_alt, line(r#""event":"Music", "MusicTrack":"Exploration""#));
            let look = Instant::now() + Duration::from_millis(1500);
            while !uplink.status().two_games && Instant::now() < look {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        until("the core to say so", 60, &|| core.status.read().other_game);

        // Jameson docks; Alt Account's game then writes Status.json (in supercruise: not docked), Cargo.json (its own
        // hold) and Market.json (its own station) between Jameson's lines.
        append(&file_jameson, line(r#""event":"Docked", "StationName":"Jameson Station", "StationType":"Coriolis", "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "MarketID":111, "StationEconomies":[], "DistFromStarLS":10.0"#));
        std::thread::sleep(Duration::from_millis(300));
        let t = now();
        std::fs::write(journals.join("Status.json"), format!(r#"{{ "timestamp":"{t}", "event":"Status", "Flags":16, "Flags2":0, "Balance":99999999 }}"#)).unwrap();
        std::fs::write(journals.join("Cargo.json"), format!(r#"{{ "timestamp":"{t}", "event":"Cargo", "Vessel":"Ship", "Count":50, "Inventory":[ {{ "Name":"painite", "Count":50, "Stolen":0 }} ] }}"#)).unwrap();
        append(&file_jameson, format!("{{ \"timestamp\":\"{t}\", \"event\":\"Cargo\", \"Vessel\":\"Ship\", \"Count\":3 }}\n"));
        std::thread::sleep(Duration::from_millis(300));
        let t = now();
        std::fs::write(journals.join("Market.json"), format!(r#"{{ "timestamp":"{t}", "event":"Market", "MarketID":222, "StationName":"Alt Station", "StarSystem":"Alt Prime", "Items":[ {{ "id":1, "Name":"$painite_name;", "Category":"$MARKET_category_minerals;", "BuyPrice":0, "SellPrice":300000, "MeanPrice":250000, "StockBracket":0, "DemandBracket":3, "Stock":0, "Demand":500, "Consumer":true, "Producer":false, "Rare":false }} ] }}"#)).unwrap();
        append(&file_alt, format!("{{ \"timestamp\":\"{t}\", \"event\":\"Market\", \"MarketID\":222, \"StationName\":\"Alt Station\", \"StarSystem\":\"Alt Prime\" }}\n"));
        append(&file_jameson, line(r#""event":"MarketBuy", "MarketID":111, "Type":"gold", "Count":3, "BuyPrice":9000, "TotalCost":27000"#));
        std::thread::sleep(Duration::from_millis(600));
        uplink.flush();
        let posts = |url: &str| transport.requests().into_iter().filter(|r| r.url == url).collect::<Vec<_>>();
        let edsm_events = || -> Vec<serde_json::Value> {
            posts(nexus_uplink::edsm::JOURNAL_URL)
                .iter()
                .flat_map(|p| {
                    let f = nexus_uplink::json::form_urldecode(&p.body_text());
                    let msg = f.iter().find(|(k, _)| k == "message").map(|(_, v)| v.clone()).unwrap_or_default();
                    serde_json::from_str::<Vec<serde_json::Value>>(&msg).unwrap_or_default()
                })
                .collect()
        };
        // Positive waits on what must arrive; the queues keep their order, so once the MarketBuy (Jameson's last line)
        // is out, his Docked and Cargo before it are too.
        until("EDSM to get the MarketBuy", 60, &|| edsm_events().iter().any(|e| e["event"] == "MarketBuy"));
        until("Inara to get the docking", 60, &|| posts(nexus_uplink::inara::API_URL).iter().any(|p| p.body_text().contains("addCommanderTravelDock")));
        // Then a moment for anything that must not go (the other game's) to show if it would.
        std::thread::sleep(Duration::from_millis(500));
        uplink.flush();
        std::thread::sleep(Duration::from_millis(500));

        // EDSM: Jameson's own events, with his station from his journal (Status.json said "not docked").
        let edsm = edsm_events();
        let event = |name: &str| edsm.iter().find(|e| e["event"] == name).cloned().unwrap_or_else(|| panic!("no {name} in {edsm:?}"));
        let buy = event("MarketBuy");
        assert_eq!(buy["_stationName"], "Jameson Station", "{buy}");
        assert_eq!(buy["_marketId"], 111, "{buy}");
        let cargo = event("Cargo");
        assert_eq!(cargo["Count"], 3, "Jameson's cargo as his journal says: {cargo}");
        assert!(cargo.get("Inventory").is_none(), "not the shared Cargo.json: {cargo}");
        assert_eq!(event("Docked")["StationName"], "Jameson Station");
        // Inara: Jameson's batch, his docking.
        let inara: Vec<String> = posts(nexus_uplink::inara::API_URL).iter().map(|p| p.body_text()).collect();
        assert!(inara.iter().any(|b| b.contains("addCommanderTravelDock") && b.contains("Jameson Station") && b.contains("\"commanderName\":\"Jameson\"")), "{inara:?}");
        // Nothing of the other game's, anywhere.
        let everything: Vec<String> = transport.requests().iter().map(|r| r.body_text()).collect();
        for body in &everything {
            for other in ["Alt Account", "Alt Station", "painite", "99999999"] {
                assert!(!body.contains(other), "{other} went out: {body}");
            }
        }
        assert!(posts(nexus_uplink::eddn::UPLOAD_URL).iter().all(|p| !p.body_text().contains("commodity")), "no market from the shared Market.json");
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the uplink reads of the history when it hasn't seen the session's own lines: the crew and the game mode, as
    /// the model has them, in the context every live line carries.
    #[test]
    fn the_context_says_crew_and_game_mode() {
        use nexus_journal::{raw::scan_line, Event, EventCtx};
        let mut m = Model::default();
        let mut quiet = nexus_model::Alerts::disabled();
        let mut feed = |m: &mut Model, line: &str| {
            let (ts, name) = scan_line(line).expect("a journal line");
            let ev = Event::parse(name, line).expect("parses");
            m.apply(&EventCtx { ts, name, line, live: false }, &ev, &mut quiet);
        };
        let ctx = |m: &Model| upload_context(&EventContext::capture(m));
        feed(&mut m, r#"{ "timestamp":"2026-10-01T10:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#);
        assert_eq!((ctx(&m).crewing, ctx(&m).game_mode), (false, None), "before any commander");
        feed(&mut m, r#"{ "timestamp":"2026-10-01T10:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#);
        feed(&mut m, r#"{ "timestamp":"2026-10-01T10:05:00Z", "event":"JoinACrew", "Captain":"Someone Else" }"#);
        assert!(ctx(&m).crewing);
        feed(&mut m, r#"{ "timestamp":"2026-10-01T10:06:00Z", "event":"Shutdown" }"#);
        assert!(!ctx(&m).crewing, "the game's end ends the crew");
        feed(&mut m, r#"{ "timestamp":"2026-10-01T11:00:00Z", "event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#);
        feed(&mut m, r#"{ "timestamp":"2026-10-01T11:00:01Z", "event":"GameModeChange", "GameMode":"Operation" }"#);
        assert_eq!(ctx(&m).game_mode.as_deref(), Some("Operation"), "before the login too");
        feed(&mut m, r#"{ "timestamp":"2026-10-01T11:00:02Z", "event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "gameversion":"4.4.1.1", "build":"r332841/r0 " }"#);
        assert_eq!(ctx(&m).game_mode.as_deref(), Some("Operation"));
    }

    /// Elite Nexus starts while the commander is inside an Operation, through the app's path (the core reading the
    /// journal folder, its model's context, this module's forwarder, the uplink with a fake transport): the history
    /// says so, so a jump made inside it goes nowhere and the uplink says why; once the game says it's back in the main
    /// game, the next jump goes.
    #[test]
    fn a_start_inside_an_operation_uploads_nothing_until_it_ends() {
        use nexus_uplink::transport::simulated_response;
        use nexus_uplink::RecordingTransport;
        use std::io::Write;
        use std::time::{Duration, Instant};
        Uplink::use_test_timing();
        let root = std::env::temp_dir().join(format!("nexus-operation-{}-{}", std::process::id(), nexus_journal::Timestamp::now().0));
        let (journals, data) = (root.join("journals"), root.join("data"));
        for d in [&journals, &data] {
            std::fs::create_dir_all(d).unwrap();
        }
        let now = || nexus_journal::Timestamp::now().to_iso();
        let line = |body: &str| format!("{{ \"timestamp\":\"{}\", {body} }}\n", now());
        let header = r#""event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
        let load = r#""event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
        let inside = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "StarPos":[220.96875,-124.8125,-12.59375], "Population":0, "JumpDist":9.8, "FuelUsed":0.4, "FuelLevel":7.5"#;
        let after = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Sol", "SystemAddress":10477373803, "StarPos":[0.0,0.0,0.0], "Population":22780919531, "JumpDist":9.8, "FuelUsed":0.4, "FuelLevel":7.5"#;
        let file = journals.join("Journal.2026-12-10T100000.01.log");
        std::fs::write(&file, [line(header), line(load), line(r#""event":"GameModeChange", "GameMode":"Operation""#)].concat()).unwrap();
        let append = |text: String| std::fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(text.as_bytes()).unwrap();

        let transport = RecordingTransport::new(simulated_response);
        let cfg = UplinkConfig {
            eddn: true,
            eddn_test_mode: true,
            edsm: Some(EdsmCredentials { commander_name: "Jameson".into(), api_key: "edsm-key".into() }),
            ..UplinkConfig::default()
        };
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let uplink = Arc::new(Uplink::with_transport(cfg, &data, rt.handle(), transport.clone()));
        let core = Core::start(Some(journals.clone()), || {}, None, Default::default(), Default::default());
        let until = |what: &str, ok: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(60);
            while !ok() {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        until("the journals to be read", &|| matches!(core.status.read().phase, Phase::Live));
        forward(core.subscribe(), core.model.clone(), uplink.clone(), false);
        // When the watcher starts following the file isn't known here: the game writes until a line is seen.
        let write_until = |what: &str, text: &dyn Fn() -> String, seen: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(60);
            while !seen() {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                append(text());
                uplink.flush();
                let look = Instant::now() + Duration::from_millis(1500);
                while !seen() && Instant::now() < look {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };
        let eddn_jumps_to = |system: &str| {
            transport
                .requests()
                .iter()
                .filter(|r| r.url == nexus_uplink::eddn::UPLOAD_URL)
                .filter_map(|r| serde_json::from_str::<serde_json::Value>(&r.body_text()).ok())
                .filter(|m| m["message"]["event"] == "FSDJump" && m["message"]["StarSystem"] == system)
                .count()
        };
        let edsm_jumps_to = |system: &str| -> usize {
            transport
                .requests()
                .iter()
                .filter(|r| r.url == nexus_uplink::edsm::JOURNAL_URL)
                .flat_map(|p| {
                    let f = nexus_uplink::json::form_urldecode(&p.body_text());
                    let msg = f.iter().find(|(k, _)| k == "message").map(|(_, v)| v.clone()).unwrap_or_default();
                    serde_json::from_str::<Vec<serde_json::Value>>(&msg).unwrap_or_default()
                })
                .filter(|e| e["event"] == "FSDJump" && e["StarSystem"] == system)
                .count()
        };

        write_until("the jump inside the Operation to be held back", &|| line(inside), &|| uplink.status().held_back == Some(nexus_uplink::session::NOT_MAIN_GAME));
        append(line(r#""event":"GameModeChange", "GameMode":"MainGame""#));
        write_until("the jump after it to go", &|| line(after), &|| eddn_jumps_to("Sol") > 0);
        until("EDSM to get it", &|| {
            uplink.flush();
            edsm_jumps_to("Sol") > 0
        });
        std::thread::sleep(Duration::from_millis(500));
        uplink.flush();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(eddn_jumps_to("Synuefe BR-L c24-23"), 0, "nothing made inside the Operation went to EDDN");
        assert_eq!(edsm_jumps_to("Synuefe BR-L c24-23"), 0, "nor to EDSM");
        assert_eq!(uplink.status().held_back, None);
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Settings › journal folder changed in a run, through the app's path (a core per folder, `attach`'s forwarder):
    /// Jameson played live from the first folder; in the second, Alt Account is mid-session, so his first live line
    /// comes with no Fileheader or LoadGame before it. It goes as his (EDDN names him), and Jameson's EDSM account gets
    /// nothing of it.
    #[test]
    fn another_journal_folder_never_uploads_as_the_last_commander() {
        use nexus_uplink::transport::simulated_response;
        use nexus_uplink::RecordingTransport;
        use std::io::Write;
        use std::time::{Duration, Instant};
        Uplink::use_test_timing();
        let root = std::env::temp_dir().join(format!("nexus-refolder-{}-{}", std::process::id(), nexus_journal::Timestamp::now().0));
        let (folder_a, folder_b, data) = (root.join("a"), root.join("b"), root.join("data"));
        for d in [&folder_a, &folder_b, &data] {
            std::fs::create_dir_all(d).unwrap();
        }
        let now = || nexus_journal::Timestamp::now().to_iso();
        let line = |body: &str| format!("{{ \"timestamp\":\"{}\", {body} }}\n", now());
        let header = r#""event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
        let load = |fid: &str, name: &str| format!(r#""event":"LoadGame", "FID":"{fid}", "Commander":"{name}", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 ""#);
        let jump = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "StarPos":[220.96875,-124.8125,-12.59375], "Population":0, "JumpDist":9.8, "FuelUsed":0.4, "FuelLevel":7.5"#;
        let file_a = folder_a.join("Journal.2026-12-08T100000.01.log");
        let file_b = folder_b.join("Journal.2026-12-08T100500.01.log");
        std::fs::write(&file_a, [line(header), line(&load("F1", "Jameson")), line(jump)].concat()).unwrap();
        std::fs::write(&file_b, [line(header), line(&load("F2", "Alt Account")), line(jump)].concat()).unwrap();
        let append = |path: &std::path::Path, text: String| std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();

        let transport = RecordingTransport::new(simulated_response);
        let cfg = UplinkConfig {
            eddn: true,
            eddn_test_mode: true,
            edsm: Some(EdsmCredentials { commander_name: "Jameson".into(), api_key: "edsm-key".into() }),
            ..UplinkConfig::default()
        };
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let uplink = Arc::new(Uplink::with_transport(cfg, &data, rt.handle(), transport.clone()));
        let mut sync = SyncService { uplink: Some(uplink.clone()), applied: UplinkConfig::default(), inara_due: false, told: None, attached: false };
        let until = |what: &str, ok: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(60);
            while !ok() {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let jumps_by = |who: &str| {
            transport
                .requests()
                .iter()
                .filter(|r| r.url == nexus_uplink::eddn::UPLOAD_URL)
                .filter_map(|r| serde_json::from_str::<serde_json::Value>(&r.body_text()).ok())
                .filter(|m| m["message"]["event"] == "FSDJump" && m["header"]["uploaderID"] == who)
                .count()
        };

        let edsm_jumps = || -> usize { transport.requests().iter().filter(|r| r.url == nexus_uplink::edsm::JOURNAL_URL).map(|r| r.body_text().matches("FSDJump").count()).sum() };
        // When the watcher starts following the file isn't known here: the game writes until a line is seen.
        let write_until = |what: &str, path: &std::path::Path, text: &dyn Fn() -> String, seen: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(60);
            while !seen() {
                assert!(Instant::now() < end, "timed out waiting for {what}");
                append(path, text());
                uplink.flush();
                let look = Instant::now() + Duration::from_millis(1500);
                while !seen() && Instant::now() < look {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };

        // Jameson plays live in the first folder: the uplink sees his LoadGame.
        let core_a = Core::start(Some(folder_a.clone()), || {}, None, Default::default(), Default::default());
        until("the first folder to be read", &|| matches!(core_a.status.read().phase, Phase::Live));
        sync.attach(&core_a);
        write_until("Jameson's jump", &file_a, &|| [line(&load("F1", "Jameson")), line(jump)].concat(), &|| jumps_by("Jameson") > 0);
        until("EDSM to get his jumps", &|| {
            uplink.flush();
            edsm_jumps() == jumps_by("Jameson")
        });
        let his = jumps_by("Jameson");

        // The folder changes: a new core, attached as `after_settings` does. Alt Account jumps, mid-session.
        drop(core_a);
        let core_b = Core::start(Some(folder_b.clone()), || {}, None, Default::default(), Default::default());
        until("the second folder to be read", &|| matches!(core_b.status.read().phase, Phase::Live));
        sync.attach(&core_b);
        write_until("Alt Account's jump, as his", &file_b, &|| line(jump), &|| jumps_by("Alt Account") > 0);
        std::thread::sleep(Duration::from_millis(500));
        uplink.flush();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(jumps_by("Jameson"), his, "only Jameson's own jumps went as his");
        assert_eq!(edsm_jumps(), his, "Jameson's EDSM account got his own jumps only");
        drop(core_b);
        let _ = std::fs::remove_dir_all(&root);
    }
}