//! Website/service connections (EDDN, EDSM, Inara, EDAstro, Frontier CAPI). All opt-in. Each service is a card
//! (`widgets::settings_card`): its state as a tag, what it sends and what it never sends, its switches and key, and
//! what happened to the last upload as a callout.

use crate::secrets;
use crate::settings::Accounts;
use crate::theme::{pal, role, space};
use crate::widgets::{self, Group, Tone, ago, badge};
use egui::Ui;
use egui_phosphor::regular as icon;
use nexus_uplink::{KeyOwner, KeyService, OwnerHow, ServiceStatus, UplinkStatus};

/// What the services report, refreshed every frame while the page is open.
#[derive(Debug, Clone, Default)]
pub struct StatusView {
    /// One line about the incoming EDDN feed (market service).
    pub eddn_feed: Option<String>,
    pub uplink: UplinkStatus,
}

#[derive(Default)]
pub struct AccountsUi {
    edsm_key_input: String,
    inara_key_input: String,
    /// "Check again" was clicked (the app asks the uplink).
    pub check_inara: bool,
    /// A commander was chosen for a key, or (None) its choice reset: the app tells the uplink.
    pub choose: Option<(KeyService, Option<String>)>,
    /// Change was clicked: the commanders are offered (EDSM, Inara).
    changing: [bool; 2],
    /// Screenshot samples only (`sync…,inara`): Inara's card drawn first in its column, so a screenful shows it.
    inara_first: bool,
}

