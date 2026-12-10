//! End-to-end tests of the running uplink with a recording transport (nothing is sent anywhere).

use super::*;
use crate::config::{EdsmCredentials, InaraCredentials};
use crate::context::ContextTracker;
use crate::json::{form_urldecode, gunzip};
use crate::queue::tests::TempDir;
use crate::transport::{HttpResponse, Method, RecordingTransport, TransportError, simulated_response};
use nexus_journal::{Event, LineSource, WatchMsg, Watcher, WatcherConfig};

const FILEHEADER: &str = r#""event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
const LOADGAME: &str = r#""event":"LoadGame", "FID":"F1", "Commander":"Jameson", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":22, "ShipName":"", "ShipIdent":"AL-11E", "GameMode":"Solo", "Credits":100, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;
const FSDJUMP: &str = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "StarPos":[220.96875,-124.81250,-12.59375], "SystemAllegiance":"Independent", "Population":0, "Body":"Synuefe BR-L c24-23 A", "BodyID":1, "BodyType":"Star", "JumpDist":9.851, "FuelUsed":0.484949, "FuelLevel":7.515051, "Factions":[ { "Name":"Sacra Oculus", "FactionState":"None", "Influence":0.16, "MyReputation":12.5 } ]"#;
const DISCOVERY: &str = r#""event":"FSSDiscoveryScan", "Progress":0.465262, "BodyCount":22, "NonBodyCount":27, "SystemName":"Synuefe BR-L c24-23", "SystemAddress":6406446944978"#;
const MUSIC: &str = r#""event":"Music", "MusicTrack":"Supercruise""#;
const ORGANIC: &str = r#""event":"ScanOrganic", "ScanType":"Log", "Genus":"$Codex_Ent_Stratum_Genus_Name;", "Genus_Localised":"Stratum", "Species":"$Codex_Ent_Stratum_07_Name;", "Species_Localised":"Stratum Tectonicas", "Variant":"$Codex_Ent_Stratum_07_K_Name;", "Variant_Localised":"Stratum Tectonicas - Lime", "WasLogged":false, "SystemAddress":6406446944978, "Body":6"#;

