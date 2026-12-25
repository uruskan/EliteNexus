//! Pure-Rust RogueBeacon WebSocket client with 2-tier Ed25519 verification, credit-paced replay,
//! pure-Rust `ruzstd` `RBB1` batch decoding, and automatic mirror failover.
//!
//! Self-contained inside `nexus-eddn` so public Elite Nexus CI builds cleanly without depending on
//! the private RogueBeacon server repository.

use crate::decode::headline;
use crate::stats::{EddnStats, now_ms};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::{SinkExt, StreamExt};
use nexus_galaxy::{GalaxyDb, Ingest, eddn_schema_name};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

/// Pinned offline RogueBeacon Root public key (never rotated on VPS migration; signs operational
/// origin certificates and `mirrors.json`).
pub const ROGUEBEACON_ROOT_PUBKEY_HEX: &str =
    "bd6a51eee38941b696da524b38c6d37b9b1b244f1a1cc75819cb754981d1a0c6";

/// Default RogueBeacon stream endpoints (Origin EU1 + Mirror EU2 failover).
pub const ROGUEBEACON_ENDPOINTS: &[&str] = &[
    "wss://rb.piramittek.com/v1/stream",
    "wss://rb-eu2.piramittek.com/v1/stream",
];

const LOG_ID: &str = "rb-live-v1";
const BATCH_MAGIC: &[u8; 4] = b"RBB1";
const MAX_BATCH_UNCOMPRESSED: usize = 16 << 20;
const MAX_ENTRY_PAYLOAD: usize = 4 << 20;
const REPLAY_CREDIT_BATCH: u32 = 2000;
/// Replay waits for the database while this many items are queued (`GalaxyDb::pending`).
const DB_PENDING_HIGH_WATER: usize = 2000;
/// A connection that was lost for no longer than this goes on from where it stopped, whatever `catch_up` says.
const SHORT_GAP: Duration = Duration::from_secs(10 * 60);
const TRANSPORT_WATCHDOG: Duration = Duration::from_secs(60);

const DOMAIN_CERT: &[u8] = b"roguebeacon.cert.v1\0";
const DOMAIN_ENTRY: &[u8] = b"roguebeacon.entry.v1\0";
const DOMAIN_STH: &[u8] = b"roguebeacon.sth.v1\0";

#[derive(Debug, Clone, Deserialize)]
struct KeyCert {
    root_key_id: String,
    key_id: String,
    pubkey: String,
    log_id: String,
    role: String,
    not_before_unix: i64,
    not_after_unix: i64,
    root_sig: String,
}