/// Which commander a key uploads for, and the question when nobody knows: with two or more commanders in the journals,
/// a key nobody can tell the owner of sends nothing until the user chooses. With one commander and nothing left out,
/// nothing is shown: the card looks as it always did.
fn owner_rows(g: &mut Group, o: &KeyOwner, s: &ServiceStatus, service: KeyService, st: &mut AccountsUi) {
    if o.cmdr.is_none() && o.commanders.is_empty() {
        return;
    }
    if o.cmdr.is_some() && o.commanders.len() < 2 && s.skipped == 0 {
        return;
    }
    // Stopped by a rejection (a wrong key, say): that is the news, in the service's own words below; whose key it is can
    // be asked once the key works. A wait that ends by itself (a rate limit) keeps the question. Inara refusing the
    // nameless check is the exception: its words may be its commander protection in a wording Elite Nexus doesn't know,
    // so the choice stays on offer (choosing asks again naming that commander; a wrong key is refused again).
    if o.cmdr.is_none() && s.stopped && !(o.inara_refused_nameless && o.commanders.len() >= 2) {
        return;
    }
    // Two commanders of one name (two accounts) are told apart by what the app knows of them, never by the Frontier ID.
    let twin = |name: &str| o.commanders.iter().filter(|n| n.eq_ignore_ascii_case(name)).count() > 1;
    let label = |i: usize| {
        let name = &o.commanders[i];
        match o.notes.get(i).filter(|n| !n.is_empty()) {
            Some(note) if twin(name) => format!("CMDR {name} ({note})"),
            None if twin(name) => format!("CMDR {name} (account {})", i + 1),
            _ => format!("CMDR {name}"),
        }
    };
    let owner_fid = o.cmdr_fid.as_deref().filter(|f| !f.is_empty());
    let is_owner = |i: usize| match owner_fid {
        Some(f) => o.fids.get(i).map(String::as_str) == Some(f),
        None => o.cmdr.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&o.commanders[i])),
    };
    let (site, what) = match service {
        KeyService::Edsm => ("EDSM", "EDSM account"),
        KeyService::Inara => ("Inara", "Inara key"),
    };
    let slot = service as usize;
    // What waits for the answer, and for how long (the queue keeps events 7 days, as for any upload).
    let waits = {
        let dropped = match s.held_expired {
            0 => String::new(),
            1 => " 1 waiting event passed 7 days and was dropped.".to_string(),
            n => format!(" {n} waiting events passed 7 days and were dropped."),
        };
        format!("What you play meanwhile waits to be sent, for up to 7 days.{dropped}")
    };
    g.content(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        let mut offer = st.changing[slot];
        match &o.cmdr {
            Some(c) => {
                let why = match o.how {
                    Some(OwnerHow::Name) if service == KeyService::Edsm => "The commander name above is theirs.",
                    Some(OwnerHow::Name) => "Inara gives their name for this key.",
                    Some(OwnerHow::Remembered) => "Inara gave their name last time; it is asked again.",
                    Some(OwnerHow::Chosen) => "You chose them.",
                    _ => "Your journals hold this one commander.",
                };
                widgets::status_dot(ui, pal::GOOD, &format!("This {what} uploads for CMDR {c}"));
                // Which of two of that name: in the wrapping line under it (the dot's line doesn't wrap).
                let which = (0..o.commanders.len())
                    .find(|&i| is_owner(i))
                    .filter(|_| twin(c))
                    .and_then(|i| o.notes.get(i).filter(|n| !n.is_empty()).map(|n| format!("The one {n}. ")))
                    .unwrap_or_default();
                let left_out = match (s.skipped, &s.skipped_cmdr) {
                    (n, Some(other)) if n > 0 => {
                        let events = if n == 1 { "event" } else { "events" };
                        if twin(other) && twin(c) {
                            // Of the same name: the other account's, which the owner line's note already tells apart.
                            format!(" {n} {events} of the other CMDR {other} left out: they never go with this {what}.")
                        } else {
                            format!(" {n} {events} of CMDR {other} left out: they never go to CMDR {c}'s {site}.")
                        }
                    }
                    _ => String::new(),
                };
                ui.add(egui::Label::new(role::SECONDARY.text(format!("{which}{why}{left_out}"))).wrap());
                // A name match is the surest answer: it changes with the name, not here.
                let can_change = o.commanders.len() >= 2 && o.how != Some(OwnerHow::Name) && !offer;
                let can_reset = o.how == Some(OwnerHow::Chosen);
                if can_change || can_reset {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        if can_change && widgets::button(ui, "Change").on_hover_text("Choose which commander this key is for").clicked() {
                            st.changing[slot] = true;
                        }
                        if can_reset && widgets::button(ui, "Reset").on_hover_text("Forget the choice: decided again, or asked").clicked() {
                            st.choose = Some((service, None));
                            st.changing[slot] = false;
                        }
                    });
                }
            }
            None if o.asking_inara => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S12;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, role::SECONDARY.line), egui::Sense::hover());
                    widgets::spinner(ui, r.center(), 7.0);
                    ui.label(role::SECONDARY.text("Asking Inara whose key this is, naming no commander: nothing is sent until it answers"));
                });
                ui.add(egui::Label::new(role::SECONDARY.text(&waits)).wrap());
                offer = true;
            }
            None => {
                let before = o.previous.as_ref().map(|p| format!(" Until now it uploaded for CMDR {p}.")).unwrap_or_default();
                let detail = match (o.commanders.len(), &o.previous) {
                    // One commander, but the key was someone else's: a commander these journals don't hold (or a name
                    // since changed in game).
                    (1, Some(p)) => format!(
                        "Until now it uploaded for CMDR {p}, a name your journals don't hold, so nothing goes to {site} until you say whose it is. {waits}"
                    ),
                    (n, _) if o.inara_refused_nameless => format!(
                        "Your journals hold {n} commanders, and Inara refused to say whose key it is (its answer is below). If the key is right, Inara may want a commander's name with the question: choose whose key it is and Elite Nexus asks again naming them. If the key is wrong, paste the right one. {waits}{before}"
                    ),
                    (n, _) if o.inara_needs_name => format!(
                        "Your journals hold {n} commanders. Inara won't say whose key it is without a commander's name, and Elite Nexus never gives a commander's name to a key that may not be theirs, so nothing goes to Inara until you choose. {waits}{before}"
                    ),
                    (n, _) => format!("Your journals hold {n} commanders and Elite Nexus can't tell whose it is, so nothing goes to {site} until you choose. {waits}{before}"),
                };
                widgets::callout(ui, Tone::Warn, &format!("Which commander is this {what} for?"), &detail, "");
                offer = true;
            }
        }
        // Nobody's yet: every commander is offered (one, when the key was a commander's these journals don't hold).
        if offer && (o.commanders.len() >= 2 || (o.cmdr.is_none() && !o.commanders.is_empty())) {
            // The Frontier ID picks one of two of a name; it is never shown.
            let pick = |i: usize| {
                let name = &o.commanders[i];
                let fid = o.fids.get(i).map(String::as_str).unwrap_or_default();
                if twin(name) && !fid.is_empty() { fid.to_string() } else { name.clone() }
            };
            if o.commanders.iter().any(|n| twin(n)) {
                // Two of one name: one row each, the button with what tells them apart beside it (wrapping, so a
                // narrow card keeps its width).
                for i in (0..o.commanders.len()).filter(|&i| !is_owner(i)) {
                    let note = label(i).trim_start_matches(&format!("CMDR {}", o.commanders[i])).trim().trim_matches(['(', ')']).to_string();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S12;
                        if widgets::button(ui, &format!("CMDR {}", o.commanders[i])).on_hover_text(format!("This {what} uploads for {} only", label(i))).clicked() {
                            st.choose = Some((service, Some(pick(i))));
                            st.changing[slot] = false;
                        }
                        ui.add(egui::Label::new(role::SECONDARY.text(note)).wrap());
                    });
                }
                if st.changing[slot] && o.cmdr.is_some() && widgets::button(ui, "Cancel").clicked() {
                    st.changing[slot] = false;
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    for (i, name) in o.commanders.iter().enumerate() {
                        if !is_owner(i) && widgets::button(ui, &format!("CMDR {name}")).on_hover_text(format!("This {what} uploads for CMDR {name} only")).clicked() {
                            st.choose = Some((service, Some(pick(i))));
                            st.changing[slot] = false;
                        }
                    }
                    if st.changing[slot] && o.cmdr.is_some() && widgets::button(ui, "Cancel").clicked() {
                        st.changing[slot] = false;
                    }
                });
            }
        }
    });
}