fn live_event(body: &str, ts: Timestamp) -> LiveEvent {
    let line = format!(r#"{{ "timestamp":"{}", {body} }}"#, ts.to_iso());
    let raw = RawEvent::new(&line, LineSource::default()).expect("test line");
    let event = Event::parse(&raw.name, &raw.line).unwrap_or(Event::Other);
    LiveEvent { raw, event }
}

/// How long a test waits for something that must happen: generous, so a slow CI runner under load never fails a test
/// that a fast one passes. Waits end as soon as the condition holds.
const DEADLINE: Duration = Duration::from_secs(30);

/// Polls `cond` until it holds (true) or `DEADLINE` passes (false).
fn until(cond: impl Fn() -> bool) -> bool {
    let end = std::time::Instant::now() + DEADLINE;
    loop {
        if cond() {
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Polls a status until `pred` holds and returns that very snapshot; panics with the last one after `DEADLINE`. Put
/// every field the test then asserts into `pred`: the status reads its fields one by one while the sender changes them,
/// so one field holding says nothing about another.
fn wait_until<S: std::fmt::Debug>(get: impl Fn() -> S, pred: impl Fn(&S) -> bool) -> S {
    let end = std::time::Instant::now() + DEADLINE;
    loop {
        let st = get();
        if pred(&st) {
            return st;
        }
        if std::time::Instant::now() >= end {
            panic!("timed out waiting; last status: {st:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Harness {
    rt: tokio::runtime::Runtime,
    dir: TempDir,
    transport: Arc<RecordingTransport>,
    uplink: Option<Uplink>,
    tracker: ContextTracker,
}

impl Harness {
    fn new(cfg: UplinkConfig, transport: Arc<RecordingTransport>) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let dir = TempDir::new("service");
        let uplink = Uplink::with_transport(cfg, &dir.0, rt.handle(), transport.clone());
        // The app says which commanders the journals hold once they are read: here, Jameson alone.
        uplink.set_commanders(vec![jameson()]);
        Harness { rt, dir, transport, uplink: Some(uplink), tracker: ContextTracker::new() }
    }

    fn uplink(&self) -> &Uplink {
        self.uplink.as_ref().unwrap()
    }

    fn send_at(&mut self, body: &str, ts: Timestamp) {
        let ev = live_event(body, ts);
        self.tracker.apply(&ev.raw);
        let ctx = self.tracker.context().clone();
        self.uplink().on_event(&ev, &ctx);
    }

    fn send(&mut self, body: &str) {
        self.send_at(body, Timestamp::now());
    }

    fn session(&mut self) {
        self.send(FILEHEADER);
        self.send(LOADGAME);
        self.send(FSDJUMP);
    }

    /// Polls until `pred` holds for the recorded requests (`DEADLINE` at most). A recorded request is one the sender
    /// made, not one whose answer it has handled yet: wait on the status for that.
    fn wait_for(&self, pred: impl Fn(&[HttpRequest]) -> bool) -> bool {
        until(|| pred(&self.transport.requests()))
    }

    /// Lets the uplink run for a while (to prove that something does *not* happen). Never assert that something did
    /// happen after it alone: wait on that condition instead.
    fn settle(&self) {
        std::thread::sleep(Duration::from_millis(300));
    }

    fn restart(&mut self, cfg: UplinkConfig, transport: Arc<RecordingTransport>) {
        drop(self.uplink.take());
        self.transport = transport.clone();
        let uplink = Uplink::with_transport(cfg, &self.dir.0, self.rt.handle(), transport);
        uplink.set_commanders(vec![jameson()]);
        self.uplink = Some(uplink);
    }
}

fn jameson() -> KnownCommander {
    KnownCommander::new("Jameson", "F1")
}

fn alt() -> KnownCommander {
    KnownCommander::new("Alt Account", "F2")
}

fn eddn_cfg() -> UplinkConfig {
    UplinkConfig { eddn: true, eddn_test_mode: true, ..UplinkConfig::default() }
}

fn eddn_bodies(reqs: &[HttpRequest]) -> Vec<Value> {
    reqs.iter().filter(|r| r.url == eddn::UPLOAD_URL).map(|r| serde_json::from_str(&r.body_text()).unwrap()).collect()
}

#[test]
fn production_timings_respect_service_limits() {
    assert!(PRODUCTION.eddn_spacing >= Duration::from_millis(400), "EDDN: ~2 messages per second at most");
    assert!(EDDN_BACKOFF[0] >= 60 && PRODUCTION.backoff_unit == Duration::from_secs(1), "EDDN: retry after ≥ 1 minute");
    assert!(PRODUCTION.inara_min_gap >= Duration::from_secs(35), "Inara: ≤ 2 requests a minute");
    assert!(PRODUCTION.inara_lockout >= Duration::from_secs(3600));
    assert!(PRODUCTION.edsm_min_gap >= Duration::from_secs(10));
    assert!(PRODUCTION.edastro_min_gap >= Duration::from_secs(10));
    assert!(INARA_BACKOFF[0] >= 35 && EDSM_BACKOFF[0] >= 30);
}

#[test]
fn nothing_is_sent_by_default() {
    let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    h.session();
    h.send(DISCOVERY);
    h.send(ORGANIC);
    h.uplink().flush();
    h.settle();
    assert!(h.transport.requests().is_empty(), "no request of any kind (not even list downloads)");
    let st = h.uplink().status();
    assert!(!st.eddn.enabled && !st.edsm.enabled && !st.inara.enabled && !st.edastro.enabled);
}

#[test]
fn eddn_end_to_end() {
    let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
    h.session();
    h.send(DISCOVERY);
    assert!(h.wait_for(|r| eddn_bodies(r).len() >= 2));
    let reqs = h.transport.requests_to("eddn.edcd.io");
    for r in &reqs {
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.url, "https://eddn.edcd.io:4430/upload/");
        assert_eq!(r.header_value("Content-Encoding"), Some("gzip"));
        assert_eq!(r.header_value("Content-Type"), Some("application/json"));
        assert!(gunzip(&r.body).is_ok(), "body is gzip");
    }
    let bodies = eddn_bodies(&reqs);
    for b in &bodies {
        let (schema, test) = Schema::from_schema_ref(b["$schemaRef"].as_str().unwrap()).unwrap();
        assert!(test, "test mode uses /test schemas");
        let errors = crate::eddn::tests::validate(schema, b);
        assert!(errors.is_empty(), "{errors:?}");
    }
    assert_eq!(bodies[0]["message"]["event"], "FSDJump");
    assert_eq!(bodies[1]["message"]["event"], "FSSDiscoveryScan");
    assert!(h.wait_for(|_| h.uplink().status().eddn.sent == 2));
    let st = h.uplink().status();
    assert_eq!(st.eddn.queued, 0);
    assert!(st.eddn.last_success.is_some());
}

#[test]
fn history_is_never_uploaded() {
    let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
    let old = Timestamp::parse("2026-09-05T01:06:02Z").unwrap();
    for body in [FILEHEADER, LOADGAME, FSDJUMP, DISCOVERY] {
        h.send_at(body, old);
    }
    h.uplink().flush();
    h.settle();
    assert!(h.transport.requests().is_empty());
}

#[test]
fn eddn_rejections_are_dropped_not_retried() {
    let t = RecordingTransport::new(|r| {
        if r.url.contains("eddn") { Ok(HttpResponse::new(400, "FAIL: Schema Validation: [...]")) } else { simulated_response(r) }
    });
    let mut h = Harness::new(eddn_cfg(), t);
    h.session();
    wait_until(|| h.uplink().status().eddn, |s| s.failed == 1 && s.queued == 0 && s.last_error.as_deref().unwrap_or_default().contains("HTTP 400"));
    h.settle();
    assert_eq!(h.transport.requests_to("eddn").len(), 1, "a 400 is never retried");
}

#[test]
fn eddn_transient_errors_back_off_then_give_up() {
    let t = RecordingTransport::new(|r| {
        if r.url.contains("eddn") { Ok(HttpResponse::new(503, "Service Unavailable")) } else { simulated_response(r) }
    });
    let mut h = Harness::new(eddn_cfg(), t);
    h.session();
    assert!(h.wait_for(|r| r.len() >= EDDN_MAX_ATTEMPTS as usize));
    wait_until(|| h.uplink().status().eddn, |s| s.failed == 1 && s.queued == 0);
    h.settle();
    assert_eq!(h.transport.requests_to("eddn").len(), EDDN_MAX_ATTEMPTS as usize, "bounded retries");
}

#[test]
fn eddn_repeated_403_stops_until_settings_change() {
    let t = RecordingTransport::new(|r| if r.url.contains("eddn") { Ok(HttpResponse::new(403, "Forbidden")) } else { simulated_response(r) });
    let mut h = Harness::new(eddn_cfg(), t);
    h.session();
    for _ in 0..4 {
        h.send(DISCOVERY);
    }
    assert!(h.wait_for(|r| r.len() >= 3));
    wait_until(|| h.uplink().status().eddn, |s| s.paused.is_some());
    h.settle();
    assert_eq!(h.transport.requests().len(), 3, "stopped after three 403s");
    h.uplink().set_config(eddn_cfg());
    assert!(h.wait_for(|r| r.len() >= 4), "resumes after a settings change");
}

#[test]
fn queue_survives_a_restart() {
    let offline = RecordingTransport::new(|_| Err(TransportError("offline".into())));
    let mut h = Harness::new(eddn_cfg(), offline);
    h.session();
    assert!(h.wait_for(|r| !r.is_empty()));
    assert_eq!(h.uplink().status().eddn.queued, 1);
    h.restart(eddn_cfg(), RecordingTransport::simulated());
    assert!(h.wait_for(|r| eddn_bodies(r).len() == 1), "the queued message is sent after the restart");
    assert!(h.wait_for(|_| h.uplink().status().eddn.queued == 0));
}

#[test]
fn disabling_a_service_discards_its_queue() {
    let offline = RecordingTransport::new(|_| Err(TransportError("offline".into())));
    let mut h = Harness::new(eddn_cfg(), offline);
    h.session();
    assert!(h.wait_for(|_| h.uplink().status().eddn.queued == 1));
    h.uplink().set_config(UplinkConfig::default());
    assert_eq!(h.uplink().status().eddn.queued, 0);
}

fn edsm_cfg() -> UplinkConfig {
    UplinkConfig {
        edsm: Some(EdsmCredentials { commander_name: "Jameson".into(), api_key: "edsm-secret-key".into() }),
        ..UplinkConfig::default()
    }
}

#[test]
fn edsm_batches_with_transient_fields() {
    let mut h = Harness::new(edsm_cfg(), RecordingTransport::simulated());
    h.session();
    h.send(MUSIC);
    h.send(DISCOVERY);
    h.uplink().flush();
    let posted = |reqs: &[HttpRequest]| -> Vec<Value> {
        reqs.iter()
            .filter(|r| r.url == edsm::JOURNAL_URL)
            .flat_map(|p| {
                let f = form_urldecode(&p.body_text());
                let m = f.into_iter().find(|(k, _)| k == "message").map(|(_, v)| v).unwrap_or_default();
                serde_json::from_str::<Vec<Value>>(&m).unwrap_or_default()
            })
            .collect()
    };
    assert!(h.wait_for(|r| posted(r).iter().filter(|e| e["event"] == "LoadGame" || e["event"] == "FSDJump" || e["event"] == "FSSDiscoveryScan").count() == 3));
    let reqs = h.transport.requests();
    assert_eq!(reqs[0].url, edsm::DISCARD_URL, "discard list fetched before the first upload");
    let posts: Vec<_> = reqs.iter().filter(|r| r.url == edsm::JOURNAL_URL).collect();
    let form = form_urldecode(&posts[0].body_text());
    let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    assert_eq!(get("commanderName"), "Jameson");
    assert_eq!(get("apiKey"), "edsm-secret-key");
    assert_eq!(get("fromSoftware"), "Elite Nexus");
    assert_eq!(get("fromGameVersion"), "4.4.1.1");
    assert_eq!(get("fromGameBuild"), "r332841/r0 ", "build sent byte-exact");
    let events: Vec<Value> = posts.iter().flat_map(|p| {
        let f = form_urldecode(&p.body_text());
        let m = f.into_iter().find(|(k, _)| k == "message").map(|(_, v)| v).unwrap_or_default();
        serde_json::from_str::<Vec<Value>>(&m).unwrap()
    }).collect();
    let names: Vec<&str> = events.iter().filter_map(|e| e["event"].as_str()).collect();
    assert!(!names.contains(&"Fileheader") && !names.contains(&"Music"), "discarded events are not sent: {names:?}");
    assert!(names.contains(&"LoadGame") && names.contains(&"FSDJump") && names.contains(&"FSSDiscoveryScan"));
    let jump = events.iter().find(|e| e["event"] == "FSDJump").unwrap();
    assert_eq!(jump["_systemName"], "Synuefe BR-L c24-23");
    assert_eq!(jump["_systemAddress"], 6_406_446_944_978u64);
    assert_eq!(jump["_shipId"], 22);
    assert_eq!(jump["_marketId"], Value::Null);
    assert_eq!(jump["JumpDist"], 9.851, "EDSM gets the event unmodified");
    // The API key is never written to disk.
    let on_disk = std::fs::read_to_string(h.dir.0.join("uplink").join("edsm.jsonl")).unwrap_or_default();
    assert!(!on_disk.contains("edsm-secret-key"));
}

#[test]
fn edsm_bad_credentials_stop_until_settings_change() {
    let t = RecordingTransport::new(|r| {
        if r.url == edsm::JOURNAL_URL {
            Ok(HttpResponse::new(200, r#"{"msgnum":203,"msg":"Commander name/API Key not found","events":[]}"#))
        } else {
            simulated_response(r)
        }
    });
    let mut h = Harness::new(edsm_cfg(), t);
    h.session();
    h.uplink().flush();
    h.edsm_status(|s| s.paused.is_some());
    h.send(DISCOVERY);
    h.uplink().flush();
    // Events are kept for when the key is fixed.
    h.edsm_status(|s| s.paused.is_some() && s.queued > 0);
    h.settle();
    let posts = h.transport.requests().iter().filter(|r| r.url == edsm::JOURNAL_URL).count();
    assert_eq!(posts, 1, "no more posts with bad credentials");
}

fn inara_cfg() -> UplinkConfig {
    UplinkConfig { inara: Some(InaraCredentials { api_key: "inara-secret".into() }), ..UplinkConfig::default() }
}

#[test]
fn inara_posts_batches_with_header() {
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| r.iter().any(|q| q.url == inara::API_URL)));
    let post = &h.transport.requests_to(inara::API_URL)[0];
    let body: Value = serde_json::from_str(&post.body_text()).unwrap();
    assert_eq!(body["header"]["appName"], "Elite Nexus");
    assert!(body["header"].get("isBeingDeveloped").is_none(), "live play is never marked as in development");
    assert_eq!(body["header"]["APIkey"], "inara-secret");
    assert_eq!(body["header"]["commanderName"], "Jameson");
    assert_eq!(body["header"]["commanderFrontierID"], "F1");
    let names: Vec<&str> = body["events"].as_array().unwrap().iter().filter_map(|e| e["eventName"].as_str()).collect();
    assert!(names.contains(&"addCommanderTravelFSDJump"), "{names:?}");
    assert!(names.contains(&"setCommanderReputationMinorFaction"));
}

#[test]
fn inara_rate_limit_pauses_for_an_hour() {
    let t = RecordingTransport::new(|r| {
        if r.url == inara::API_URL {
            Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Too much requests, slow down, cowboy. ;)"}}"#))
        } else {
            simulated_response(r)
        }
    });
    let mut h = Harness::new(inara_cfg(), t);
    h.session();
    h.uplink().flush();
    wait_status(&h, |s| s.paused.is_some());
    h.send(FSDJUMP);
    h.uplink().flush();
    h.uplink().check_inara();
    // Events kept for after the lock-out.
    wait_status(&h, |s| s.paused.is_some() && s.queued > 0);
    h.settle();
    assert_eq!(h.transport.requests().len(), 1, "manual check must not bypass the rate limit");
}

#[test]
fn edastro_sends_accepted_whitelisted_events_only() {
    let mut h = Harness::new(UplinkConfig { edastro: true, ..UplinkConfig::default() }, RecordingTransport::simulated());
    h.session();
    h.send(ORGANIC);
    h.send(DISCOVERY);
    h.uplink().flush();
    assert!(h.wait_for(|r| r.iter().any(|q| q.url == edastro::JOURNAL_URL)));
    let reqs = h.transport.requests();
    assert_eq!(reqs[0].url, edastro::ACCEPTING_URL);
    let post = reqs.iter().find(|r| r.url == edastro::JOURNAL_URL).unwrap();
    let body: Vec<Value> = serde_json::from_str(&post.body_text()).unwrap();
    assert_eq!(body[0]["appName"], "Elite Nexus");
    assert_eq!(body[0]["system"], "Synuefe BR-L c24-23");
    assert_eq!(body[0]["odyssey"], true);
    assert_eq!(body.len(), 2, "only the ScanOrganic: {body:?}");
    assert_eq!(body[1]["event"], "ScanOrganic");
    assert!(body[1].get("WasLogged").is_none());
}

#[test]
fn beta_clients_only_use_test_schemas_and_skip_journal_sync() {
    let cfg = UplinkConfig { eddn: true, edsm: edsm_cfg().edsm, inara: inara_cfg().inara, edastro: true, ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.send(&FILEHEADER.replace("4.4.1.1", "4.5.0.100 Beta"));
    h.send(&LOADGAME.replace("4.4.1.1", "4.5.0.100 Beta"));
    h.send(FSDJUMP);
    h.send(ORGANIC);
    h.uplink().flush();
    assert!(h.wait_for(|r| eddn_bodies(r).len() >= 2));
    h.settle();
    let reqs = h.transport.requests();
    assert!(reqs.iter().all(|r| r.url.contains("eddn")), "beta data never goes to EDSM/Inara/EDAstro: {:?}", reqs.iter().map(|r| &r.url).collect::<Vec<_>>());
    for b in eddn_bodies(&reqs) {
        assert!(b["$schemaRef"].as_str().unwrap().ends_with("/test"));
    }
}

/// The status says when every EDDN message goes to the test schemas (which nobody reads), and why: a pre-release build
/// always, whatever Test mode says; else Test mode.
#[test]
fn eddn_status_says_when_messages_go_to_the_test_schemas() {
    use crate::status::TestSchemas;
    let release = |test_mode| UplinkConfig { eddn: true, eddn_test_mode: test_mode, software_version: "1.0.0".into(), ..UplinkConfig::default() };
    assert_eq!(release(false).eddn_test_schemas(), None);
    assert_eq!(release(true).eddn_test_schemas(), Some(TestSchemas::TestMode));
    let beta = UplinkConfig { software_version: "1.0.0-beta.1".into(), ..release(false) };
    assert_eq!(beta.eddn_test_schemas(), Some(TestSchemas::PreRelease));
    assert_eq!(UplinkConfig { eddn_test_mode: true, ..beta.clone() }.eddn_test_schemas(), Some(TestSchemas::PreRelease));
    let h = Harness::new(beta.clone(), RecordingTransport::simulated());
    assert_eq!(h.uplink().status().eddn.test_schemas, Some(TestSchemas::PreRelease));
    h.uplink().set_config(UplinkConfig { eddn: false, ..beta });
    assert_eq!(h.uplink().status().eddn.test_schemas, None, "EDDN off: nothing to say");
    assert_eq!(h.uplink().status().edsm.test_schemas, None);
}

#[test]
fn multicrew_is_never_uploaded() {
    let cfg = UplinkConfig { eddn: true, edsm: edsm_cfg().edsm, ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.send(FILEHEADER);
    h.send(LOADGAME);
    h.send(r#""event":"JoinACrew", "Captain":"Someone Else""#);
    h.send(FSDJUMP);
    h.send(DISCOVERY);
    h.uplink().flush();
    h.settle();
    assert!(h.transport.requests_to("eddn").is_empty());
    let edsm_events: usize = h
        .transport
        .requests()
        .iter()
        .filter(|r| r.url == edsm::JOURNAL_URL)
        .map(|p| {
            let f = form_urldecode(&p.body_text());
            let m = f.into_iter().find(|(k, _)| k == "message").map(|(_, v)| v).unwrap_or_default();
            serde_json::from_str::<Vec<Value>>(&m).map(|v| v.iter().filter(|e| e["event"] == "FSDJump").count()).unwrap_or(0)
        })
        .sum();
    assert_eq!(edsm_events, 0);
}

// ---- A start in the middle of an Operation or a crew ------------------------------------------

const OPERATION: &str = r#""event":"GameModeChange", "GameMode":"Operation""#;
const MAIN_GAME: &str = r#""event":"GameModeChange", "GameMode":"MainGame""#;
const JOIN_CREW: &str = r#""event":"JoinACrew", "Captain":"Someone Else""#;
const SHUTDOWN: &str = r#""event":"Shutdown""#;
/// A jump somewhere else than `FSDJUMP`'s system, to tell what went before a change from what went after it.
const SOL_JUMP: &str = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Sol", "SystemAddress":10477373803, "StarPos":[0.00000,0.00000,0.00000], "SystemAllegiance":"Federation", "Population":22780919531, "Body":"Sol", "BodyID":0, "BodyType":"Star", "JumpDist":9.851, "FuelUsed":0.484949, "FuelLevel":7.515051"#;

impl Harness {
    /// Journal lines the app read before the uplink started (or before its core started again): its model has them, so
    /// they reach the uplink only as the context of the next live line, never as lines of their own.
    fn history(&mut self, bodies: &[&str]) {
        let at = Timestamp(Timestamp::now().0 - 600);
        for b in bodies {
            self.tracker.apply(&live_event(b, at).raw);
        }
    }

    /// Waits until the uplink has handled a live line that went nowhere, for this reason.
    fn held_back(&self, why: &str) {
        let st = wait_until(|| self.uplink().status(), |s| s.held_back == Some(why));
        assert_eq!(st.held_back, Some(why));
    }
}

/// FSDJump events EDDN got, by system.
fn eddn_jumps_to(reqs: &[HttpRequest], system: &str) -> usize {
    eddn_bodies(reqs).iter().filter(|m| m["message"]["event"] == "FSDJump" && m["message"]["StarSystem"] == system).count()
}

fn edsm_jumps_to(reqs: &[HttpRequest], system: &str) -> usize {
    edsm_posts(reqs).iter().flat_map(|(_, evs)| evs.iter()).filter(|e| e["event"] == "FSDJump" && e["StarSystem"] == system).count()
}

/// Elite Nexus starts (or starts again after an update or a crash) while the commander is inside an Operation. The
/// uplink has seen none of the session's lines, but the history the app read says so: nothing goes to EDDN, EDSM, Inara
/// or EDAstro, and Accounts & sync can say why, until the game says it's back in the main game.
#[test]
fn a_start_inside_an_operation_uploads_nothing_until_it_ends() {
    let cfg = UplinkConfig { eddn: true, eddn_test_mode: true, edsm: edsm_cfg().edsm, inara: inara_cfg().inara, edastro: true, ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.history(&[FILEHEADER, LOADGAME, OPERATION]);
    h.send(FSDJUMP);
    h.send(DISCOVERY);
    h.send(ORGANIC);
    h.uplink().flush();
    h.held_back(crate::session::NOT_MAIN_GAME);
    h.settle();
    let reqs = h.transport.requests();
    assert!(eddn_bodies(&reqs).is_empty(), "EDDN: {:?}", eddn_bodies(&reqs));
    assert!(edsm_events(&reqs).is_empty(), "EDSM: {:?}", edsm_events(&reqs));
    assert!(inara_uploads(&reqs).is_empty(), "Inara: {:?}", inara_uploads(&reqs));
    assert!(!reqs.iter().any(|r| r.url == edastro::JOURNAL_URL), "EDAstro");

    // The game says it's back in the main game: what follows goes, and only that.
    h.send(MAIN_GAME);
    h.send(SOL_JUMP);
    h.send(ORGANIC);
    h.uplink().flush();
    assert!(h.wait_for(|r| eddn_jumps_to(r, "Sol") == 1
        && edsm_jumps_to(r, "Sol") == 1
        && inara_events(r).iter().any(|e| e == "addCommanderTravelFSDJump")
        && r.iter().any(|q| q.url == edastro::JOURNAL_URL)));
    h.settle();
    let reqs = h.transport.requests();
    assert_eq!(eddn_jumps_to(&reqs, "Synuefe BR-L c24-23"), 0, "the jump inside the Operation never goes");
    assert_eq!(edsm_jumps_to(&reqs, "Synuefe BR-L c24-23"), 0);
    assert!(!edsm_events(&reqs).iter().any(|e| e == "FSSDiscoveryScan"), "{:?}", edsm_events(&reqs));
    assert_eq!(inara_events(&reqs).iter().filter(|e| *e == "addCommanderTravelFSDJump").count(), 1);
    assert_eq!(h.uplink().status().held_back, None);
}

/// The same as crew in another commander's ship: the game doesn't mark every line `Multicrew`, but the history's
/// `JoinACrew` says so, and nothing goes under the commander's name until the crew ends.
#[test]
fn a_start_as_crew_uploads_nothing_until_it_ends() {
    let cfg = UplinkConfig { eddn: true, eddn_test_mode: true, edsm: edsm_cfg().edsm, ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.history(&[FILEHEADER, LOADGAME, JOIN_CREW]);
    h.send(FSDJUMP);
    h.send(DISCOVERY);
    h.uplink().flush();
    h.held_back(crate::session::CREW);
    h.settle();
    let reqs = h.transport.requests();
    assert!(eddn_bodies(&reqs).is_empty(), "EDDN: {:?}", eddn_bodies(&reqs));
    assert!(edsm_events(&reqs).is_empty(), "EDSM: {:?}", edsm_events(&reqs));

    h.send(r#""event":"QuitACrew", "Captain":"Someone Else""#);
    h.send(SOL_JUMP);
    h.uplink().flush();
    assert!(h.wait_for(|r| eddn_jumps_to(r, "Sol") == 1 && edsm_jumps_to(r, "Sol") == 1));
    h.settle();
    let reqs = h.transport.requests();
    assert_eq!(eddn_jumps_to(&reqs, "Synuefe BR-L c24-23") + edsm_jumps_to(&reqs, "Synuefe BR-L c24-23"), 0, "nothing of the crew's");
}

/// The app's core starts again (Reload journals, another journal folder) while the commander is inside an Operation:
/// the uplink forgets what it saw, and the new history's word holds it back.
#[test]
fn a_reset_inside_an_operation_uploads_nothing() {
    let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| eddn_jumps_to(r, "Synuefe BR-L c24-23") == 1));

    h.uplink().reset_session();
    h.tracker = ContextTracker::new();
    h.history(&[FILEHEADER, LOADGAME, OPERATION]);
    h.send(SOL_JUMP);
    h.uplink().flush();
    h.held_back(crate::session::NOT_MAIN_GAME);
    h.settle();
    assert_eq!(eddn_jumps_to(&h.transport.requests(), "Sol"), 0);
}

/// What ended before Elite Nexus started holds nothing back: an Operation left, or a game closed or crashed inside one
/// and started again.
#[test]
fn an_operation_that_ended_before_holds_nothing_back() {
    let cases: [(&str, &[&str], &[&str]); 3] = [
        ("left before the start", &[FILEHEADER, LOADGAME, OPERATION, MAIN_GAME], &[FSDJUMP]),
        ("closed inside it, then a new game", &[FILEHEADER, LOADGAME, OPERATION, SHUTDOWN], &[FILEHEADER, LOADGAME, FSDJUMP]),
        ("crashed inside it, then a new game", &[FILEHEADER, LOADGAME, OPERATION], &[FILEHEADER, LOADGAME, FSDJUMP]),
    ];
    for (what, history, live) in cases {
        let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
        h.history(history);
        for b in live {
            h.send(b);
        }
        h.uplink().flush();
        assert!(h.wait_for(|r| eddn_jumps_to(r, "Synuefe BR-L c24-23") == 1), "{what}");
        assert_eq!(h.uplink().status().held_back, None, "{what}");
    }
}

// ---- Two commanders, one EDSM account and one Inara key ------------------------------------

const ALT_LOADGAME: &str = r#""event":"LoadGame", "FID":"F2", "Commander":"Alt Account", "Horizons":true, "Odyssey":true, "Ship":"explorer_nx", "ShipID":3, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0, "language":"English/UK", "gameversion":"4.4.1.1", "build":"r332841/r0 ""#;

impl Harness {
    fn alt_session(&mut self) {
        self.send(FILEHEADER);
        self.send(ALT_LOADGAME);
        self.send(FSDJUMP);
    }

    /// The journals hold Jameson and Alt Account.
    fn two_commanders(&self) {
        self.uplink().set_commanders(vec![jameson(), alt()]);
    }

    fn edsm_status(&self, pred: impl Fn(&ServiceStatus) -> bool) -> ServiceStatus {
        wait_until(|| self.uplink().status().edsm, pred)
    }
}

/// Every EDSM post: the account name it was sent with and its events.
fn edsm_posts(reqs: &[HttpRequest]) -> Vec<(String, Vec<Value>)> {
    reqs.iter()
        .filter(|r| r.url == edsm::JOURNAL_URL)
        .map(|p| {
            let f = form_urldecode(&p.body_text());
            let get = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            (get("commanderName"), serde_json::from_str::<Vec<Value>>(&get("message")).unwrap_or_default())
        })
        .collect()
}

/// The commanders whose `LoadGame` went to EDSM.
fn edsm_logins(reqs: &[HttpRequest]) -> Vec<String> {
    edsm_posts(reqs).iter().flat_map(|(_, evs)| evs.iter().filter(|e| e["event"] == "LoadGame").filter_map(|e| e["Commander"].as_str().map(str::to_string))).collect()
}

/// Every Inara post: the header's commander and the event names.
fn inara_posts(reqs: &[HttpRequest]) -> Vec<(String, Vec<String>)> {
    reqs.iter()
        .filter(|r| r.url == inara::API_URL)
        .map(|p| {
            let b: Value = serde_json::from_str(&p.body_text()).unwrap_or(Value::Null);
            let names = b["events"].as_array().map(|a| a.iter().filter_map(|e| e["eventName"].as_str().map(str::to_string)).collect()).unwrap_or_default();
            (b["header"]["commanderName"].as_str().unwrap_or_default().to_string(), names)
        })
        .collect()
}

/// Inara posts that carried more than the key check.
fn inara_uploads(reqs: &[HttpRequest]) -> Vec<(String, Vec<String>)> {
    inara_posts(reqs).into_iter().filter(|(_, evs)| evs.iter().any(|e| e != "getCommanderProfile")).collect()
}

fn owner_of(st: &ServiceStatus) -> Option<(String, Option<OwnerHow>)> {
    st.owner.as_ref().and_then(|o| o.cmdr.clone().map(|c| (c, o.how)))
}

/// A Legacy session (the 3.8 client: a 3.x header, a `LoadGame` without `gameversion`) by a commander the live journals
/// don't hold. Nothing of it reaches EDSM, Inara or EDAstro, and its commander is neither offered on Accounts & sync nor
/// counted as a second commander: EDSM's account stays Jameson's, the one commander, and his live play uploads after.
#[test]
fn a_legacy_session_is_no_owner_and_sends_nothing() {
    const LEGACY_FILEHEADER: &str = r#""event":"Fileheader", "part":1, "language":"English/UK", "Odyssey":false, "gameversion":"3.8.0.407", "build":"r269000/r0 ""#;
    const LEGACY_LOADGAME: &str = r#""event":"LoadGame", "FID":"F7", "Commander":"Old Timer", "Horizons":true, "Ship":"SideWinder", "ShipID":1, "ShipName":"", "ShipIdent":"", "GameMode":"Solo", "Credits":100, "Loan":0"#;
    let cfg = UplinkConfig {
        edsm: Some(EdsmCredentials { commander_name: "jameson_on_edsm".into(), api_key: "k".into() }),
        inara: Some(InaraCredentials { api_key: "inara-secret".into() }),
        edastro: true,
        ..UplinkConfig::default()
    };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    for body in [LEGACY_FILEHEADER, LEGACY_LOADGAME, FSDJUMP, DISCOVERY] {
        h.send(body);
    }
    h.uplink().flush();
    h.settle();
    let st = h.uplink().status();
    assert_eq!(owner_of(&st.edsm), Some(("Jameson".into(), Some(OwnerHow::Only))), "{st:?}");
    assert_eq!(st.edsm.owner.map(|o| o.commanders), Some(vec!["Jameson".to_string()]), "the Legacy commander isn't offered");
    let reqs = h.transport.requests();
    assert!(edsm_posts(&reqs).is_empty(), "nothing of Legacy went to EDSM");
    assert!(inara_uploads(&reqs).is_empty(), "nor to Inara");
    assert!(reqs.iter().all(|r| !r.body_text().contains("Old Timer")), "the Legacy commander's name went nowhere");
    assert_eq!(h.uplink().status().edastro.sent, 0);

    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]), "Jameson's live play uploads as before");
}

/// The report's first case: the EDSM name is Jameson's, the alt plays first. Its events never reach EDSM, and Jameson
/// still uploads after.
#[test]
fn edsm_name_of_one_commander_keeps_the_alt_out() {
    let mut h = Harness::new(edsm_cfg(), RecordingTransport::simulated());
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    let st = h.edsm_status(|s| s.skipped > 0 && owner_of(s) == Some(("Jameson".into(), Some(OwnerHow::Name))) && s.skipped_cmdr.as_deref() == Some("Alt Account"));
    assert!(st.last_error.is_none(), "an alt left out is no error: {st:?}");
    // The alt's events were dropped when they were skipped: none of them is left to go out.
    assert!(edsm_posts(&h.transport.requests()).is_empty(), "nothing of the alt's went out");

    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]), "Jameson uploads as before");
    h.settle();
    assert!(edsm_posts(&h.transport.requests()).iter().all(|(name, _)| name == "Jameson"));
    assert_eq!(edsm_logins(&h.transport.requests()), ["Jameson"]);
}

/// The second case: the EDSM name is nobody's in-game name and the alt plays first. Nothing is sent until the user
/// says whose account it is; then only that commander's events go, the alt's never.
#[test]
fn edsm_name_of_nobody_waits_for_a_choice() {
    let cfg = UplinkConfig { edsm: Some(EdsmCredentials { commander_name: "jameson_on_edsm".into(), api_key: "k".into() }), ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    h.settle();
    h.session();
    h.uplink().flush();
    // The events wait for the answer.
    let st = h.edsm_status(|s| s.queued > 0);
    h.settle();
    assert!(edsm_posts(&h.transport.requests()).is_empty(), "nothing is sent before the choice");
    let owner = st.owner.clone().expect("EDSM has a key");
    assert_eq!(owner.cmdr, None);
    assert!(!owner.asking_inara);
    assert_eq!(owner.commanders, ["Jameson", "Alt Account"], "the page offers both");

    h.uplink().choose_commander(KeyService::Edsm, Some("jameson"));
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]), "the chosen commander's events go");
    h.edsm_status(|s| owner_of(s) == Some(("Jameson".into(), Some(OwnerHow::Chosen))) && s.skipped_cmdr.as_deref() == Some("Alt Account") && s.queued == 0);
    h.settle();
    assert_eq!(edsm_logins(&h.transport.requests()), ["Jameson"], "the alt's never");

    // Reset: nobody again, and the page asks again.
    h.uplink().choose_commander(KeyService::Edsm, None);
    assert_eq!(owner_of(&h.uplink().status().edsm), None);
    let posts = edsm_posts(&h.transport.requests()).len();
    h.session();
    h.uplink().flush();
    h.settle();
    assert_eq!(edsm_posts(&h.transport.requests()).len(), posts, "nothing goes after the reset until a new choice");
}