#[derive(Debug, Clone, Deserialize)]
struct EddnBridgeStatus {
    connected: bool,
    last_msg_ms: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct SignedTreeHead {
    log_id: String,
    head_seq: u64,
    min_seq: u64,
    ts_ms: i64,
    head_entry_hash: String,
    merkle_root: String,
    last_event_ms: i64,
    eddn_bridge: EddnBridgeStatus,
    global_msgs_per_min: u64,
    key_id: String,
    sig: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ServerMsg {
    Welcome {
        server_id: String,
        log_id: String,
        key_cert: Box<KeyCert>,
        sth: Box<SignedTreeHead>,
    },
    Heartbeat {
        sth: SignedTreeHead,
    },
    CaughtUp {
        seq: u64,
        replayed: u64,
    },
    Error {
        code: String,
        message: String,
    },
    Pong {
        #[allow(dead_code)]
        ts_ms: i64,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ClientMsg<'a> {
    Subscribe {
        after_seq: Option<u64>,
        on_expired: &'a str,
        encoding: &'a str,
        replay_credit: u32,
        filter: SubscribeFilter<'a>,
    },
    Credit {
        n: u32,
    },
}

#[derive(Debug, Serialize)]
struct SubscribeFilter<'a> {
    preset: &'a str,
    exclude_legacy: bool,
}

struct WireEntry {
    seq: u64,
    ts_ms: i64,
    source: u8,
    origin_key_id: [u8; 8],
    schema: String,
    event: String,
    prev_hash: [u8; 32],
    sig: [u8; 64],
    raw_payload: Vec<u8>,
}

struct WireBatch {
    is_replay: bool,
    entries: Vec<WireEntry>,
}

fn key_id(pk: &VerifyingKey) -> [u8; 8] {
    let d = Sha256::digest(pk.as_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&d[..8]);
    out
}

fn decode_hex_fixed<const N: usize>(s: &str) -> Result<[u8; N], String> {
    let clean = s.trim().strip_prefix("ed25519:").unwrap_or(s.trim());
    let raw = hex::decode(clean).map_err(|e| e.to_string())?;
    raw.try_into()
        .map_err(|v: Vec<u8>| format!("expected {N} bytes, got {}", v.len()))
}

fn put_str(buf: &mut Vec<u8>, s: &str) -> Result<(), String> {
    let len = u16::try_from(s.len()).map_err(|_| "string too long".to_string())?;
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

fn hash_str(h: &mut Sha256, s: &str) -> Result<(), String> {
    let len = u16::try_from(s.len()).map_err(|_| "string too long".to_string())?;
    h.update(len.to_be_bytes());
    h.update(s.as_bytes());
    Ok(())
}

fn verify_cert(cert: &KeyCert, root_pk: &VerifyingKey, expected_log_id: &str, now_unix: i64) -> Result<VerifyingKey, String> {
    if cert.log_id != expected_log_id {
        return Err(format!("log_id mismatch: {}", cert.log_id));
    }
    if now_unix < cert.not_before_unix || now_unix > cert.not_after_unix {
        return Err("origin certificate expired or not yet valid".into());
    }
    if cert.root_key_id != hex::encode(key_id(root_pk)) {
        return Err("certificate root_key_id mismatch".into());
    }
    let pk_bytes: [u8; 32] = decode_hex_fixed(&cert.pubkey)?;
    let origin_pk = VerifyingKey::from_bytes(&pk_bytes).map_err(|e| e.to_string())?;
    if cert.key_id != hex::encode(key_id(&origin_pk)) {
        return Err("certificate key_id mismatch".into());
    }
    let root_kid: [u8; 8] = decode_hex_fixed(&cert.root_key_id)?;
    let kid: [u8; 8] = decode_hex_fixed(&cert.key_id)?;
    let mut pre = Vec::with_capacity(128);
    pre.extend_from_slice(DOMAIN_CERT);
    pre.extend_from_slice(&root_kid);
    pre.extend_from_slice(&kid);
    pre.extend_from_slice(&pk_bytes);
    put_str(&mut pre, &cert.log_id)?;
    put_str(&mut pre, &cert.role)?;
    pre.extend_from_slice(&cert.not_before_unix.to_be_bytes());
    pre.extend_from_slice(&cert.not_after_unix.to_be_bytes());
    let sig_bytes: [u8; 64] = decode_hex_fixed(&cert.root_sig)?;
    root_pk
        .verify(&pre, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| "invalid root signature on origin certificate".to_string())?;
    Ok(origin_pk)
}

fn verify_sth(sth: &SignedTreeHead, origin_pk: &VerifyingKey) -> Result<(), String> {
    if sth.key_id != hex::encode(key_id(origin_pk)) {
        return Err("STH key_id mismatch".into());
    }
    let head_hash: [u8; 32] = decode_hex_fixed(&sth.head_entry_hash)?;
    let merkle: [u8; 32] = decode_hex_fixed(&sth.merkle_root)?;
    let kid: [u8; 8] = decode_hex_fixed(&sth.key_id)?;
    let mut pre = Vec::with_capacity(160);
    pre.extend_from_slice(DOMAIN_STH);
    put_str(&mut pre, &sth.log_id)?;
    pre.extend_from_slice(&sth.head_seq.to_be_bytes());
    pre.extend_from_slice(&sth.min_seq.to_be_bytes());
    pre.extend_from_slice(&sth.ts_ms.to_be_bytes());
    pre.extend_from_slice(&head_hash);
    pre.extend_from_slice(&merkle);
    pre.extend_from_slice(&sth.last_event_ms.to_be_bytes());
    pre.push(u8::from(sth.eddn_bridge.connected));
    pre.extend_from_slice(&sth.eddn_bridge.last_msg_ms.to_be_bytes());
    pre.extend_from_slice(&sth.global_msgs_per_min.to_be_bytes());
    pre.extend_from_slice(&kid);
    let sig_bytes: [u8; 64] = decode_hex_fixed(&sth.sig)?;
    origin_pk
        .verify(&pre, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| "invalid signature on STH".to_string())
}

fn verify_entry(e: &WireEntry, log_id: &str, origin_pk: &VerifyingKey) -> Result<[u8; 32], String> {
    if e.origin_key_id != key_id(origin_pk) {
        return Err("entry origin_key_id mismatch".into());
    }
    let payload_hash = Sha256::digest(&e.raw_payload);
    let mut h = Sha256::new();
    h.update(DOMAIN_ENTRY);
    hash_str(&mut h, log_id)?;
    h.update(e.seq.to_be_bytes());
    h.update(e.ts_ms.to_be_bytes());
    h.update([e.source]);
    h.update(e.origin_key_id);
    hash_str(&mut h, &e.schema)?;
    hash_str(&mut h, &e.event)?;
    h.update(e.prev_hash);
    h.update(payload_hash);
    let entry_hash: [u8; 32] = h.finalize().into();
    origin_pk
        .verify(&entry_hash, &Signature::from_bytes(&e.sig))
        .map_err(|_| format!("invalid Ed25519 signature at seq {}", e.seq))?;
    Ok(entry_hash)
}

fn decode_zstd_batch(compressed: &[u8]) -> Result<WireBatch, String> {
    let mut dec = ruzstd::decoding::StreamingDecoder::new(compressed).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    (&mut dec)
        .take((MAX_BATCH_UNCOMPRESSED + 1) as u64)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    if out.len() > MAX_BATCH_UNCOMPRESSED {
        return Err("batch exceeds 16 MiB uncompressed limit".into());
    }
    if out.len() < 9 || &out[..4] != BATCH_MAGIC {
        return Err("invalid RBB1 batch header".into());
    }
    let is_replay = (out[4] & 1) != 0;
    let count = u32::from_be_bytes(out[5..9].try_into().unwrap()) as usize;
    let mut cur = &out[9..];
    let mut entries = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let seq = take_u64(&mut cur)?;
        let ts_ms = take_i64(&mut cur)?;
        let source = take_u8(&mut cur)?;
        let origin_key_id = take_fixed::<8>(&mut cur)?;
        let s_len = take_u16(&mut cur)? as usize;
        let schema = std::str::from_utf8(take_slice(&mut cur, s_len)?)
            .map_err(|e| e.to_string())?
            .to_string();
        let e_len = take_u16(&mut cur)? as usize;
        let event = std::str::from_utf8(take_slice(&mut cur, e_len)?)
            .map_err(|e| e.to_string())?
            .to_string();
        let prev_hash = take_fixed::<32>(&mut cur)?;
        let sig = take_fixed::<64>(&mut cur)?;
        let p_len = take_u32(&mut cur)? as usize;
        if p_len > MAX_ENTRY_PAYLOAD {
            return Err("entry payload exceeds 4 MiB limit".into());
        }
        let raw_payload = take_slice(&mut cur, p_len)?.to_vec();
        entries.push(WireEntry {
            seq,
            ts_ms,
            source,
            origin_key_id,
            schema,
            event,
            prev_hash,
            sig,
            raw_payload,
        });
    }
    Ok(WireBatch { is_replay, entries })
}

fn take_slice<'a>(cur: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    if cur.len() < n {
        return Err("unexpected EOF in RBB1 batch".into());
    }
    let (h, t) = cur.split_at(n);
    *cur = t;
    Ok(h)
}