/// A card is at least this wide: two columns from 816 pt of page.
const CARD_MIN: f32 = 400.0;

fn has_status(s: &ServiceStatus) -> bool {
    s.enabled || s.queued > 0 || s.sent > 0 || s.failed > 0 || s.paused.is_some() || s.last_error.is_some()
}

/// A service's state as its card's tag: off, paused, failing, or on (`on` names what it does when on).
fn state_tag(ui: &mut Ui, enabled: bool, paused: bool, s: &ServiceStatus, on: &str) {
    let (text, color) = state_words(enabled, paused, s, on);
    badge(ui, text, color);
}

fn state_words<'a>(enabled: bool, paused: bool, s: &ServiceStatus, on: &'a str) -> (&'a str, egui::Color32) {
    let failing = s.last_error.is_some() && !s.recovered;
    if !enabled {
        ("Off", pal::GRAY)
    } else if paused || s.paused.is_some() {
        ("Paused", pal::WARN)
    } else if failing {
        ("Error", pal::BAD)
    } else if let Some(o) = s.owner.as_ref().filter(|o| o.cmdr.is_none()) {
        // Nobody's key yet: nothing is sent until Inara answers or you choose, as the card says.
        if o.asking_inara { ("Checking", pal::GRAY) } else { ("Waiting for you", pal::WARN) }
    } else {
        (on, pal::GOOD)
    }
}

/// What a service sends and what it never sends, as tags that wrap, each list under its label.
fn sends(g: &mut Group, what: &[&str], never: &[&str]) {
    g.content(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        ui.label(role::LABEL.text("Sends"));
        widgets::badge_wrap(ui, what.iter().map(|t| (*t, pal::GRAY)));
        ui.add_space(space::S4);
        ui.label(role::LABEL.text("Never sends"));
        widgets::badge_wrap(ui, never.iter().map(|t| (*t, pal::GRAY)));
    });
}

/// Sent / queued / failed counts as tags, then the last upload, a pause and the last error as callouts.
fn status_rows(g: &mut Group, s: &ServiceStatus) {
    if !has_status(s) {
        return;
    }
    g.content(|ui| {
        ui.spacing_mut().item_spacing.y = space::S8;
        let sent = format!("{} sent", s.sent);
        let queued = format!("{} queued", s.queued);
        let failed = format!("{} failed", s.failed);
        let mut tags = vec![(sent.as_str(), if s.sent > 0 { pal::GOOD } else { pal::GRAY })];
        if s.queued > 0 {
            tags.push((queued.as_str(), pal::GRAY));
        }
        if s.failed > 0 {
            tags.push((failed.as_str(), pal::BAD));
        }
        widgets::badge_wrap(ui, tags);
        if let Some(t) = s.last_success {
            widgets::callout(ui, Tone::Info, &format!("Last accepted {}.", ago(t)), "", "");
        }
        if let Some(p) = &s.paused {
            widgets::callout(ui, Tone::Warn, "Paused:", p, "");
        }
        if let Some(e) = &s.last_error {
            // An error the service has recovered from since is history: an information, with its age.
            let when = s.last_error_at.map(|t| format!(" ({})", ago(t))).unwrap_or_default();
            if s.recovered {
                widgets::callout(ui, Tone::Info, &format!("Earlier{when}, since recovered:"), e, "");
            } else {
                widgets::callout(ui, Tone::Danger, &format!("{e}{when}"), "", "");
            }
        }
    });
}

/// An API key: a masked field with Save (and Remove once a key is stored), under its label. Returns true when the
/// stored (sealed) value changed.
fn key_row(g: &mut Group, stored: &mut String, input: &mut String, hint: &str, id: &str) -> bool {
    let mut changed = false;
    let detail = if stored.is_empty() { "Not set".to_string() } else { format!("Saved, {}", secrets::KEPT) };
    g.stacked("API key", &detail, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            // The buttons' widths, as `action_tall` sizes them, so the field takes the rest of the row.
            let button_w = |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.to_owned(), role::BODY.semibold().font(), pal::TEXT).size().x + 28.0;
            let save_w = button_w(ui, "Save") + space::S8;
            let remove_w = if stored.is_empty() { 0.0 } else { button_w(ui, "Remove") + space::S8 };
            let w = (ui.available_width() - save_w - remove_w).max(120.0);
            let field = widgets::text_edit_field(
                ui,
                egui::TextEdit::singleline(input).id(egui::Id::new(("api-key", id))).password(true),
                if stored.is_empty() { hint } else { "Paste a new key to replace it" },
                w,
            );
            let save = ui.add_enabled_ui(!input.trim().is_empty(), |ui| widgets::action_tall(ui, "Save", widgets::Action::Secondary)).inner;
            if (save.clicked() || field.lost_focus()) && !input.trim().is_empty() {
                *stored = secrets::seal(input.trim());
                input.clear();
                changed = true;
            }
            if !stored.is_empty() && widgets::action_tall(ui, "Remove", widgets::Action::Destructive).clicked() {
                stored.clear();
                changed = true;
            }
        });
    });
    changed
}