/// One commander whose EDSM name isn't the in-game name keeps uploading without doing anything.
#[test]
fn one_commander_with_another_edsm_name_still_uploads() {
    let cfg = UplinkConfig { edsm: Some(EdsmCredentials { commander_name: "jameson_on_edsm".into(), api_key: "k".into() }), ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]));
    assert!(edsm_posts(&h.transport.requests()).iter().all(|(name, _)| name == "jameson_on_edsm"), "sent as the EDSM account");
    assert_eq!(owner_of(&h.uplink().status().edsm), Some(("Jameson".into(), Some(OwnerHow::Only))));
}

/// Until the app has said which commanders the journals hold, nothing is decided and nothing goes to EDSM or Inara.
#[test]
fn nothing_is_decided_before_the_commanders_are_known() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let dir = TempDir::new("service-untold");
    let transport = RecordingTransport::simulated();
    let cfg = UplinkConfig { edsm: edsm_cfg().edsm, inara: inara_cfg().inara, ..UplinkConfig::default() };
    let uplink = Uplink::with_transport(cfg, &dir.0, rt.handle(), transport.clone());
    let mut tracker = ContextTracker::new();
    for body in [FILEHEADER, ALT_LOADGAME, FSDJUMP] {
        let ev = live_event(body, Timestamp::now());
        tracker.apply(&ev.raw);
        uplink.on_event(&ev, tracker.context());
    }
    uplink.flush();
    std::thread::sleep(Duration::from_millis(300));
    assert!(transport.requests().iter().all(|r| r.url != edsm::JOURNAL_URL && r.url != inara::API_URL), "{:?}", transport.requests().iter().map(|r| &r.url).collect::<Vec<_>>());
    assert_eq!(uplink.status().edsm.owner.and_then(|o| o.cmdr), None);
    // Told: the EDSM name is Jameson's, so the alt's events are left out.
    uplink.set_commanders(vec![jameson(), alt()]);
    uplink.flush();
    std::thread::sleep(Duration::from_millis(300));
    assert!(transport.requests().iter().all(|r| r.url != edsm::JOURNAL_URL));
}