fn take_fixed<const N: usize>(cur: &mut &[u8]) -> Result<[u8; N], String> {
    Ok(take_slice(cur, N)?.try_into().unwrap())
}

fn take_u8(cur: &mut &[u8]) -> Result<u8, String> {
    Ok(take_fixed::<1>(cur)?[0])
}
fn take_u16(cur: &mut &[u8]) -> Result<u16, String> {
    Ok(u16::from_be_bytes(take_fixed::<2>(cur)?))
}
fn take_u32(cur: &mut &[u8]) -> Result<u32, String> {
    Ok(u32::from_be_bytes(take_fixed::<4>(cur)?))
}
fn take_u64(cur: &mut &[u8]) -> Result<u64, String> {
    Ok(u64::from_be_bytes(take_fixed::<8>(cur)?))
}
fn take_i64(cur: &mut &[u8]) -> Result<i64, String> {
    Ok(i64::from_be_bytes(take_fixed::<8>(cur)?))
}

/// Where to resume the feed: after the saved cursor when everything missed is wanted (`catch_up`) or the connection was
/// only lost for a moment (`last_heard_ms`: the last frame of this run), otherwise from now on (`None`). `floor` is the
/// head this run started from when it skipped ahead, in case a quick reconnect runs before that cursor commits.
fn resume_after(saved: Option<u64>, floor: Option<u64>, catch_up: bool, last_heard_ms: Option<i64>, now_ms: i64) -> Option<u64> {
    let short_gap = last_heard_ms.is_some_and(|t| now_ms.saturating_sub(t) <= SHORT_GAP.as_millis() as i64);
    saved.max(floor).filter(|_| catch_up || short_gap)
}