/// A link to a page on the service's site.
fn web_link(ui: &mut Ui, text: &str, url: &str) {
    if widgets::link(ui, &format!("{text} {}", icon::ARROW_SQUARE_OUT)).on_hover_text(url).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

/// Inara answered "no access allowed": it isn't accepting requests from "Elite Nexus".
fn inara_refused(s: &ServiceStatus) -> bool {
    s.last_error.as_deref().is_some_and(|e| e.to_ascii_lowercase().contains("no access allowed"))
}

/// Why the last line the game wrote went nowhere ([`nexus_uplink::UplinkStatus::held_back`]), after "Nothing is uploaded
/// right now:".
fn held_back_words(why: &str) -> &'static str {
    match why {
        nexus_uplink::session::CREW => "you're in a multicrew session, where what happens isn't only yours. Uploads go on once the crew ends and you're back in your own ship.",
        nexus_uplink::session::CQC => "you're in CQC, the arena, which isn't the galaxy. Uploads go on once you're back in the main game.",
        _ => "the game says you're not in the main game: inside an Operation, or in a mode Elite Nexus can't tell is the main game. Uploads go on when the game says you're back in it, or when it starts again.",
    }
}

/// Returns true if settings changed.
pub fn show(ui: &mut Ui, acc: &mut Accounts, st: &mut AccountsUi, cmdr_name: &str, status: &StatusView) -> bool {
    let mut changed = false;
    if acc.edsm_commander.is_empty() && !cmdr_name.is_empty() {
        acc.edsm_commander = cmdr_name.to_string();
        changed = true;
    }
    // `page_scroll` keeps the page clear of its scroll bar already: the cards end with the header bar.
    let avail = ui.available_width();
    // The promise, closable for good: each card's Never sends still says it, service by service.
    widgets::info_banner(
        ui,
        "accounts.promise",
        "Connect your commander to the community services.",
        &format!("Everything is off until you switch it on, keys are {}, and history is never uploaded: only what happens while Elite Nexus is running.", secrets::KEPT),
        widgets::GAP,
    );
    // Two copies of the game writing two journals: what that changes for uploads, while it lasts.
    if status.uplink.two_games {
        widgets::info_banner(
            ui,
            "accounts.two-games",
            "Two copies of the game are running.",
            "Elite Nexus follows the one started last and uploads only what its journal says. The files both games overwrite (cargo, ship locker, market, status) could be either's, so nothing from them is uploaded until one game has been closed for two minutes.",
            widgets::GAP,
        );
    }
    // The game is in a multicrew session, CQC or an Operation: nothing goes anywhere while it lasts, and the page says why.
    let sharing = [&status.uplink.eddn, &status.uplink.edsm, &status.uplink.inara, &status.uplink.edastro].iter().any(|s| s.enabled);
    if sharing && let Some(why) = status.uplink.held_back {
        widgets::state_banner(ui, "accounts.held-back", "Nothing is uploaded right now:", held_back_words(why));
        widgets::page_gap(ui);
    }
    let gap = widgets::GAP;
    let two = avail >= 2.0 * CARD_MIN + gap;
    let width = if two { (avail - gap) / 2.0 } else { avail };
    let origin = ui.cursor().min;
    let mut bottom = origin.y;
    let columns: [&[u8]; 2] = match (two, st.inara_first) {
        (true, false) => [&[0, 1, 2], &[3, 4]],
        (true, true) => [&[0, 1, 2], &[4, 3]],
        (false, false) => [&[0, 3, 4, 1, 2], &[]],
        (false, true) => [&[4, 0, 3, 1, 2], &[]],
    };
    for (i, cards) in columns.iter().enumerate() {
        let rect = egui::Rect::from_min_size(egui::pos2(origin.x + i as f32 * (width + gap), origin.y), egui::vec2(width, f32::INFINITY));
        let mut col = ui.new_child(egui::UiBuilder::new().id_salt(("accounts-column", i)).max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        col.spacing_mut().item_spacing.y = gap;
        for card in cards.iter() {
            match card {
                0 => changed |= eddn(&mut col, acc, status),
                1 => changed |= edastro(&mut col, acc, status),
                2 => capi(&mut col),
                3 => changed |= edsm(&mut col, acc, st, status),
                _ => changed |= inara(&mut col, acc, st, status),
            }
        }
        bottom = bottom.max(col.min_rect().bottom());
    }
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(origin, egui::pos2(origin.x + avail, bottom)));
    changed
}