/// An answering Inara that names the key's commander `name`.
fn inara_naming(name: &'static str) -> Arc<RecordingTransport> {
    RecordingTransport::new(move |r| {
        if r.url == inara::API_URL {
            let sent: Value = serde_json::from_str(&r.body_text()).unwrap_or(Value::Null);
            let events: Vec<Value> = sent["events"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|e| match e["eventName"].as_str() {
                    Some("getCommanderProfile") => json!({"eventStatus": 200, "eventData": {"userName": "Test", "commanderName": name}}),
                    _ => json!({"eventStatus": 200}),
                })
                .collect();
            Ok(HttpResponse::new(200, json!({"header": {"eventStatus": 200}, "events": events}).to_string()))
        } else {
            simulated_response(r)
        }
    })
}

/// The fifth case: Inara on, the alt plays first. Nothing of the alt's goes with Jameson's key: the key check goes on
/// its own, Inara says the key is Jameson's, and Jameson's play uploads after.
#[test]
fn inara_alt_first_only_the_check_goes() {
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    // Inara's answer says whose key it is, and the alt's events are left out.
    wait_status(&h, |s| s.skipped > 0 && owner_of(s) == Some(("Jameson".into(), Some(OwnerHow::Name))) && s.skipped_cmdr.as_deref() == Some("Alt Account"));
    h.settle();
    let posts = inara_posts(&h.transport.requests());
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].1, ["getCommanderProfile"], "the check alone, no event of the alt's");
    // Asked naming nobody: the key may be Jameson's, so the alt's name and Frontier ID never go with it.
    let check: Value = serde_json::from_str(&h.transport.requests_to(inara::API_URL)[0].body_text()).unwrap();
    assert!(check["header"].get("commanderName").is_none() && check["header"].get("commanderFrontierID").is_none(), "{}", check["header"]);
    assert_eq!(check["header"]["APIkey"], "inara-secret");

    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| inara_uploads(r).iter().any(|(_, evs)| evs.iter().any(|e| e == "addCommanderTravelFSDJump"))));
    h.settle();
    assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"), "{:?}", inara_posts(&h.transport.requests()));
}

/// The third and fourth cases: the profile sync at start, the game closed, the alt played last (a day ago, or 45
/// days). The key isn't bound to the alt and none of its profile goes with Jameson's key.
#[test]
fn inara_profile_sync_never_hands_the_key_to_the_last_player() {
    for days in [1, 45] {
        let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
        h.two_commanders();
        h.uplink().set_config(inara_cfg());
        let then = Timestamp(Timestamp::now().0 - days * 86400);
        let events: Vec<RawEvent> = [FILEHEADER, ALT_LOADGAME, FSDJUMP].iter().map(|b| live_event(b, then).raw).collect();
        let mut tracker = ContextTracker::new();
        for e in &events {
            tracker.apply(e);
        }
        h.uplink().sync_inara_profile(events, tracker.context());
        h.uplink().flush();
        wait_status(&h, |s| owner_of(s) == Some(("Jameson".into(), Some(OwnerHow::Name))));
        h.settle();
        assert!(inara_uploads(&h.transport.requests()).is_empty(), "[{days} d] nothing of the alt's: {:?}", inara_posts(&h.transport.requests()));

        h.session();
        h.uplink().flush();
        assert!(h.wait_for(|r| !inara_uploads(r).is_empty()), "[{days} d] Jameson uploads after");
        h.settle();
        assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"), "[{days} d]");
    }
}

/// The profile sync starts at the last `LoadGame`: Jameson's. Alt Account's game has since written its `Fileheader`
/// and `Commander` but not its `LoadGame` yet, so the app's commander is Alt Account, whose key it is. Nothing of
/// Jameson's session (his credits, ship, location) goes to Alt Account's profile.
#[test]
fn inara_profile_sync_sends_nothing_of_the_session_before() {
    let h = Harness::new(inara_cfg(), inara_naming("Alt Account"));
    h.two_commanders();
    let now = Timestamp::now();
    let alt_commander = r#""event":"Commander", "FID":"F2", "Name":"Alt Account""#;
    let events: Vec<RawEvent> = [FILEHEADER, LOADGAME, FSDJUMP, FILEHEADER, alt_commander].iter().map(|b| live_event(b, now).raw).collect();
    let mut tracker = ContextTracker::new();
    for e in &events {
        tracker.apply(e);
    }
    let ctx = UploadContext { cmdr: "Alt Account".into(), fid: "F2".into(), ..tracker.context().clone() };
    h.uplink().sync_inara_profile(events, &ctx);
    h.uplink().flush();
    wait_status(&h, |s| owner_of(s) == Some(("Alt Account".into(), Some(OwnerHow::Name))));
    h.settle();
    assert!(inara_uploads(&h.transport.requests()).is_empty(), "nothing of Jameson's: {:?}", inara_posts(&h.transport.requests()));
    let bodies: Vec<String> = h.transport.requests().iter().map(|r| r.body_text()).collect();
    assert!(bodies.iter().all(|b| !b.contains("Synuefe")), "{bodies:?}");
}

/// Inara names a commander the journals don't hold (or none): nothing is sent until the user chooses.
#[test]
fn inara_naming_nobody_waits_for_a_choice() {
    let mut h = Harness::new(inara_cfg(), inara_naming("Somebody Else"));
    h.two_commanders();
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| !r.is_empty()), "the check goes");
    // Inara has answered: the page asks the user.
    let st = wait_status(&h, |s| s.account.is_some() && s.owner.as_ref().is_some_and(|o| !o.asking_inara));
    h.settle();
    assert!(inara_uploads(&h.transport.requests()).is_empty(), "{:?}", inara_posts(&h.transport.requests()));
    let owner = st.owner.expect("a key");
    assert_eq!(owner.cmdr, None);

    h.uplink().choose_commander(KeyService::Inara, Some("Jameson"));
    assert!(h.wait_for(|r| !inara_uploads(r).is_empty()), "held events go once chosen");
    assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"));
}

/// The ordering behind a rare failure of the test above. The journals hold Jameson alone, so the key is his; the Inara
/// sender is held up just before it takes its queue, and meanwhile Alt Account is added and Jameson's play is queued and
/// flushed. Two commanders and Inara naming neither: nothing goes until the user chooses. Deciding whose key it is
/// before taking the queue sent that play as Jameson's, with the key check riding along.
#[test]
fn a_commander_added_as_inara_takes_its_queue_holds_the_events() {
    let mut h = Harness::new(inara_cfg(), inara_naming("Somebody Else"));
    let shared = h.uplink().shared.clone();
    // The sender has decided once with Jameson alone: the key is the one commander's.
    let bindings = h.dir.0.join("uplink").join("bindings.json");
    assert!(until(|| bindings.exists()), "decided for the one commander");
    let (reached_tx, reached_rx) = crossbeam_channel::bounded::<()>(1);
    let (go_tx, go_rx) = crossbeam_channel::bounded::<()>(1);
    let mut armed = true;
    *shared.inara_before_batch.lock() = Some(Box::new(move || {
        if std::mem::take(&mut armed) {
            let _ = reached_tx.send(());
            let _ = go_rx.recv_timeout(DEADLINE);
        }
    }));
    shared.inara.wake();
    reached_rx.recv_timeout(DEADLINE).expect("the sender comes round to its queue");
    // Held up there: a second commander, Jameson's play, a flush.
    h.two_commanders();
    h.session();
    h.uplink().flush();
    assert!(until(|| shared.inara.flush.load(Ordering::Relaxed) && !shared.inara.queue.lock().is_empty()), "the play is queued and flushed");
    go_tx.send(()).expect("the sender waits");
    let st = wait_status(&h, |s| s.account.is_some() && s.owner.as_ref().is_some_and(|o| !o.asking_inara));
    h.settle();
    assert!(inara_uploads(&h.transport.requests()).is_empty(), "{:?}", inara_posts(&h.transport.requests()));
    assert_eq!(st.owner.and_then(|o| o.cmdr), None);
    // The check named nobody: neither commander's name nor Frontier ID went with the key.
    assert!(inara_posts(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr.is_empty()));

    h.uplink().choose_commander(KeyService::Inara, Some("Jameson"));
    assert!(h.wait_for(|r| !inara_uploads(r).is_empty()), "held events go once chosen");
    assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"));
}

