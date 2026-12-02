//! First-run welcome: what Elite Nexus found, and the few choices that matter. A sheet over the window, as a Mac app
//! shows on first launch: the commander and what the journals hold as figures, the choices as switch rows, and the
//! way on as buttons.

use crate::settings::Settings;
use crate::theme::{corner, pal, role, space};
use crate::widgets::{self, Figure, Tone, group};
use egui::{Align, Align2, Layout, Sense, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_model::GameState;

pub enum WelcomeResult {
    Open,
    Done,
    GoToAccounts,
}

/// The sheet's width.
const WIDTH: f32 = 560.0;

pub fn show(ctx: &egui::Context, settings: &mut Settings, gs: Option<&GameState>, journal_files: usize) -> WelcomeResult {
    let mut result = WelcomeResult::Open;
    let frame = widgets::popover_frame(&ctx.style_of(ctx.theme())).inner_margin(egui::Margin::same(space::S32 as i8));
    egui::Modal::new(egui::Id::new("welcome")).frame(frame).show(ctx, |ui: &mut Ui| {
        ui.set_width(WIDTH);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            // The app's mark, as in the sidebar.
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
            ui.painter().rect_filled(rect, corner::CALLOUT, pal::ACCENT);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon::DIAMOND, egui::FontId::proportional(30.0), pal::ON_ACCENT);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                ui.label(role::PAGE_TITLE.text("Welcome to Elite Nexus"));
                let line = match gs {
                    Some(gs) => format!("o7 CMDR {}. Here's what Elite Nexus found.", gs.cmdr.name),
                    None => "Here's what Elite Nexus found.".to_string(),
                };
                ui.add(egui::Label::new(role::BODY.with_color(pal::DIM).text(line)).wrap());
            });
        });
        ui.add_space(space::S24);
        match gs {
            Some(gs) => {
                let files = journal_files.to_string();
                let jumps = gs.history.jumps.len().to_string();
                let systems = gs.history.visited.len().to_string();
                let ships = gs.fleet.ships.len().to_string();
                widgets::figure_row(
                    ui,
                    &[
                        Figure::new(&files, "Journal files").zero(journal_files == 0),
                        Figure::new(&jumps, "Jumps").zero(gs.history.jumps.is_empty()),
                        Figure::new(&systems, "Systems").zero(gs.history.visited.is_empty()),
                        Figure::new(&ships, "Ships").zero(gs.fleet.ships.is_empty()),
                    ],
                );
                if gs.carrier.owned() {
                    ui.add_space(space::S12);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        ui.label(role::SECONDARY.text("And your carrier"));
                        widgets::badge(ui, &gs.carrier.name, pal::GRAY);
                    });
                }
            }
            None => widgets::banner(ui, Tone::Info, "No commander found in the journal folder yet.", "Start the game and Elite Nexus picks everything up live."),
        }
        ui.add_space(space::S24);
        ui.label(role::LABEL.text("A few choices to start with"));
        ui.add_space(space::S8);
        group(ui, |g| {
            g.switch(&mut settings.tts_enabled, "Speak important alerts", "High-value bodies, sample spacing, fuel, interdictions…");
            g.switch(&mut settings.accounts.eddn_listen, "Receive the live market feed", "Fresh prices from every commander, in real time.");
            g.switch(&mut settings.accounts.eddn_upload, "Share my station and exploration data", "Like EDMC and EDDiscovery: game data only, no credits, cargo or personal info.");
            g.switch(&mut settings.auto_copy_next_system, "Copy the next system after each jump", "Paste it straight into the galaxy map.");
        });
        ui.add_space(space::S8);
        widgets::footnote(ui, "You can change any of this later in Settings and Accounts & sync.");
        ui.add_space(space::S24);
        ui.horizontal(|ui| {
            if widgets::button(ui, &format!("{} Connect EDSM or Inara", icon::PLUGS_CONNECTED)).clicked() {
                result = WelcomeResult::GoToAccounts;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::primary_button(ui, "Let's fly").clicked() {
                    result = WelcomeResult::Done;
                }
            });
        });
    });
    result
}