fn eddn(ui: &mut Ui, acc: &mut Accounts, status: &StatusView) -> bool {
    let mut changed = false;
    let s = &status.uplink.eddn;
    let tag = (acc.eddn_upload, acc.eddn_paused);
    let on = if acc.eddn_test_mode { "Test mode" } else { "Sharing" };
    widgets::settings_card(ui, "EDDN · Elite Dangerous Data Network", move |ui| state_tag(ui, tag.0, tag.1, s, on), |g| {
        changed |= g.switch(&mut acc.eddn_listen, "Receive the live market feed", "Every commander's station data in real time, delivered through Elite Nexus's signed RogueBeacon relay.");
        if let Some(f) = &status.eddn_feed {
            // The feed's figures, each a tag ("63 msgs/min", "2,140 received", …).
            g.content(|ui| {
                widgets::badge_wrap(ui, f.split(" · ").map(|t| (t, pal::GRAY)));
            });
        }
        if acc.eddn_listen && !acc.eddn_direct_fallback {
            changed |= g.switch(
                &mut acc.eddn_catch_up,
                "Catch up on missed prices at start",
                "Fetches prices reported while Elite Nexus was closed. Heavy on disk and system resources after time away. Off, prices update from when you start. Takes effect at the next start.",
            );
        }
        if acc.eddn_listen {
            changed |= g.switch(
                &mut acc.eddn_direct_fallback,
                "Connect directly to EDDN instead (fallback)",
                "Only use this if the RogueBeacon relay is unreachable. RogueBeacon shares one upstream EDDN connection across all commanders and verifies every message; connecting directly opens a separate ZeroMQ stream to EDDN and uses more bandwidth.",
            );
        }
        changed |= g.switch(
            &mut acc.eddn_upload,
            "Share my market, outfitting, shipyard and exploration data",
            "The same data EDMC and EDDiscovery send. It keeps Inara, Spansh, EDSM and everyone else up to date.",
        );
        // The schemas eddn.rs builds messages for.
        sends(
            g,
            &["Station prices", "Outfitting", "Shipyards", "Station services", "Docking replies", "System and body scans", "Signals", "Codex entries", "Settlements", "Routes", "Carrier bartender materials"],
            &["Credits", "Cargo", "Personal data", "Your name", "History"],
        );
        if acc.eddn_upload {
            changed |= g.switch(
                &mut acc.eddn_paused,
                "Pause sharing",
                "Send nothing until you resume (also in the toolbar). What happens while paused is dropped, not sent later. Prices are only sent when you undock, so pausing while docked keeps a market you just found to yourself.",
            );
        }
        changed |= g.switch(&mut acc.eddn_test_mode, "Test mode", "Send to EDDN's test schemas only.");
        // The uplink's own answer for the settings as they stand, so it follows the switch above at once.
        if let Some(why) = crate::sync::config(acc).eddn_test_schemas() {
            g.content(|ui| {
                widgets::footnote(ui, test_schemas_words(why));
            });
        }
        status_rows(g, s);
    });
    changed
}

/// Why what Elite Nexus shares goes to EDDN's test schemas, and what that means.
fn test_schemas_words(why: nexus_uplink::TestSchemas) -> &'static str {
    match why {
        nexus_uplink::TestSchemas::PreRelease => "This is a beta of Elite Nexus: what it shares goes to EDDN's test schemas, whatever Test mode says. EDDN passes it on, but other tools ignore it, so it doesn't reach Inara, Spansh or EDSM.",
        nexus_uplink::TestSchemas::TestMode => "Test mode is on: what Elite Nexus shares goes to EDDN's test schemas. EDDN passes it on, but other tools ignore it, so it doesn't reach Inara, Spansh or EDSM.",
    }
}

fn edastro(ui: &mut Ui, acc: &mut Accounts, status: &StatusView) -> bool {
    let mut changed = false;
    let s = &status.uplink.edastro;
    let tag = (acc.edastro_enabled, acc.edastro_paused);
    widgets::settings_card(ui, "EDAstro", move |ui| state_tag(ui, tag.0, tag.1, s, "Sharing"), |g| {
        changed |= g.switch(&mut acc.edastro_enabled, "Send the events EDAstro asks for", "Feeds EDAstro's galaxy maps and statistics. No key needed.");
        sends(g, &["Carrier jumps", "Carrier stats", "Docking", "Organic scans"], &["Any other event", "Fields beyond what EDAstro asks for", "History"]);
        if acc.edastro_enabled {
            changed |= g.switch(&mut acc.edastro_paused, "Pause sharing", "Send nothing until you resume (also in the toolbar). What happens while paused is dropped, not sent later.");
        }
        status_rows(g, s);
    });
    changed
}