/// Inara refuses a key check that names no commander (its commander protection wants a name). Elite Nexus never retries
/// with a commander's name: the page asks, Inara isn't stopped, and choosing Jameson asks again as Jameson, after which
/// uploads go.
#[test]
fn inara_refusing_a_nameless_check_leaves_the_choice_to_the_user() {
    let t = RecordingTransport::new(|r| {
        if r.url != inara::API_URL {
            return simulated_response(r);
        }
        let sent: Value = serde_json::from_str(&r.body_text()).unwrap_or(Value::Null);
        // Made-up wording: what Inara really answers a nameless check under commander protection isn't known.
        if sent["header"]["commanderName"] != "Jameson" {
            return Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Commander identity protection is enabled for this account."}}"#));
        }
        simulated_response(r)
    });
    let mut h = Harness::new(inara_cfg(), t);
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    let st = wait_status(&h, |s| s.owner.as_ref().is_some_and(|o| o.inara_needs_name && !o.asking_inara));
    let owner = st.owner.clone().expect("a key");
    assert!(owner.cmdr.is_none(), "{st:?}");
    assert!(st.paused.is_none() && st.last_error.is_none(), "not a fault of the key: {st:?}");
    h.settle();
    let posts = h.transport.requests_to(inara::API_URL);
    assert_eq!(posts.len(), 1, "never retried with a commander's name");
    let check: Value = serde_json::from_str(&posts[0].body_text()).unwrap();
    assert!(check["header"].get("commanderName").is_none() && check["header"].get("commanderFrontierID").is_none());

    h.uplink().choose_commander(KeyService::Inara, Some("Jameson"));
    // Asked again as the chosen commander.
    wait_status(&h, |s| s.account.is_some() && owner_of(s) == Some(("Jameson".into(), Some(OwnerHow::Name))));
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| !inara_uploads(r).is_empty()), "uploads go after the choice");
    h.settle();
    assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"));
    assert!(inara_posts(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson" || cmdr.is_empty()), "the alt's name never went");
}

/// Two commanders and a wrong (or revoked) key: Inara's own words are the news, with Inara stopped as for one commander;
/// the "whose key is it" question never shows for it.
#[test]
fn inara_wrong_key_with_two_commanders_is_a_key_error() {
    for text in ["Invalid API key.", "No access allowed."] {
        let t = RecordingTransport::new(move |r| {
            if r.url == inara::API_URL {
                Ok(HttpResponse::new(200, json!({"header": {"eventStatus": 400, "eventStatusText": text}}).to_string()))
            } else {
                simulated_response(r)
            }
        });
        let mut h = Harness::new(inara_cfg(), t);
        h.two_commanders();
        h.alt_session();
        h.uplink().flush();
        // A stop with Inara's words. They may be commander protection in a wording not known here: the choice stays on
        // offer beside them.
        let st = wait_status(&h, |s| s.paused.is_some() && s.stopped && s.owner.as_ref().is_some_and(|o| o.inara_refused_nameless));
        assert!(st.paused.as_deref().unwrap_or_default().contains(text.trim_end_matches('.')), "[{text}] {st:?}");
        let owner = st.owner.clone().expect("a key");
        assert!(!owner.inara_needs_name && owner.cmdr.is_none(), "[{text}] {st:?}");
        h.settle();
        assert!(inara_uploads(&h.transport.requests()).is_empty());
    }
}

/// A veteran: old journals keep a FID-less name (renamed since), today's commander has a FID. One commander, whatever the
/// EDSM name is: today's commander uploads, and its events are never held for a choice.
#[test]
fn an_old_fidless_name_never_makes_two_commanders() {
    for (edsm_name, how) in [("Old Name", OwnerHow::Only), ("Jameson", OwnerHow::Name), ("someone_on_edsm", OwnerHow::Only)] {
        let cfg = UplinkConfig { edsm: Some(EdsmCredentials { commander_name: edsm_name.into(), api_key: "k".into() }), ..UplinkConfig::default() };
        let mut h = Harness::new(cfg, RecordingTransport::simulated());
        h.uplink().set_commanders(vec![KnownCommander::new("Old Name", ""), jameson()]);
        h.session();
        h.uplink().flush();
        assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]), "[{edsm_name}] today's commander uploads");
        let st = h.uplink().status().edsm;
        assert_eq!(owner_of(&st), Some(("Jameson".into(), Some(how))), "[{edsm_name}]");
        assert_eq!(st.owner.map(|o| o.commanders), Some(vec!["Jameson".to_string()]), "[{edsm_name}] the old name isn't offered");
    }
}

/// Inara refuses the nameless check in words Elite Nexus doesn't recognise as its commander protection. Stopped, its
/// words shown, and still a way out: choosing a commander asks again naming them, and if that is accepted uploads go.
#[test]
fn inara_refusal_in_unknown_words_still_offers_the_choice() {
    let t = RecordingTransport::new(|r| {
        if r.url != inara::API_URL {
            return simulated_response(r);
        }
        let sent: Value = serde_json::from_str(&r.body_text()).unwrap_or(Value::Null);
        if sent["header"]["commanderName"] != "Jameson" {
            return Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Commander name required for this key."}}"#));
        }
        simulated_response(r)
    });
    let mut h = Harness::new(inara_cfg(), t);
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    let st = wait_status(&h, |s| s.stopped && s.paused.is_some() && s.owner.as_ref().is_some_and(|o| o.inara_refused_nameless));
    let owner = st.owner.clone().expect("a key");
    assert!(!owner.inara_needs_name && owner.cmdr.is_none(), "{st:?}");
    assert!(st.paused.as_deref().unwrap_or_default().contains("Commander name required"), "Inara's own words: {st:?}");
    h.uplink().choose_commander(KeyService::Inara, Some("Jameson"));
    // Accepted: the stop and the refusal are gone.
    wait_status(&h, |s| s.account.is_some() && !s.stopped && s.owner.as_ref().is_some_and(|o| !o.inara_refused_nameless));
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| !inara_uploads(r).is_empty()), "uploads go after the choice");
    assert!(inara_uploads(&h.transport.requests()).iter().all(|(cmdr, _)| cmdr == "Jameson"));
}

/// Change between two commanders of one name, there and back, by Frontier ID: each time only the chosen one's events go.
#[test]
fn change_between_two_commanders_of_one_name_and_back() {
    let cfg = UplinkConfig { edsm: Some(EdsmCredentials { commander_name: "jameson_on_edsm".into(), api_key: "k".into() }), ..UplinkConfig::default() };
    let mut h = Harness::new(cfg, RecordingTransport::simulated());
    h.uplink().set_commanders(vec![KnownCommander::new("Jameson", "F9")]);
    let owner_fid = |h: &Harness| h.uplink().status().edsm.owner.and_then(|o| o.cmdr_fid);
    h.uplink().choose_commander(KeyService::Edsm, Some("F1"));
    assert_eq!(owner_fid(&h).as_deref(), Some("F1"));
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r).len() == 1), "F1 plays: sent");
    // Everything of that session is out before the change, or the change would decide where its rest goes.
    h.edsm_status(|s| s.queued == 0);
    // Change to the other Jameson: F1's play is left out.
    h.uplink().choose_commander(KeyService::Edsm, Some("F9"));
    assert_eq!(owner_fid(&h).as_deref(), Some("F9"));
    h.session();
    h.uplink().flush();
    // Its LoadGame and FSDJump skipped (the Fileheader is on EDSM's discard list), nothing left waiting.
    h.edsm_status(|s| s.skipped >= 2 && s.queued == 0);
    assert_eq!(edsm_logins(&h.transport.requests()).len(), 1, "nothing of F1's went to F9's account");
    // And back.
    h.uplink().choose_commander(KeyService::Edsm, Some("F1"));
    assert_eq!(owner_fid(&h).as_deref(), Some("F1"));
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r).len() == 2), "F1 again: sent");
}

/// Two commanders of one name on two accounts: they count as two, the EDSM name fits both, so nothing goes until the
/// user picks one by its Frontier ID.
#[test]
fn two_commanders_of_one_name_are_two() {
    let mut h = Harness::new(edsm_cfg(), RecordingTransport::simulated());
    h.uplink().set_commanders(vec![KnownCommander::new("Jameson", "F9")]);
    h.session();
    h.uplink().flush();
    h.settle();
    assert!(edsm_posts(&h.transport.requests()).is_empty(), "the name fits both: nothing is sent");
    let owner = h.uplink().status().edsm.owner.expect("a key");
    assert_eq!((owner.cmdr, owner.commanders.len()), (None, 2));
    assert_eq!(owner.fids, ["F1", "F9"]);
    h.uplink().choose_commander(KeyService::Edsm, Some("F1"));
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]), "the one chosen by its Frontier ID uploads");
    let owner = h.uplink().status().edsm.owner.expect("a key");
    assert_eq!((owner.cmdr.as_deref(), owner.cmdr_fid.as_deref()), (Some("Jameson"), Some("F1")), "the page tells which of the two by the owner's FID");
}

// ---- Two games at once on one PC --------------------------------------------------------------

const ALT_FSDJUMP: &str = r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Alt Prime", "SystemAddress":1234567890123, "StarPos":[10.0,20.0,30.0], "SystemAllegiance":"Independent", "Population":0, "Body":"Alt Prime A", "BodyID":1, "BodyType":"Star", "JumpDist":5.0, "FuelUsed":0.4, "FuelLevel":7.5, "Factions":[ { "Name":"Alt Faction", "FactionState":"None", "Influence":0.5, "MyReputation":0.0 } ]"#;

/// What the watcher has handed on so far.
#[derive(Default, Debug)]
struct Pumped {
    /// Files the watcher opened.
    opened: usize,
    /// The `StarSystem` of every `FSDJump` forwarded, in order.
    jumps: Vec<String>,
}

/// Drains the watcher into the uplink the way the app's forwarder does (the context follows the stream), until `done`
/// holds for what has been forwarded (panics after `DEADLINE`), then until it has been quiet a moment.
fn pump(rx: &crossbeam_channel::Receiver<WatchMsg>, tracker: &mut ContextTracker, uplink: &Uplink, got: &mut Pumped, done: impl Fn(&Pumped) -> bool) {
    let end = std::time::Instant::now() + DEADLINE;
    loop {
        let reached = done(got);
        if !reached && std::time::Instant::now() >= end {
            panic!("the watcher never got there: {got:?}");
        }
        let Ok(msg) = rx.recv_timeout(Duration::from_millis(if reached { 250 } else { 20 })) else {
            if reached {
                return;
            }
            continue;
        };
        match msg {
            WatchMsg::Event(e) => {
                tracker.apply(&e.raw);
                if &*e.raw.name == "FSDJump"
                    && let Ok(v) = serde_json::from_str::<Value>(&e.raw.line)
                {
                    got.jumps.push(v["StarSystem"].as_str().unwrap_or_default().to_string());
                }
                uplink.on_event(&e, tracker.context());
            }
            WatchMsg::Companion(c) => uplink.on_companion(&c, tracker.context()),
            WatchMsg::FileOpened(_) => got.opened += 1,
            WatchMsg::OtherGame(live) => uplink.set_two_games(live),
            WatchMsg::Error(e) => panic!("watcher error: {e}"),
        }
    }
}