async fn sleep_or_stop(d: Duration, stop: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(d) => false,
        _ = stop.changed() => true,
    }
}

/// Runs the persistent RogueBeacon WebSocket subscriber loop with mirror failover, Ed25519
/// verification, atomic cursor persistence, and credit-paced replay.
pub(crate) async fn run_loop(
    cfg: crate::EddnConfig,
    db: GalaxyDb,
    stats: Arc<EddnStats>,
    mut stop: watch::Receiver<bool>,
) {
    // Workspace crates enable both `aws-lc-rs` (reqwest) and `ring` (ureq/ehttp) on rustls, so
    // rustls cannot auto-select a process default; install `ring` idempotently before WSS connect.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let mut endpoints = vec![cfg.endpoint];
    endpoints.extend(cfg.failover_endpoints);
    let connect_timeout = cfg.connect_timeout;
    let backoff_min = cfg.backoff_min;
    let backoff_max = cfg.backoff_max;
    let cfg_catch_up = cfg.catch_up;

    let root_pk = match decode_hex_fixed::<32>(&cfg.root_pubkey)
        .and_then(|b| VerifyingKey::from_bytes(&b).map_err(|e| e.to_string()))
    {
        Ok(pk) => pk,
        Err(e) => {
            tracing::error!(error = %e, "invalid RogueBeacon pinned root pubkey");
            stats.set_error(format!("invalid root key: {e}"));
            return;
        }
    };

    stats.set_heartbeated(true);
    let stored = stats.stored_counter();
    let mut backoff = backoff_min;
    let mut ep_idx = 0usize;
    let mut last_heard_ms: Option<i64> = None;
    let mut session_floor: Option<(String, u64)> = None;

    loop {
        if *stop.borrow() || endpoints.is_empty() {
            break;
        }
        let url = &endpoints[ep_idx % endpoints.len()];
        ep_idx = ep_idx.wrapping_add(1);
        tracing::info!(endpoint = %url, "connecting to RogueBeacon");

        let attempt = tokio::select! {
            r = tokio::time::timeout(connect_timeout, tokio_tungstenite::connect_async(url.as_str())) => r,
            _ = stop.changed() => break,
        };
        let (ws, _) = match attempt {
            Ok(Ok(pair)) => pair,
            Ok(Err(e)) => {
                tracing::warn!(endpoint = %url, error = %e, retry_in = ?backoff, "RogueBeacon connect failed");
                stats.set_error(format!("connect: {e}"));
                if sleep_or_stop(backoff, &mut stop).await {
                    break;
                }
                backoff = (backoff * 2).min(backoff_max);
                continue;
            }
            Err(_) => {
                tracing::warn!(endpoint = %url, retry_in = ?backoff, "RogueBeacon connect timed out");
                stats.set_error("connect: timed out");
                if sleep_or_stop(backoff, &mut stop).await {
                    break;
                }
                backoff = (backoff * 2).min(backoff_max);
                continue;
            }
        };

        let (mut tx, mut rx) = ws.split();

        // 1. Expect Welcome and verify Origin KeyCert + initial STH against pinned root_pk.
        let first = tokio::select! {
            m = tokio::time::timeout(Duration::from_secs(15), rx.next()) => m,
            _ = stop.changed() => break,
        };
        let Some(Ok(Message::Text(txt))) = first.ok().flatten() else {
            stats.set_error("protocol: missing Welcome frame");
            if sleep_or_stop(backoff, &mut stop).await {
                break;
            }
            backoff = (backoff * 2).min(backoff_max);
            continue;
        };

        let (server_id, log_id, origin_pk, welcome_head_seq, welcome_head_hash, welcome_last_event_ms) =
            match serde_json::from_str::<ServerMsg>(&txt) {
                Ok(ServerMsg::Welcome {
                    server_id,
                    log_id,
                    key_cert,
                    sth,
                }) => {
                    let now_s = now_ms() / 1000;
                    match verify_cert(&key_cert, &root_pk, LOG_ID, now_s)
                        .and_then(|opk| verify_sth(&sth, &opk).map(|()| opk))
                    {
                        Ok(opk) => {
                            let head_hash = decode_hex_fixed::<32>(&sth.head_entry_hash).unwrap_or([0u8; 32]);
                            (server_id, log_id, opk, sth.head_seq, head_hash, sth.last_event_ms)
                        }
                        Err(e) => {
                            tracing::error!(endpoint = %url, error = %e, "RogueBeacon Welcome failed cryptographic verification");
                            stats.set_error(format!("verify: {e}"));
                            if sleep_or_stop(backoff, &mut stop).await {
                                break;
                            }
                            backoff = (backoff * 2).min(backoff_max);
                            continue;
                        }
                    }
                }
                Ok(ServerMsg::Error { code, message }) => {
                    tracing::warn!(%code, %message, "RogueBeacon rejected session");
                    stats.set_error(format!("{code}: {message}"));
                    if sleep_or_stop(backoff, &mut stop).await {
                        break;
                    }
                    backoff = (backoff * 2).min(backoff_max);
                    continue;
                }
                _ => {
                    stats.set_error("protocol: invalid Welcome JSON");
                    if sleep_or_stop(backoff, &mut stop).await {
                        break;
                    }
                    backoff = (backoff * 2).min(backoff_max);
                    continue;
                }
            };

        // 2. Read locally persisted cursor. None -> start at `latest`: on the first run, and after time away unless
        // the commander asked for what was missed (a day of it is gigabytes of database writes).
        let saved_cursor = db.feed_cursor(&log_id).ok().flatten();
        let floor = session_floor.as_ref().filter(|(id, _)| id == &log_id).map(|(_, seq)| *seq);
        let after_seq = resume_after(saved_cursor.map(|(seq, _)| seq), floor, cfg_catch_up, last_heard_ms, now_ms());
        if after_seq.is_none() && welcome_head_seq > 0 {
            // Move the cursor to where this session starts, so a dropped connection resumes from here.
            session_floor = Some((log_id.clone(), welcome_head_seq));
            db.ingest_feed(
                Vec::new(),
                stored.clone(),
                true,
                Some((log_id.clone(), welcome_head_seq, welcome_head_hash)),
            );
            stats.set_cursor_seq(welcome_head_seq);
        } else if let Some(seq) = after_seq {
            stats.set_cursor_seq(seq);
        }

        let expecting_replay = after_seq.is_some_and(|s| s < welcome_head_seq);
        stats.set_catching_up(expecting_replay);
        stats.set_server_id(Some(server_id.clone()));
        stats.set_connected(true);
        if welcome_last_event_ms > 0 {
            stats.upstream_activity(welcome_last_event_ms);
        }
        tracing::info!(
            endpoint = %url,
            %server_id,
            ?after_seq,
            welcome_head_seq,
            "RogueBeacon connected & verified"
        );

        let sub = ClientMsg::Subscribe {
            after_seq,
            on_expired: "oldest",
            encoding: "zstd_batch",
            replay_credit: REPLAY_CREDIT_BATCH,
            filter: SubscribeFilter {
                preset: "nexus-galaxy",
                exclude_legacy: true,
            },
        };
        let sub_txt = match serde_json::to_string(&sub) {
            Ok(s) => s,
            Err(_) => break,
        };
        if tx.send(Message::Text(sub_txt.into())).await.is_err() {
            stats.set_connected(false);
            stats.set_catching_up(false);
            continue;
        }

        let mut received_any = false;
        loop {
            let next = tokio::select! {
                r = tokio::time::timeout(TRANSPORT_WATCHDOG, rx.next()) => r,
                _ = stop.changed() => {
                    stats.set_connected(false);
                    stats.set_catching_up(false);
                    return;
                }
            };
            match next {
                Ok(Some(Ok(Message::Binary(bin)))) => {
                    received_any = true;
                    let batch = match decode_zstd_batch(&bin) {
                        Ok(b) => b,
                        Err(e) => {
                            tracing::warn!(error = %e, "RogueBeacon failed to decode RBB1 batch");
                            stats.decode_error();
                            continue;
                        }
                    };
                    let batch_len = batch.entries.len() as u32;
                    let is_replay = batch.is_replay;
                    if is_replay {
                        stats.set_catching_up(true);
                    }
                    let mut all_items = Vec::with_capacity(batch.entries.len());
                    let mut last_cursor: Option<(u64, [u8; 32])> = None;
                    let mut bad_sig = false;

                    for entry in batch.entries {
                        let entry_hash = match verify_entry(&entry, &log_id, &origin_pk) {
                            Ok(h) => h,
                            Err(e) => {
                                tracing::error!(error = %e, seq = entry.seq, "RogueBeacon rejected tampered entry!");
                                stats.set_error(e);
                                bad_sig = true;
                                break;
                            }
                        };
                        let Ok(val) = serde_json::from_slice::<serde_json::Value>(&entry.raw_payload) else {
                            stats.decode_error();
                            last_cursor = Some((entry.seq, entry_hash));
                            continue;
                        };
                        let schema = val
                            .get("$schemaRef")
                            .and_then(serde_json::Value::as_str)
                            .and_then(eddn_schema_name)
                            .unwrap_or(&entry.schema);
                        let hl = headline(schema, &val);
                        let now = now_ms();
                        if is_replay {
                            stats.replay_message(schema, entry.ts_ms, hl);
                        } else {
                            stats.upstream_activity(now);
                            stats.message(schema, now, hl);
                        }
                        let items = Ingest::from_eddn(&val);
                        stats.ingested(items.len());
                        all_items.extend(items);
                        last_cursor = Some((entry.seq, entry_hash));
                    }

                    if bad_sig {
                        break;
                    }
                    last_heard_ms = Some(now_ms());

                    if let Some((seq, hash)) = last_cursor {
                        stats.set_cursor_seq(seq);
                        db.ingest_feed(
                            all_items,
                            stored.clone(),
                            is_replay,
                            Some((log_id.clone(), seq, hash)),
                        );
                    }

                    // Credit-paced replay: wait until local SQLite writer drains before requesting more!
                    if is_replay && batch_len > 0 {
                        while db.pending() >= DB_PENDING_HIGH_WATER {
                            if sleep_or_stop(Duration::from_millis(50), &mut stop).await {
                                stats.set_connected(false);
                                stats.set_catching_up(false);
                                return;
                            }
                        }
                        if let Ok(cred) = serde_json::to_string(&ClientMsg::Credit { n: batch_len })
                            && tx.send(Message::Text(cred.into())).await.is_err()
                        {
                            break;
                        }
                    }
                }
                Ok(Some(Ok(Message::Text(txt)))) => {
                    received_any = true;
                    match serde_json::from_str::<ServerMsg>(&txt) {
                        Ok(ServerMsg::Heartbeat { sth }) => {
                            if let Err(e) = verify_sth(&sth, &origin_pk) {
                                tracing::error!(error = %e, "RogueBeacon heartbeat STH failed verification");
                                stats.set_error(format!("verify: {e}"));
                                break;
                            }
                            // Only real upstream activity advances `last_frame_unix_ms` (never silent heartbeats!).
                            if sth.last_event_ms > 0 {
                                stats.upstream_activity(sth.last_event_ms);
                            }
                            last_heard_ms = Some(now_ms());
                        }
                        Ok(ServerMsg::CaughtUp { seq, replayed }) => {
                            last_heard_ms = Some(now_ms());
                            stats.set_catching_up(false);
                            stats.set_cursor_seq(seq);
                            tracing::info!(seq, replayed, "RogueBeacon caught up to live feed");
                        }
                        Ok(ServerMsg::Error { code, message }) => {
                            tracing::warn!(%code, %message, "RogueBeacon stream error");
                            stats.set_error(format!("{code}: {message}"));
                            break;
                        }
                        _ => {}
                    }
                }
                Ok(Some(Ok(Message::Ping(p)))) => {
                    received_any = true;
                    last_heard_ms = Some(now_ms());
                    if tx.send(Message::Pong(p)).await.is_err() {
                        break;
                    }
                }
                Ok(Some(Ok(Message::Close(cf)))) => {
                    tracing::info!(?cf, "RogueBeacon closed connection; reconnecting");
                    break;
                }
                Ok(Some(Err(e))) => {
                    tracing::warn!(error = %e, "RogueBeacon receive error; reconnecting");
                    stats.set_error(format!("receive: {e}"));
                    break;
                }
                Ok(None) => {
                    tracing::warn!("RogueBeacon stream ended; reconnecting");
                    break;
                }
                Err(_) => {
                    tracing::warn!(after = ?TRANSPORT_WATCHDOG, "RogueBeacon transport silent (no heartbeat); reconnecting");
                    stats.set_error("watchdog: no heartbeat");
                    break;
                }
                _ => {}
            }
        }

        stats.set_connected(false);
        stats.set_catching_up(false);
        if received_any {
            backoff = backoff_min;
        }
        if sleep_or_stop(backoff, &mut stop).await {
            break;
        }
        if !received_any {
            backoff = (backoff * 2).min(backoff_max);
        }
    }
    stats.set_connected(false);
    stats.set_catching_up(false);
    tracing::info!("RogueBeacon subscriber stopped");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resumes_only_when_asked_or_after_a_short_gap() {
        let now = 1_790_000_000_000;
        let min = 60_000;
        // A new start: from now on, or everything missed when asked for.
        assert_eq!(resume_after(Some(42), None, false, None, now), None);
        assert_eq!(resume_after(Some(42), None, true, None, now), Some(42));
        // The connection dropped: a moment is made up for, a night with the PC asleep isn't.
        assert_eq!(resume_after(Some(42), None, false, Some(now - 2 * min), now), Some(42));
        assert_eq!(resume_after(Some(42), None, false, Some(now - 8 * 60 * min), now), None);
        assert_eq!(resume_after(Some(42), None, true, Some(now - 8 * 60 * min), now), Some(42));
        // A quick drop before the skipped-ahead cursor has committed never rewinds to an older one.
        assert_eq!(resume_after(Some(42), Some(500), false, Some(now - min), now), Some(500));
        assert_eq!(resume_after(None, Some(500), false, Some(now - min), now), Some(500));
        assert_eq!(resume_after(Some(510), Some(500), false, Some(now - min), now), Some(510));
        assert_eq!(resume_after(Some(42), Some(500), false, Some(now - 8 * 60 * min), now), None);
        // Nothing saved yet.
        assert_eq!(resume_after(None, None, true, Some(now), now), None);
    }
}