fn capi(ui: &mut Ui) {
    widgets::settings_card(ui, "Frontier Companion API", |ui| {
        badge(ui, "Not configured", pal::GRAY);
    }, |g| {
        g.content(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(role::BODY.text("Fleet-carrier market, crew and remote shipyard data"));
            ui.add(egui::Label::new(role::SECONDARY.text("Needs a client ID that Frontier approves for this app (Developer Zone at user.frontierstore.net). The journal already covers almost everything.")).wrap());
        });
    });
}

fn edsm(ui: &mut Ui, acc: &mut Accounts, st: &mut AccountsUi, status: &StatusView) -> bool {
    let mut changed = false;
    let s = &status.uplink.edsm;
    let ready = !acc.edsm_api_key.is_empty();
    let tag = (acc.edsm_enabled && ready, acc.edsm_paused);
    widgets::settings_card(ui, "EDSM · flight log and star map", move |ui| state_tag(ui, tag.0, tag.1, s, "Syncing"), |g| {
        changed |= g.switch(&mut acc.edsm_enabled, "Sync my journal to EDSM", "");
        sends(g, &["Your journal's events as they happen", "Cargo and materials"], &["Events EDSM doesn't want", "Play as crew in another ship", "Beta and Legacy play", "History"]);
        if acc.edsm_enabled {
            changed |= g.switch(
                &mut acc.edsm_paused,
                "Pause sync",
                "Send nothing until you resume (also in the toolbar). What happens while paused is dropped, not sent later, so your EDSM flight log has a gap for that time.",
            );
        }
        g.row("Commander name", "", |ui| {
            changed |= widgets::text_field(ui, &mut acc.edsm_commander, "Your commander", 200.0).changed();
        });
        changed |= key_row(g, &mut acc.edsm_api_key, &mut st.edsm_key_input, "EDSM API key", "edsm");
        g.content(|ui| web_link(ui, "Get your EDSM API key", "https://www.edsm.net/en/settings/api"));
        if acc.edsm_enabled && !ready {
            g.content(|ui| {
                widgets::callout(ui, Tone::Warn, "No key yet:", "EDSM takes nothing without your API key.", "");
            });
        }
        if acc.edsm_enabled
            && ready
            && let Some(o) = &s.owner
        {
            owner_rows(g, o, s, KeyService::Edsm, st);
        }
        status_rows(g, s);
    });
    changed
}

fn inara(ui: &mut Ui, acc: &mut Accounts, st: &mut AccountsUi, status: &StatusView) -> bool {
    let mut changed = false;
    let s = &status.uplink.inara;
    let refused = inara_refused(s);
    let ready = !acc.inara_api_key.is_empty();
    let tag = (acc.inara_enabled && ready, acc.inara_paused);
    widgets::settings_card(ui, "Inara · commander profile", move |ui| state_tag(ui, tag.0, tag.1, s, "Syncing"), |g| {
        changed |= g.switch(&mut acc.inara_enabled, "Sync my commander profile to Inara", "");
        sends(
            g,
            // The events inara.rs builds: the profile (sent when sync starts) and what you do live.
            &[
                "Credits",
                "Ranks",
                "Reputation",
                "Ships and loadouts",
                "Stored modules",
                "Materials",
                "Cargo",
                "Ship locker",
                "Suit loadouts",
                "Location",
                "Game statistics",
                "Community goals",
                "Jumps and docking",
                "Missions",
                "Combat",
                "Friends",
                "Permits",
            ],
            &["What you did before sync was on", "What you did while it was paused", "History"],
        );
        if acc.inara_enabled {
            changed |= g.switch(
                &mut acc.inara_paused,
                "Pause sync",
                "Send nothing until you resume (also in the toolbar). What happens while paused is dropped, not sent later; when you resume, your profile is brought up to date as it is then.",
            );
        }
        changed |= key_row(g, &mut acc.inara_api_key, &mut st.inara_key_input, "Inara API key", "inara");
        g.content(|ui| web_link(ui, "Get your Inara API key", "https://inara.cz/elite/cmdr-settings-api/"));
        // Proof that it works: who Inara says the key belongs to, with a link to the profile.
        // Paused, nothing goes to Inara: not even the question of who the key belongs to.
        let paused = acc.inara_paused;
        if acc.inara_enabled && ready {
            g.content(|ui| {
                ui.spacing_mut().item_spacing.y = space::S8;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S12;
                    match (&s.account, s.checking) {
                        (Some(a), _) => {
                            widgets::status_dot(ui, pal::GOOD, &format!("Connected as CMDR {}", a.name));
                            if let Some(url) = &a.url {
                                web_link(ui, "View your Inara profile", url);
                            }
                        }
                        // Inara is asked with the commander's name: until a journal session gives one, nothing is on its way.
                        (None, true) if s.waiting_for_commander => {
                            widgets::status_dot(ui, pal::GRAY, "Not confirmed yet: waiting for your commander's name");
                        }
                        (None, true) => {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, role::SECONDARY.line), egui::Sense::hover());
                            widgets::spinner(ui, r.center(), 7.0);
                            ui.label(role::SECONDARY.text("Checking the key with Inara…"));
                        }
                        (None, false) => {
                            widgets::status_dot(ui, pal::GRAY, if paused { "Not confirmed yet: sync is paused" } else { "Not confirmed yet" });
                        }
                    }
                    if !s.checking
                        && !paused
                        && widgets::button(ui, "Check again").on_hover_text("Asks Inara who this key belongs to (counts towards its limit of about 2 requests a minute)").clicked()
                    {
                        st.check_inara = true;
                    }
                });
                if s.account.is_none() && s.waiting_for_commander {
                    ui.add(egui::Label::new(role::SECONDARY.text("Inara is asked who the key belongs to, and wants your commander's name with the question. Elite Nexus takes the name from your journals: from a session in the live galaxy, not a beta, Legacy or another commander's ship. It asks as soon as they have one.")).wrap());
                }
                ui.add(egui::Label::new(role::SECONDARY.text("Your profile is sent when sync starts, then updated live as you play.")).wrap());
            });
            if let Some(o) = &s.owner {
                owner_rows(g, o, s, KeyService::Inara, st);
            }
        }
        // Inara approved "Elite Nexus" on 2026-10-13; should it ever refuse the app again, say so plainly.
        if refused {
            g.content(|ui| {
                if widgets::callout(
                    ui,
                    Tone::Warn,
                    "Inara answered \"no access allowed\":",
                    "it isn't accepting requests from \"Elite Nexus\" right now, so sync is paused. Inara approved the app in October 2026, so this is unexpected: check Inara for news, or ask its author.",
                    &format!("Contact Inara {}", icon::ARROW_SQUARE_OUT),
                ) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://inara.cz/elite/cmdr/1/"));
                }
            });
        }
        status_rows(g, s);
        if !refused {
            g.content(|ui| {
                widgets::footnote(
                    ui,
                    "Inara accepts uploads only from apps it has approved by name; it approved \"Elite Nexus\" in October 2026. Updates go in batches at least 35 seconds apart, within Inara's limit of about two requests a minute.",
                );
            });
        }
    });
    changed
}