/// Two copies of the game on one PC, two commanders, each writing its own journal into the same folder at the same
/// time, line by line. Every upload carries the commander of the journal it came from: EDDN names that commander,
/// and EDSM and Inara (Jameson's account and key) get Jameson's events and never Alt Account's. The watcher follows
/// one journal, the newest: once the second game has started, the first game's new lines aren't read live (nothing
/// of them is uploaded, rather than uploaded as someone else), and it switches files once, never back and forth.
#[test]
fn two_games_at_once_never_mix_commanders() {
    let journals = TempDir::new("two-games-journals");
    let file_a = journals.0.join("Journal.2026-12-08T100000.01.log");
    let file_b = journals.0.join("Journal.2026-12-08T100500.01.log");
    std::fs::write(&file_a, "").unwrap();
    let cfg = UplinkConfig { eddn: true, eddn_test_mode: true, edsm: edsm_cfg().edsm, inara: inara_cfg().inara, ..UplinkConfig::default() };
    let h = Harness::new(cfg, inara_naming("Jameson"));
    h.two_commanders();
    let (tx, rx) = crossbeam_channel::unbounded();
    let mut wcfg = WatcherConfig::new(journals.0.clone());
    wcfg.poll = Duration::from_millis(20);
    wcfg.emit_initial_companions = false;
    let mut watcher = Watcher::spawn(wcfg, tx).unwrap();
    let mut tracker = ContextTracker::new();
    let append = |path: &std::path::Path, body: &str| {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(f, r#"{{ "timestamp":"{}", {body} }}"#, Timestamp::now().to_iso()).unwrap();
    };
    let mut got = Pumped::default();
    let alt_jumps = |g: &Pumped| g.jumps.iter().filter(|s| *s == "Alt Prime").count();
    pump(&rx, &mut tracker, h.uplink(), &mut got, |g| g.opened == 1);

    // Game A: Jameson.
    for body in [FILEHEADER, LOADGAME, FSDJUMP] {
        append(&file_a, body);
    }
    pump(&rx, &mut tracker, h.uplink(), &mut got, |g| !g.jumps.is_empty());
    // Game B starts: Alt Account. From here the two journals grow line by line, interleaved. (The pauses only spread
    // the lines out in time; nothing below depends on how long they are.)
    std::fs::write(&file_b, "").unwrap();
    let b = [FILEHEADER, ALT_LOADGAME, ALT_FSDJUMP, ALT_FSDJUMP, ALT_FSDJUMP];
    let a = [FSDJUMP, FSDJUMP, FSDJUMP, FSDJUMP, FSDJUMP];
    for (lb, la) in b.iter().zip(a.iter()) {
        append(&file_b, lb);
        std::thread::sleep(Duration::from_millis(60));
        append(&file_a, la);
        std::thread::sleep(Duration::from_millis(60));
    }
    // The watcher's once-a-second look for a newer journal moves it to B, which it reads from its start.
    pump(&rx, &mut tracker, h.uplink(), &mut got, |g| g.opened == 2 && alt_jumps(g) == 3);
    append(&file_a, FSDJUMP);
    append(&file_b, ALT_FSDJUMP);
    pump(&rx, &mut tracker, h.uplink(), &mut got, |g| alt_jumps(g) == 4);
    watcher.stop();
    assert_eq!(got.opened, 2, "A, then B once; never back");

    // Every event goes to every service's queue before EDDN can send it: once EDDN has all of the jumps forwarded,
    // EDSM and Inara have every event too, and an empty queue then means each was sent or left out.
    let eddn_jumps = |r: &[HttpRequest], system: &str| eddn_bodies(r).iter().filter(|m| m["message"]["StarSystem"] == system).count();
    let a_jumps = got.jumps.len() - alt_jumps(&got);
    assert!(h.wait_for(|r| eddn_jumps(r, "Alt Prime") == alt_jumps(&got) && eddn_jumps(r, "Synuefe BR-L c24-23") == a_jumps), "{got:?}");
    h.uplink().flush();
    h.edsm_status(|s| s.queued == 0 && s.skipped_cmdr.as_deref() == Some("Alt Account"));
    wait_status(&h, |s| s.queued == 0);
    let reqs = h.transport.requests();
    // EDDN: each message names the commander whose journal it came from.
    let eddn = eddn_bodies(&reqs);
    let (mut from_a, mut from_b) = (0, 0);
    for m in &eddn {
        let system = m["message"]["StarSystem"].as_str().unwrap_or_default();
        let who = m["header"]["uploaderID"].as_str().unwrap_or_default();
        match system {
            "Alt Prime" => {
                from_b += 1;
                assert_eq!(who, "Alt Account", "{m}");
            }
            "Synuefe BR-L c24-23" => {
                from_a += 1;
                assert_eq!(who, "Jameson", "{m}");
            }
            _ => {}
        }
    }
    assert!(from_a > 0 && from_b > 0, "both games' jumps reached EDDN: {from_a} and {from_b}");
    // EDSM and Inara are Jameson's: none of Alt Account's play went to them.
    for (account, events) in edsm_posts(&reqs) {
        assert_eq!(account, "Jameson");
        let text = Value::Array(events).to_string();
        assert!(!text.contains("Alt Prime") && !text.contains("Alt Account"), "{text}");
    }
    assert!(edsm_logins(&reqs).iter().all(|c| c == "Jameson"));
    for r in reqs.iter().filter(|r| r.url == inara::API_URL) {
        let body = r.body_text();
        assert!(!body.contains("Alt Prime") && !body.contains("Alt Account"), "{body}");
    }
    assert_eq!(h.uplink().status().edsm.skipped_cmdr.as_deref(), Some("Alt Account"), "B's events were left out, not sent");
}

/// Journal rollover with two games: the watcher can move from Alt Account's journal to a later part of Jameson's
/// (`.02.log`, no `LoadGame` in it). Its lines aren't Alt Account's: with no `Continued` right before, the part starts a
/// session of its own, and nothing goes out as anybody until its commander is known.
#[test]
fn a_later_part_after_another_commanders_journal_is_nobodys() {
    let mut h = Harness::new(UplinkConfig { edsm: edsm_cfg().edsm, ..eddn_cfg() }, RecordingTransport::simulated());
    h.two_commanders();
    h.alt_session();
    h.uplink().flush();
    assert!(h.wait_for(|r| eddn_bodies(r).iter().any(|m| m["message"]["event"] == "FSDJump")));
    h.send(r#""event":"Fileheader", "part":2, "language":"English/UK", "Odyssey":true, "gameversion":"4.4.1.1", "build":"r332841/r0 ""#);
    h.send(r#""event":"FSDJump", "Taxi":false, "Multicrew":false, "StarSystem":"Part Two", "SystemAddress":99, "StarPos":[1.0,2.0,3.0], "Population":0, "JumpDist":5.0, "FuelUsed":0.4, "FuelLevel":7.5"#);
    // Then the part's commander shows, and jumps. The queues keep their order: once that jump is out, whatever became
    // of "Part Two" has happened.
    h.send(LOADGAME);
    h.send(FSDJUMP);
    h.uplink().flush();
    let synuefe = |r: &[HttpRequest]| eddn_bodies(r).iter().filter(|m| m["message"]["StarSystem"] == "Synuefe BR-L c24-23").count();
    assert!(h.wait_for(|r| synuefe(r) == 2 && edsm_logins(r) == ["Jameson"]));
    h.edsm_status(|s| s.queued == 0);
    let reqs = h.transport.requests();
    assert!(eddn_bodies(&reqs).iter().all(|m| m["message"]["StarSystem"] != "Part Two"), "not sent as Alt Account");
    assert!(edsm_posts(&reqs).iter().all(|(_, evs)| !Value::Array(evs.clone()).to_string().contains("Part Two")));
}

/// The app's core restarted on another journal folder (or the same one read again) while Jameson had been playing:
/// the folder's commander, Alt Account, is mid-session, so their first lines come with no `Fileheader` or `LoadGame`
/// before them, and only the app's context says whose they are. They go as Alt Account's, never as Jameson's: EDDN
/// names Alt Account, and Jameson's EDSM account gets nothing of theirs.
#[test]
fn after_a_reset_the_next_lines_are_never_the_last_commanders() {
    let mut h = Harness::new(UplinkConfig { edsm: edsm_cfg().edsm, ..eddn_cfg() }, RecordingTransport::simulated());
    h.two_commanders();
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"] && eddn_bodies(r).iter().any(|m| m["message"]["event"] == "FSDJump")));

    h.uplink().reset_session();
    let alt = UploadContext {
        cmdr: "Alt Account".into(),
        fid: "F2".into(),
        game_version: "4.4.1.1".into(),
        game_build: "r332841/r0 ".into(),
        horizons: Some(true),
        odyssey: Some(true),
        ..h.tracker.context().clone()
    };
    h.uplink().on_event(&live_event(FSDJUMP, Timestamp::now()), &alt);
    h.uplink().flush();
    let jumps_by = |r: &[HttpRequest], who: &str| eddn_bodies(r).iter().filter(|m| m["message"]["event"] == "FSDJump" && m["header"]["uploaderID"] == who).count();
    assert!(h.wait_for(|r| jumps_by(r, "Alt Account") == 1), "the jump goes to EDDN as Alt Account's: {:?}", eddn_bodies(&h.transport.requests()));
    h.edsm_status(|s| s.skipped_cmdr.as_deref() == Some("Alt Account") && s.queued == 0);
    h.settle();
    let reqs = h.transport.requests();
    assert_eq!(jumps_by(&reqs, "Jameson"), 1, "only Jameson's own jump went as his");
    let edsm_jumps: usize = edsm_posts(&reqs).iter().map(|(_, evs)| evs.iter().filter(|e| e["event"] == "FSDJump").count()).sum();
    assert_eq!(edsm_jumps, 1, "Jameson's EDSM account got his own jump only");
}


/// Events that waited for a choice and expired are counted apart from failures.
#[test]
fn held_events_that_expire_are_not_failures() {
    let c = Counters::default();
    expired_count(&c, 3, true);
    expired_count(&c, 1, false);
    let s = c.snapshot(true, 0);
    assert_eq!((s.held_expired, s.failed), (3, 1));
}

/// A `bindings.json` an older version wrote loads. With one commander it means what it meant; with two, a binding to
/// the alt (what case 2 left behind) no longer sends, and one click repairs it.
#[test]
fn an_old_bindings_file_loads_and_a_wrong_one_is_repaired() {
    let cfg = UplinkConfig { edsm: Some(EdsmCredentials { commander_name: "jameson_on_edsm".into(), api_key: "k".into() }), ..UplinkConfig::default() };
    let key = format!("edsm:{:016x}", fingerprint(&["jameson_on_edsm", "k"]));
    let write = |h: &Harness, cmdr: &str| {
        std::fs::write(h.dir.0.join("uplink").join("bindings.json"), json!({ "map": { key.clone(): cmdr } }).to_string()).unwrap();
    };

    // One commander, bound by an older version: uploads as before.
    let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    write(&h, "Jameson");
    h.restart(cfg.clone(), RecordingTransport::simulated());
    h.session();
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]));

    // One commander, but the key was bound to a commander these journals don't hold: nothing is sent, the page offers
    // the one commander there is, and one click sends.
    let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    write(&h, "Somebody Gone");
    h.restart(cfg.clone(), RecordingTransport::simulated());
    h.session();
    h.uplink().flush();
    h.settle();
    assert!(edsm_posts(&h.transport.requests()).is_empty(), "not handed to the one commander there is");
    let owner = h.uplink().status().edsm.owner.expect("a key");
    assert_eq!((owner.cmdr, owner.commanders, owner.previous.as_deref()), (None, vec!["Jameson".to_string()], Some("Somebody Gone")));
    h.uplink().choose_commander(KeyService::Edsm, Some("Jameson"));
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]));

    // Two commanders, bound to the alt by an older version.
    let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    write(&h, "Alt Account");
    h.restart(cfg, RecordingTransport::simulated());
    h.two_commanders();
    h.alt_session();
    h.session();
    h.uplink().flush();
    h.settle();
    assert!(edsm_posts(&h.transport.requests()).is_empty(), "the old binding isn't trusted with two commanders");
    let owner = h.uplink().status().edsm.owner.expect("a key");
    assert_eq!((owner.cmdr, owner.previous.as_deref()), (None, Some("Alt Account")), "the page says whom it went to before");
    h.uplink().choose_commander(KeyService::Edsm, Some("Jameson"));
    assert!(h.wait_for(|r| edsm_logins(r) == ["Jameson"]));
    h.settle();
    assert_eq!(edsm_logins(&h.transport.requests()), ["Jameson"]);
    let file = std::fs::read_to_string(h.dir.0.join("uplink").join("bindings.json")).unwrap();
    assert!(file.contains("\"Jameson\"") && file.contains("chosen"), "{file}");
}

