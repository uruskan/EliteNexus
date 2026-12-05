//! What the model keeps in memory per record, and how many records a journal folder makes.
//!
//!     cargo run --release -p nexus-model --example sizes [-- <journal dir>]
//!
//! The sizes are the records themselves (`size_of`), without what their strings and lists hold on the heap.

use nexus_journal::{list_journal_files, load_history, CommanderIds, EventCtx, IndexEntry};
use nexus_model::exploration::{Body, FssSignal, SystemScan};
use nexus_model::history::{DeedRecord, DockRecord, JumpRecord, LedgerEntry, VisitedSystem};
use nexus_model::{Alerts, FeedItem, Model};
use std::mem::size_of;

fn main() {
    println!("journal index entry   {:>5} bytes", size_of::<IndexEntry>());
    println!("exploration body      {:>5} bytes", size_of::<Body>());
    println!("exploration system    {:>5} bytes", size_of::<SystemScan>());
    println!("FSS signal            {:>5} bytes", size_of::<FssSignal>());
    println!("jump                  {:>5} bytes", size_of::<JumpRecord>());
    println!("visited system        {:>5} bytes", size_of::<VisitedSystem>());
    println!("dock                  {:>5} bytes", size_of::<DockRecord>());
    println!("ledger entry          {:>5} bytes", size_of::<LedgerEntry>());
    println!("deed                  {:>5} bytes", size_of::<DeedRecord>());
    println!("feed item             {:>5} bytes", size_of::<FeedItem>());
    let Some(dir) = std::env::args().nth(1) else { return };
    let files = list_journal_files(std::path::Path::new(&dir)).expect("list");
    let mut model = Model::default().with_commander_ids(CommanderIds::from_journals(&files));
    let mut alerts = Alerts::disabled();
    let mut events = 0usize;
    load_history(&files, 32, |_f, fe| {
        for e in &fe.events {
            events += 1;
            let ctx = EventCtx { ts: e.ts, name: fe.name(e), line: fe.line(e), live: false };
            model.apply(&ctx, &e.event, &mut alerts);
        }
    });
    let Some(gs) = model.active() else {
        println!("no commander found");
        return;
    };
    let ex = &gs.exploration;
    let bodies: usize = ex.systems.values().map(|s| s.bodies.len()).sum();
    let signals: usize = ex.systems.values().map(|s| s.signals.len()).sum();
    let h = &gs.history;
    println!("\n{events} events in {} files", files.len());
    println!("exploration: {} systems, {bodies} bodies, {signals} FSS signals", ex.systems.len());
    println!("history: {} jumps, {} visited systems, {} docks, {} ledger entries, {} deeds", h.jumps.len(), h.visited.len(), h.docks.len(), h.ledger.len(), h.deeds.len());
    println!("exobiology: {} unsold samples", gs.exobio.unsold.len());
    let mb = |n: usize, size: usize| (n * size) as f64 / 1e6;
    println!("\nrecords alone, MB: index {:.1}, bodies {:.1}, systems {:.1}, jumps {:.1}, ledger {:.1}, deeds {:.1}", mb(events, size_of::<IndexEntry>()), mb(bodies, size_of::<Body>()), mb(ex.systems.len(), size_of::<SystemScan>()), mb(h.jumps.len(), size_of::<JumpRecord>()), mb(h.ledger.len(), size_of::<LedgerEntry>()), mb(h.deeds.len(), size_of::<DeedRecord>()));
}