#[cfg(test)]
mod live_tests {
    use crate::{EddnConfig, EddnSubscriber, ROGUEBEACON_ENDPOINTS};
    use nexus_galaxy::GalaxyDb;
    use std::time::Duration;

    /// Live smoke test against production Origin (`rb.piramittek.com`) and Mirror (`rb-eu2.piramittek.com`):
    /// verifies TLS, 2-tier Ed25519 certificate + entry signatures, pure-Rust `ruzstd` RBB1 decoding,
    /// cursor persistence, and live ingestion into `GalaxyDb`.
    #[test]
    #[ignore = "requires live internet access to rb.piramittek.com"]
    fn live_origin_and_mirror_verify_and_ingest() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("rt");
        for ep in ROGUEBEACON_ENDPOINTS {
            let dir = std::env::temp_dir().join(format!(
                "nexus-rb-live-{}-{}",
                std::process::id(),
                ep.len()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let db = GalaxyDb::open(dir.join("g.db")).expect("db");
            let cfg = EddnConfig {
                endpoint: (*ep).to_string(),
                failover_endpoints: Vec::new(),
                ..EddnConfig::default()
            };
            let mut h = EddnSubscriber::spawn_with(rt.handle(), db.clone(), cfg);
            for _ in 0..40 {
                if h.stats().total_messages() >= 3 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            let snap = h.stats().snapshot();
            println!(
                "LIVE {ep}: connected={} server={:?} msgs={} stored={} cursor={} err={:?}",
                snap.connected, snap.server_id, snap.total_messages, snap.stored, snap.cursor_seq, snap.last_error
            );
            assert!(snap.connected, "{ep}: not connected (err={:?})", snap.last_error);
            assert!(snap.total_messages >= 1, "{ep}: received 0 verified messages");
            assert!(snap.cursor_seq > 0, "{ep}: cursor_seq not set");
            db.flush().unwrap();
            let saved = db.feed_cursor("rb-live-v1").unwrap();
            assert!(saved.is_some(), "{ep}: cursor not persisted in feed_cursors");
            h.stop();
            drop(h);
            drop(db);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