/// A damaged pacing file can say any lock-out time: it never lasts longer than one lock-out, and never overflows.
#[test]
fn a_saved_lockout_is_at_most_one_lockout_long() {
    let now = Timestamp(1_800_000_000);
    assert_eq!(lockout_left(Timestamp(i64::MAX), now), Some(timing().inara_lockout));
    assert_eq!(lockout_left(Timestamp(i64::MIN), now), None);
    assert_eq!(lockout_left(now, now), None);
    assert_eq!(lockout_left(Timestamp(now.0 + 60), now), Some(Duration::from_secs(60)));
}
#[test]
fn inara_lockout_survives_a_restart() {
    let limited = || {
        RecordingTransport::new(|r| {
            if r.url == inara::API_URL {
                Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Too much requests, slow down, cowboy. ;)"}}"#))
            } else {
                simulated_response(r)
            }
        })
    };
    let mut h = Harness::new(inara_cfg(), limited());
    h.session();
    h.uplink().flush();
    // The answer handled (the lock-out is saved before the pause shows), not just the request made.
    wait_status(&h, |s| s.paused.is_some());
    h.restart(inara_cfg(), RecordingTransport::simulated());
    h.send(FSDJUMP);
    h.uplink().flush();
    h.settle();
    assert!(h.transport.requests().is_empty(), "still locked out after a restart");
    assert!(h.uplink().status().inara.paused.is_some());
}

// ---- EDDN pause -----------------------------------------------------------------------------

const DOCKED_CARRIER: &str = r#""event":"Docked", "StationName":"B4Z-LQY", "StationType":"FleetCarrier", "Taxi":false, "Multicrew":false, "StarSystem":"Synuefe BR-L c24-23", "SystemAddress":6406446944978, "MarketID":3704011520, "StationFaction":{ "Name":"FleetCarrier" }, "StationGovernment":"$government_Carrier;", "StationGovernment_Localised":"Private Ownership", "StationServices":[ "dock", "autodock", "commodities", "contacts" ], "StationEconomy":"$economy_Carrier;", "StationEconomy_Localised":"Private Enterprise", "StationEconomies":[ { "Name":"$economy_Carrier;", "Name_Localised":"Private Enterprise", "Proportion":1.000000 } ], "DistFromStarLS":10.5, "LandingPads":{ "Small":4, "Medium":4, "Large":8 }"#;
const UNDOCKED_CARRIER: &str = r#""event":"Undocked", "StationName":"B4Z-LQY", "StationType":"FleetCarrier", "MarketID":3704011520, "Taxi":false, "Multicrew":false"#;

impl Harness {
    fn companion(&mut self, kind: CompanionKind, text: &str) {
        let c = Companion::parse(kind, text).expect("companion parses");
        let ctx = self.tracker.context().clone();
        self.uplink().on_companion(&c, &ctx);
    }

