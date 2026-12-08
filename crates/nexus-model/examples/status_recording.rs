//! Reads a recording the surface compass's recorder wrote (`EliteNexus --record-status` appends every Status.json
//! read to `status-recording.jsonl` in the data folder) and prints what the compass's unmeasured constants need: how
//! often the game writes, the smallest position step in each phase, the gaps while moving, and where the glide began.
//!
//! `cargo run -p nexus-model --example status_recording -- <path to status-recording.jsonl>`

use nexus_journal::companion::{flags, flags2, Status};
use nexus_model::compass::Phase;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: status_recording <status-recording.jsonl>");
        std::process::exit(2);
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{path}: {e}");
            std::process::exit(1);
        }
    };
    let mut reads: Vec<(i64, Status)> = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let (Some(ms), Some(st)) = (v["received_ms"].as_i64(), serde_json::from_value::<Status>(v["status"].clone()).ok()) else { continue };
        reads.push((ms, st));
    }
    println!("{} reads over {:.0} s", reads.len(), reads.last().zip(reads.first()).map_or(0.0, |(b, a)| (b.0 - a.0) as f64 / 1000.0));

    // How often the game writes, with a position, by phase.
    let mut gaps: std::collections::BTreeMap<String, Vec<f64>> = Default::default();
    let mut steps: std::collections::BTreeMap<String, f64> = Default::default();
    for w in reads.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let Some(phase) = Phase::of(&b.1) else { continue };
        let name = format!("{phase:?}");
        gaps.entry(name.clone()).or_default().push((b.0 - a.0) as f64 / 1000.0);
        if let (Some(la), Some(lb)) = (a.1.lat_lon(), b.1.lat_lon()) {
            for d in [(lb.0 - la.0).abs(), (lb.1 - la.1).abs()] {
                if d > 1e-9 {
                    let s = steps.entry(name.clone()).or_insert(f64::MAX);
                    *s = s.min(d);
                }
            }
        }
    }
    println!("\nPhase       writes  median gap  90% gap  longest  smallest step");
    for (name, mut g) in gaps {
        g.sort_by(f64::total_cmp);
        let at = |q: f64| g[((g.len() - 1) as f64 * q).round() as usize];
        let step = steps.get(&name).map_or("-".to_string(), |s| format!("{s:.5}°"));
        println!("{name:<10} {:>7}  {:>9.2}s  {:>6.2}s  {:>6.1}s  {step}", g.len(), at(0.5), at(0.9), g[g.len() - 1]);
    }

    // The glide: where Flags2's glide bit came on, and the height and ground speed then.
    let glide = reads.iter().position(|r| r.1.flags2 & flags2::GLIDE_MODE != 0);
    match glide {
        Some(i) => {
            let r = &reads[i];
            let speed = i.checked_sub(1).and_then(|j| ground_speed(&reads[j], r));
            println!("\nGlide began at {} m altitude, {} m/s over the ground", r.1.altitude.map_or("?".into(), |a| format!("{a:.0}")), speed.map_or("?".into(), |s| format!("{s:.0}")));
            if let Some(end) = reads[i..].iter().position(|r| r.1.flags2 & flags2::GLIDE_MODE == 0) {
                let e = &reads[i + end];
                println!("Glide ended {:.1} s later at {} m", (e.0 - r.0) as f64 / 1000.0, e.1.altitude.map_or("?".into(), |a| format!("{a:.0}")));
            }
        }
        None => println!("\nNo glide in this recording."),
    }
    let srv = reads.iter().filter(|r| r.1.flags & flags::IN_SRV != 0).count();
    println!("{srv} reads in the SRV");
}

/// Ground speed between two reads, from their positions on the body.
fn ground_speed(a: &(i64, Status), b: &(i64, Status)) -> Option<f64> {
    let ((la, lo), (lb, lob)) = (a.1.lat_lon()?, b.1.lat_lon()?);
    let r = b.1.planet_radius?;
    let dt = (b.0 - a.0) as f64 / 1000.0;
    if dt <= 0.0 {
        return None;
    }
    let (p1, p2) = (la.to_radians(), lb.to_radians());
    let h = ((p2 - p1) / 2.0).sin().powi(2) + p1.cos() * p2.cos() * ((lob - lo).to_radians() / 2.0).sin().powi(2);
    Some(2.0 * r * h.sqrt().asin() / dt)
}