/// Screenshot runs (`--tab sync`): the page with every service switched on and a sample of what each reports (an
/// upload accepted, one paused, an error, Inara's key confirmed), drawn from a copy that is never saved or applied, so
/// no data folder ever has a service switched on.
/// `variant`: `sync` (two commanders: EDSM's card asks which commander its account is for), `sync-owner` (EDSM's says
/// whom it uploads for, chosen, with Change and Reset; Inara's waits for Inara's answer), `sync-one` (one commander:
/// the cards as they always were), `sync-inara` (Inara refused a check naming nobody: its card asks) or `sync-twins`
/// (two commanders of one name, told apart by last played and ship).
pub fn show_sample(ui: &mut Ui, st: &mut AccountsUi, tab: &str) {
    let mut parts = tab.split(',');
    let variant = parts.next().unwrap_or_default();
    let mods: Vec<&str> = parts.collect();
    let to_inara = mods.contains(&"inara");
    let mut acc = Accounts {
        eddn_listen: true,
        eddn_upload: true,
        edsm_enabled: true,
        edsm_commander: "Test Pilot".into(),
        edsm_api_key: "sample".into(),
        inara_enabled: true,
        inara_api_key: "sample".into(),
        edastro_enabled: true,
        edastro_paused: true,
        ..Default::default()
    };
    let now = nexus_journal::Timestamp::now();
    let minutes = |m: i64| nexus_journal::Timestamp(now.0 - m * 60);
    let pilots = vec!["Test Pilot".to_string(), "Second Pilot".to_string()];
    let pilots_owned = pilots.clone();
    let uplink = UplinkStatus {
        eddn: ServiceStatus { enabled: true, sent: 42, queued: 1, last_success: Some(minutes(3)), ..Default::default() },
        edastro: ServiceStatus { enabled: true, paused: Some("you paused sharing".into()), ..Default::default() },
        edsm: ServiceStatus {
        enabled: true,
        sent: 17,
        failed: 2,
        last_success: Some(minutes(25)),
        last_error: Some("EDSM refused the key (203: commander name or API key not found)".into()),
        last_error_at: Some(minutes(4)),
        queued: 6,
        held_expired: 2,
        // Two commanders and an EDSM name that is neither's: the page asks whose account it is.
        owner: Some(KeyOwner { commanders: pilots.clone(), previous: Some("Second Pilot".into()), ..Default::default() }),
        ..Default::default()
        },
        inara: ServiceStatus {
            enabled: true,
            sent: 9,
            last_success: Some(minutes(1)),
            account: Some(nexus_uplink::Account { name: "Test Pilot".into(), url: Some("https://inara.cz/elite/cmdr/1/".into()), cmdr_name: Some("Test Pilot".into()) }),
            // Inara named the key's commander: the other one's events are left out.
            owner: Some(KeyOwner { cmdr: Some("Test Pilot".into()), how: Some(OwnerHow::Name), commanders: pilots, ..Default::default() }),
            skipped: 14,
            skipped_cmdr: Some("Second Pilot".into()),
            ..Default::default()
        },
        two_games: false,
        held_back: None,
    };
    let mut uplink = uplink;
    if variant == "sync-one" {
        let one = || Some(KeyOwner { cmdr: Some("Test Pilot".into()), how: Some(OwnerHow::Only), commanders: vec!["Test Pilot".into()], ..Default::default() });
        uplink.edsm.owner = one();
        uplink.edsm.held_expired = 0;
        uplink.inara.owner = one();
        uplink.inara.skipped = 0;
        uplink.inara.skipped_cmdr = None;
    }
    if variant == "sync-owner" {
        uplink.edsm.owner = Some(KeyOwner { cmdr: Some("Test Pilot".into()), how: Some(OwnerHow::Chosen), commanders: pilots_owned.clone(), ..Default::default() });
        uplink.edsm.skipped = 3;
        uplink.edsm.skipped_cmdr = Some("Second Pilot".into());
        uplink.inara.account = None;
        uplink.inara.checking = true;
        uplink.inara.owner = Some(KeyOwner { commanders: pilots_owned.clone(), asking_inara: true, ..Default::default() });
        uplink.inara.skipped = 0;
        uplink.inara.skipped_cmdr = None;
    }
    if variant == "sync-inara" {
        // Two commanders; Inara refused to say whose key it is when asked naming nobody: its card asks the user.
        uplink.edsm.owner = Some(KeyOwner { cmdr: Some("Test Pilot".into()), how: Some(OwnerHow::Name), commanders: pilots_owned.clone(), ..Default::default() });
        uplink.edsm.held_expired = 0;
        uplink.inara.account = None;
        uplink.inara.sent = 0;
        uplink.inara.last_success = None;
        uplink.inara.queued = 4;
        uplink.inara.owner = Some(KeyOwner { commanders: pilots_owned.clone(), inara_needs_name: true, ..Default::default() });
        uplink.inara.skipped = 0;
        uplink.inara.skipped_cmdr = None;
    }
    if variant == "sync-twins" {
        // Two commanders of one name on two accounts, told apart by when they last played and in which ship.
        let twins = vec!["Test Pilot".to_string(), "Test Pilot".to_string()];
        let fids = vec!["F1".to_string(), "F2".to_string()];
        let notes = vec!["last played 2026-12-05 · Krait Phantom".to_string(), "last played 2026-11-20 · Python".to_string()];
        uplink.edsm.owner = Some(KeyOwner { commanders: twins.clone(), fids: fids.clone(), notes: notes.clone(), ..Default::default() });
        uplink.edsm.held_expired = 0;
        uplink.inara.owner = Some(KeyOwner { cmdr: Some("Test Pilot".into()), cmdr_fid: Some("F1".into()), how: Some(OwnerHow::Chosen), commanders: twins, fids, notes, ..Default::default() });
        uplink.inara.skipped_cmdr = Some("Test Pilot".into());
    }
    // `,games`: two copies of the game running; `,held`: the last line held back, inside an Operation.
    uplink.two_games = mods.contains(&"games");
    uplink.held_back = mods.contains(&"held").then_some(nexus_uplink::session::NOT_MAIN_GAME);
    let status = StatusView { eddn_feed: Some("63 msgs/min · 2,140 received · 812 updates stored".into()), uplink };
    st.inara_first = to_inara;
    show(ui, &mut acc, st, "Test Pilot", &status);
    st.inara_first = false;
    st.check_inara = false;
    st.choose = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_uplink::KeyOwner;

    #[test]
    fn the_tag_waits_while_no_commander_owns_the_key() {
        let mut s = ServiceStatus { enabled: true, ..Default::default() };
        assert_eq!(state_words(true, false, &s, "Syncing").0, "Syncing");
        s.owner = Some(KeyOwner { commanders: vec!["A".into(), "B".into()], ..Default::default() });
        assert_eq!(state_words(true, false, &s, "Syncing").0, "Waiting for you", "the card says nothing is sent until you choose");
        if let Some(o) = s.owner.as_mut() {
            o.asking_inara = true;
        }
        assert_eq!(state_words(true, false, &s, "Syncing").0, "Checking");
        if let Some(o) = s.owner.as_mut() {
            o.cmdr = Some("A".into());
        }
        assert_eq!(state_words(true, false, &s, "Syncing").0, "Syncing");
        assert_eq!(state_words(false, false, &s, "Syncing").0, "Off");
    }
}