    /// Opens the carrier's commodity market: the journal `Market` event plus Market.json.
    fn open_carrier_market(&mut self) {
        let now = Timestamp::now();
        self.send_at(r#""event":"Market", "MarketID":3704011520, "StationName":"B4Z-LQY", "StationType":"FleetCarrier", "CarrierDockingAccess":"all", "StarSystem":"Synuefe BR-L c24-23""#, now);
        let file = format!(
            r#"{{ "timestamp":"{}", "event":"Market", "MarketID":3704011520, "StationName":"B4Z-LQY", "StationType":"FleetCarrier", "CarrierDockingAccess":"all", "StarSystem":"Synuefe BR-L c24-23", "Items":[ {{ "id":128668547, "Name":"$unknownartifact_name;", "Name_Localised":"Thargoid Sensor", "Category":"$MARKET_category_salvage;", "Category_Localised":"Salvage", "BuyPrice":0, "SellPrice":30418000, "MeanPrice":0, "StockBracket":0, "DemandBracket":2, "Stock":0, "Demand":15, "Consumer":true, "Producer":false, "Rare":false }} ] }}"#,
            now.to_iso()
        );
        self.companion(CompanionKind::Market, &file);
    }
}

fn commodity_count(reqs: &[HttpRequest]) -> usize {
    eddn_bodies(reqs).iter().filter(|b| b["$schemaRef"].as_str().is_some_and(|s| s.contains("/commodity/"))).count()
}

fn paused(on: bool) -> UplinkConfig {
    UplinkConfig { eddn_paused: on, ..eddn_cfg() }
}

#[test]
fn eddn_market_data_waits_until_undocking() {
    let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
    h.session();
    h.send(DOCKED_CARRIER);
    h.open_carrier_market();
    assert!(h.wait_for(|r| eddn_bodies(r).iter().any(|b| b["message"]["event"] == "Docked")), "the docking itself is shared at once");
    h.settle();
    assert_eq!(commodity_count(&h.transport.requests()), 0, "prices are held while docked");
    h.send(UNDOCKED_CARRIER);
    assert!(h.wait_for(|r| commodity_count(r) == 1), "and sent after undocking");
}

#[test]
fn eddn_pause_while_docked_keeps_the_market_private() {
    let mut h = Harness::new(eddn_cfg(), RecordingTransport::simulated());
    h.session();
    h.send(DOCKED_CARRIER);
    h.open_carrier_market();
    // The commander spots a deal and presses Pause before leaving.
    assert!(h.wait_for(|r| eddn_bodies(r).iter().any(|b| b["message"]["event"] == "Docked")));
    h.uplink().set_config(paused(true));
    h.settle();
    let before = eddn_bodies(&h.transport.requests()).len();
    h.send(UNDOCKED_CARRIER);
    h.send(FSDJUMP);
    h.uplink().flush();
    h.settle();
    let reqs = h.transport.requests();
    assert_eq!(commodity_count(&reqs), 0, "held prices were dropped, not sent");
    assert_eq!(eddn_bodies(&reqs).len(), before, "nothing at all is sent while paused");
    assert!(!h.uplink().status().eddn.enabled, "status shows EDDN as not sending");
    // Resume: new data flows again.
    h.uplink().set_config(paused(false));
    h.send(FSDJUMP);
    assert!(h.wait_for(|r| eddn_bodies(r).len() > before), "sending resumes");
}

// ---- EDSM, Inara and EDAstro pause ----------------------------------------------------------

/// The journal events EDSM was sent.
fn edsm_events(reqs: &[HttpRequest]) -> Vec<String> {
    reqs.iter()
        .filter(|r| r.url == edsm::JOURNAL_URL)
        .flat_map(|p| {
            let f = form_urldecode(&p.body_text());
            let m = f.into_iter().find(|(k, _)| k == "message").map(|(_, v)| v).unwrap_or_default();
            serde_json::from_str::<Vec<Value>>(&m).unwrap_or_default()
        })
        .filter_map(|e| e["event"].as_str().map(str::to_string))
        .collect()
}

/// The event names Inara was sent.
fn inara_events(reqs: &[HttpRequest]) -> Vec<String> {
    reqs.iter()
        .filter(|r| r.url == inara::API_URL)
        .flat_map(|p| serde_json::from_str::<Value>(&p.body_text()).ok().and_then(|b| b["events"].as_array().cloned()).unwrap_or_default())
        .filter_map(|e| e["eventName"].as_str().map(str::to_string))
        .collect()
}

/// Paused as EDDN is: nothing goes out while paused (not even a key check or a list download), what was waiting is
/// dropped, and what happened meanwhile isn't sent after resuming either.
#[test]
fn edsm_inara_and_edastro_pause_like_eddn() {
    let on = UplinkConfig { edsm: edsm_cfg().edsm, inara: inara_cfg().inara, edastro: true, ..UplinkConfig::default() };
    let pause = |p: bool| UplinkConfig { edsm_paused: p, inara_paused: p, edastro_paused: p, ..on.clone() };
    let mut h = Harness::new(pause(true), RecordingTransport::simulated());
    h.session();
    h.send(DISCOVERY);
    h.send(ORGANIC);
    h.uplink().flush();
    h.settle();
    assert!(h.transport.requests().is_empty(), "nothing at all goes out while paused");
    let st = h.uplink().status();
    assert_eq!((st.edsm.queued, st.inara.queued, st.edastro.queued), (0, 0, 0), "nothing is kept to send later");
    assert!(!st.edsm.enabled && !st.inara.enabled && !st.edastro.enabled, "status shows them as not sending");

    h.uplink().set_config(pause(false));
    h.send(FSDJUMP);
    h.send(ORGANIC);
    h.uplink().flush();
    assert!(h.wait_for(|r| edsm_events(r).iter().any(|e| e == "FSDJump") && !inara_events(r).is_empty() && r.iter().any(|q| q.url == edastro::JOURNAL_URL)));
    h.settle();
    let reqs = h.transport.requests();
    let edsm = edsm_events(&reqs);
    assert!(!edsm.iter().any(|e| e == "LoadGame" || e == "FSSDiscoveryScan"), "only what happened after resuming: {edsm:?}");
    let inara = inara_events(&reqs);
    assert!(inara.iter().any(|e| e == "addCommanderTravelFSDJump"), "{inara:?}");
    assert!(!inara.iter().any(|e| e == "setCommanderCredits"), "the login during the pause isn't sent: {inara:?}");
    let edastro: Vec<Value> = reqs.iter().filter(|r| r.url == edastro::JOURNAL_URL).flat_map(|p| serde_json::from_str::<Vec<Value>>(&p.body_text()).unwrap_or_default()).collect();
    assert_eq!(edastro.iter().filter(|e| e["event"] == "ScanOrganic").count(), 1, "one scan after resuming, none from the pause");
}

const MISSION_ACCEPTED: &str = r#""event":"MissionAccepted", "Faction":"Sacra Oculus", "Name":"Mission_Courier", "LocalisedName":"Courier", "DestinationSystem":"Sol", "DestinationStation":"Abraham Lincoln", "Expiry":"2030-01-01T00:00:00Z", "Wing":false, "Influence":"++", "Reputation":"++", "Reward":50000, "MissionID":999"#;
const MISSION_COMPLETED: &str = r#""event":"MissionCompleted", "Faction":"Sacra Oculus", "Name":"Mission_Courier_name", "MissionID":999, "DestinationSystem":"Sol", "DestinationStation":"Abraham Lincoln", "Reward":50000, "FactionEffects":[ { "Faction":"Sacra Oculus", "Effects":[ ], "Influence":[ { "SystemAddress":6406446944978, "Trend":"UpGood", "Influence":"++" } ], "ReputationTrend":"UpGood", "Reputation":"++" } ]"#;
const RANKS: [&str; 2] = [
    r#""event":"Rank", "Combat":1, "Trade":4, "Explore":6, "Soldier":0, "Exobiologist":2, "Empire":7, "Federation":1, "CQC":0"#,
    r#""event":"Progress", "Combat":30, "Trade":46, "Explore":78, "Soldier":0, "Exobiologist":35, "Empire":37, "Federation":100, "CQC":0"#,
];

/// A mission handed in while Inara was paused isn't sent when it resumes, nor one handed in before Inara was switched
/// on: the profile sync the app runs then (`sync_inara_profile`) sends the commander's state, never what was done.
#[test]
fn a_profile_sync_never_sends_a_past_mission() {
    let at = Timestamp(Timestamp::now().0 - 120);
    let session = [FILEHEADER, LOADGAME, RANKS[0], RANKS[1], FSDJUMP, MISSION_ACCEPTED, MISSION_COMPLETED];
    let lines = || -> Vec<RawEvent> { session.iter().map(|b| live_event(b, at).raw).collect() };
    let synced = |h: &Harness| h.wait_for(|r| inara_events(r).iter().any(|e| e == "setCommanderRankPilot"));

    // Accepted, paused, handed in, resumed (the app resumes, then syncs the profile).
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    for b in &session[..6] {
        h.send_at(b, at);
    }
    h.uplink().set_config(UplinkConfig { inara_paused: true, ..inara_cfg() });
    h.send_at(MISSION_COMPLETED, at);
    h.uplink().set_config(inara_cfg());
    h.uplink().sync_inara_profile(lines(), h.tracker.context());
    h.uplink().flush();
    assert!(synced(&h), "the profile is synced");
    h.settle();
    let sent = inara_events(&h.transport.requests());
    assert!(!sent.iter().any(|e| e.starts_with("setCommanderMission")), "the hand-in during the pause stays out: {sent:?}");

    // Handed in, then Inara switched on.
    let mut h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    for b in &session {
        h.send_at(b, at);
    }
    h.uplink().set_config(inara_cfg());
    h.uplink().sync_inara_profile(lines(), h.tracker.context());
    h.uplink().flush();
    assert!(synced(&h), "the profile is synced");
    h.settle();
    let sent = inara_events(&h.transport.requests());
    assert!(!sent.iter().any(|e| e.contains("Mission")), "nothing from before sync was on: {sent:?}");
}

/// A ship sold before the profile sync (earlier in the session) isn't put back in the commander's Inara fleet, and the
/// sale isn't sent: the sync states how the session ended.
#[test]
fn a_profile_sync_never_brings_back_a_sold_ship() {
    let at = Timestamp(Timestamp::now().0 - 120);
    let stored = r#""event":"StoredShips", "StationName":"Beta Hub", "MarketID":222, "StarSystem":"Beta", "ShipsHere":[ { "ShipID":4, "ShipType":"dolphin", "Value":1, "Hot":false }, { "ShipID":7, "ShipType":"cobramkiii", "Value":1, "Hot":false } ], "ShipsRemote":[ ]"#;
    let sold = r#""event":"ShipyardSell", "ShipType":"dolphin", "SellShipID":4, "ShipPrice":1, "MarketID":222"#;
    let session = [FILEHEADER, LOADGAME, FSDJUMP, stored, sold];
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    h.history(&session);
    h.uplink().sync_inara_profile(session.iter().map(|b| live_event(b, at).raw).collect(), h.tracker.context());
    h.uplink().flush();
    let ships = |reqs: &[HttpRequest]| -> Vec<u64> {
        reqs.iter()
            .filter(|r| r.url == inara::API_URL)
            .flat_map(|p| serde_json::from_str::<Value>(&p.body_text()).ok().and_then(|b| b["events"].as_array().cloned()).unwrap_or_default())
            .filter(|e| e["eventName"] == "setCommanderShip")
            .filter_map(|e| e["eventData"]["shipGameID"].as_u64())
            .collect()
    };
    assert!(h.wait_for(|r| ships(r).contains(&7)), "the profile is synced");
    h.settle();
    let reqs = h.transport.requests();
    assert!(!ships(&reqs).contains(&4), "the sold ship stays sold: {:?}", ships(&reqs));
    assert!(!inara_events(&reqs).iter().any(|e| e == "delCommanderShip"), "the sale isn't sent: {:?}", inara_events(&reqs));
}

/// A profile sync leaves out what the game wrote inside an Operation, as live syncing does: an Operation left before
/// the sync, or one the game was closed in.
#[test]
fn a_profile_sync_leaves_out_what_happened_inside_an_operation() {
    let at = Timestamp(Timestamp::now().0 - 120);
    let cases: [(&str, &[&str]); 2] = [
        ("left before the sync", &[FILEHEADER, LOADGAME, OPERATION, RANKS[0], RANKS[1], MAIN_GAME, FSDJUMP]),
        ("closed inside it", &[FILEHEADER, LOADGAME, FSDJUMP, OPERATION, RANKS[0], RANKS[1], SHUTDOWN]),
    ];
    for (what, session) in cases {
        let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
        h.history(session);
        let lines: Vec<RawEvent> = session.iter().map(|b| live_event(b, at).raw).collect();
        h.uplink().sync_inara_profile(lines, h.tracker.context());
        h.uplink().flush();
        assert!(h.wait_for(|r| inara_events(r).iter().any(|e| e == "setCommanderReputationMinorFaction")), "{what}: the profile is synced");
        h.settle();
        let sent = inara_events(&h.transport.requests());
        assert!(!sent.iter().any(|e| e == "setCommanderRankPilot"), "{what}: the ranks written inside the Operation stay out: {sent:?}");
    }
}

/// Pausing drops what was queued but not sent yet, as switching a service off does.
#[test]
fn pausing_drops_the_queue() {
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    h.session();
    // The test timings gather Inara's events until a flush: they wait in the queue.
    assert!(h.wait_for(|_| h.uplink().status().inara.queued > 0));
    h.uplink().set_config(UplinkConfig { inara_paused: true, ..inara_cfg() });
    h.uplink().flush();
    wait_status(&h, |s| s.queued == 0);
    h.settle();
    assert!(inara_events(&h.transport.requests()).is_empty(), "nothing of it was sent");
}

// ---- Inara: who is this key, and syncing the current profile -------------------------------

fn wait_status(h: &Harness, pred: impl Fn(&ServiceStatus) -> bool) -> ServiceStatus {
    wait_until(|| h.uplink().status().inara, pred)
}

#[test]
fn inara_check_rides_along_with_the_first_batch() {
    let mut h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    assert!(h.uplink().status().inara.checking, "a configured key is confirmed every run");
    h.session();
    h.uplink().flush();
    // The status reads its fields one at a time while the sender sets them: wait for the whole answer handled.
    let st = wait_status(&h, |s| s.account.is_some() && !s.checking && s.sent > 0);
    let account = st.account.clone().expect("account confirmed");
    assert_eq!(account.name, "Jameson");
    assert_eq!(account.url.as_deref(), Some("https://inara.cz/elite/cmdr/1/"));
    let posts = h.transport.requests_to(inara::API_URL);
    assert_eq!(posts.len(), 1, "no extra request for the check");
    let body: Value = serde_json::from_str(&posts[0].body_text()).unwrap();
    assert_eq!(body["events"][0]["eventName"], "getCommanderProfile");
    assert_eq!(st.failed, 0);
    assert!(st.last_error.is_none(), "{st:?}");
}

/// A last session too old to upload, but with a valid journal-derived identity.
fn stale_inara_snapshot(h: &Harness) {
    let then = Timestamp(Timestamp::now().0 - 45 * 86400);
    let events: Vec<RawEvent> = [FILEHEADER, LOADGAME, FSDJUMP].iter().map(|b| live_event(b, then).raw).collect();
    let mut tracker = ContextTracker::new();
    for e in &events {
        tracker.apply(e);
    }
    h.uplink().sync_inara_profile(events, tracker.context());
}

#[test]
fn inara_new_key_waits_for_identity_and_checks_after_stale_events_expire() {
    let h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    h.uplink().set_config(inara_cfg());
    h.settle();
    assert!(h.transport.requests_to(inara::API_URL).is_empty(), "no identity-less check");
    let waiting = h.uplink().status().inara;
    assert!(waiting.checking && waiting.waiting_for_commander, "the page can say what the check waits for: {waiting:?}");
    stale_inara_snapshot(&h);
    // The answer and the dropping of the stale events happen in the same sender pass, in either order under load.
    let st = wait_status(&h, |s| s.account.is_some() && s.queued == 0);
    assert!(!st.waiting_for_commander);
    assert_eq!(st.account.map(|a| a.name), Some("Jameson".into()));
    let posts = h.transport.requests_to(inara::API_URL);
    assert_eq!(posts.len(), 1);
    let body: Value = serde_json::from_str(&posts[0].body_text()).unwrap();
    assert_eq!(body["header"]["commanderName"], "Jameson");
    assert_eq!(body["header"]["commanderFrontierID"], "F1");
    assert_eq!(body["events"].as_array().map(Vec::len), Some(1), "just the check");
    assert_eq!(body["events"][0]["eventName"], "getCommanderProfile");
    assert_eq!(st.queued, 0, "stale state events were discarded");
    assert_eq!(st.sent, 0, "profile lookup is not a journal upload");
    // Removing the key forgets the account.
    h.uplink().set_config(UplinkConfig::default());
    assert!(h.uplink().status().inara.account.is_none());
}

#[test]
fn inara_check_again_right_after_a_request_is_still_sent() {
    let h = Harness::new(UplinkConfig::default(), RecordingTransport::simulated());
    h.uplink().set_config(inara_cfg());
    stale_inara_snapshot(&h);
    assert!(h.wait_for(|r| r.iter().any(|q| q.url == inara::API_URL)));
    // "Check again" within the request spacing: the check waits it out, then goes.
    h.uplink().check_inara();
    assert!(h.wait_for(|r| r.iter().filter(|q| q.url == inara::API_URL).count() >= 2), "second check never sent");
    let posts = h.transport.requests_to(inara::API_URL);
    let body: Value = serde_json::from_str(&posts[1].body_text()).unwrap();
    assert_eq!(body["events"][0]["eventName"], "getCommanderProfile");
    wait_status(&h, |s| !s.checking && s.account.as_ref().is_some_and(|a| a.name == "Jameson"));
}

#[test]
fn inara_rejected_key_is_reported() {
    let t = RecordingTransport::new(|r| {
        if r.url == inara::API_URL {
            Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Invalid API key."}}"#))
        } else {
            simulated_response(r)
        }
    });
    let h = Harness::new(UplinkConfig::default(), t);
    h.uplink().set_config(inara_cfg());
    stale_inara_snapshot(&h);
    let st = wait_status(&h, |s| s.paused.is_some() && !s.checking);
    assert!(st.paused.as_deref().unwrap_or_default().contains("Invalid API key"));
    assert!(st.account.is_none(), "{st:?}");
}

#[test]
fn inara_manual_check_can_retry_a_header_rejection() {
    let attempts = AtomicU64::new(0);
    let t = RecordingTransport::new(move |r| {
        if r.url == inara::API_URL && attempts.fetch_add(1, Ordering::Relaxed) == 0 {
            Ok(HttpResponse::new(200, r#"{"header":{"eventStatus":400,"eventStatusText":"Invalid commander update"}}"#))
        } else {
            simulated_response(r)
        }
    });
    let h = Harness::new(inara_cfg(), t);
    stale_inara_snapshot(&h);
    let st = wait_status(&h, |s| s.paused.is_some());
    assert!(st.paused.is_some());
    h.settle();
    assert_eq!(h.transport.requests_to(inara::API_URL).len(), 1, "no automatic retry after rejection");
    h.uplink().check_inara();
    let st = wait_status(&h, |s| s.account.is_some() && s.paused.is_none());
    assert_eq!(st.account.map(|a| a.name), Some("Jameson".into()));
    let posts = h.transport.requests_to(inara::API_URL);
    assert_eq!(posts.len(), 2);
    for post in posts {
        let body: Value = serde_json::from_str(&post.body_text()).unwrap();
        assert_eq!(body["header"]["commanderName"], "Jameson");
        assert_eq!(body["header"]["commanderFrontierID"], "F1");
        assert_eq!(body["events"].as_array().map(Vec::len), Some(1));
    }
}

#[test]
fn inara_profile_snapshot_sends_current_state_only() {
    let h = Harness::new(inara_cfg(), RecordingTransport::simulated());
    // A session that started three hours ago (live syncing would refuse events that old).
    let then = Timestamp(Timestamp::now().0 - 3 * 3600);
    let bodies = [
        FILEHEADER,
        LOADGAME,
        r#""event":"Rank", "Combat":1, "Trade":4, "Explore":6, "Soldier":0, "Exobiologist":2, "Empire":7, "Federation":1, "CQC":0"#,
        r#""event":"Progress", "Combat":30, "Trade":46, "Explore":78, "Soldier":0, "Exobiologist":35, "Empire":37, "Federation":100, "CQC":0"#,
        FSDJUMP,
        r#""event":"Cargo", "Vessel":"Ship", "Count":0, "Inventory":[ ]"#,
    ];
    let events: Vec<RawEvent> = bodies.iter().map(|b| live_event(b, then).raw).collect();
    let mut tracker = ContextTracker::new();
    for e in &events {
        tracker.apply(e);
    }
    h.uplink().sync_inara_profile(events, tracker.context());
    assert!(h.wait_for(|r| r.iter().any(|q| q.url == inara::API_URL)));
    h.settle();
    let names: Vec<String> = h
        .transport
        .requests_to(inara::API_URL)
        .iter()
        .flat_map(|p| {
            let v: Value = serde_json::from_str(&p.body_text()).unwrap();
            v["events"].as_array().cloned().unwrap_or_default()
        })
        .filter_map(|e| e["eventName"].as_str().map(str::to_string))
        .filter(|n| n != "getCommanderProfile")
        .collect();
    assert!(names.contains(&"setCommanderRankPilot".to_string()), "{names:?}");
    assert!(names.iter().all(|n| inara::is_state(n)), "only current state, no past activity: {names:?}");
    assert!(h.transport.requests().iter().all(|r| r.url == inara::API_URL), "nothing goes to EDDN or EDSM");
}
