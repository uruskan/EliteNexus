//! HUD & cockpit. HUD colours: the game's own colour matrix (`GraphicsConfigurationOverride.xml`)
//! with presets, simple controls, a live preview and the honest limits of what the matrix can
//! change, plus "Keep hostile red, friendly green and shield blue" through Elite Nexus's graphics
//! hook (`nexus_hud::dimmer`). Glare and exposure (glare.rs): the tone-mapping values in the same
//! file. Cockpit lights (cockpit.rs): the dimmer, which installs the hook.

use crate::settings::HudTheme;
use crate::theme::{corner, pal, role, size, space};
use crate::widgets::{self, Group, Steps, Tone, card, card_with, footnote, group};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use nexus_hud::dimmer::{self, HookConfig, Protect, Status};
use nexus_hud::install::GameInstall;
use nexus_hud::{Adjust, HudMatrix, OverrideFile, palette, presets};
use std::cell::Cell;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Simple,
    Matrix,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Yours,
    Standard,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Colours,
    Glare,
    Cockpit,
}

pub struct HudUi {
    tab: Tab,
    glare: super::glare::GlareUi,
    cockpit: super::cockpit::CockpitUi,
    /// The override file as last read or written.
    file: Option<Result<OverrideFile, String>>,
    /// The colours the game will use from the file: `Ok(None)` = standard.
    current: Result<Option<HudMatrix>, String>,
    /// Game folders found, to warn when EDHM (which needs the standard matrix) is installed.
    installs: Vec<GameInstall>,
    /// The theme being edited is `base` with `adjust` on top.
    base: HudMatrix,
    adjust: Adjust,
    mode: Mode,
    view: View,
    status: Option<(bool, String)>,
    paste: String,
    theme_name: String,
    more: bool,
    /// `--tab <preset>` (screenshots): start from this preset instead of the file.
    start_preset: Option<String>,
    /// `--tab hue:<degrees>` (screenshots): the Colour slider, set on top of the theme started from.
    start_hue: Option<f32>,
    /// The game folder and Elite Nexus's graphics hook in it (the Cockpit lights tab installs it),
    /// which "Keep hostile red, friendly green and shield blue" needs.
    hook_folder: Option<PathBuf>,
    hook: Option<Status>,
    /// The last calibration found the HUD shaders (their fixes exist).
    hook_hud_ready: bool,
    /// The protection as shown; saved to the game's config as soon as a change settles.
    protect: Protect,
    protect_options: bool,
    protect_status: Option<(bool, String)>,
    /// The game folder chosen in Settings when the game folders were last looked for.
    game_dir_seen: Option<PathBuf>,
    /// Choosing the game folder when it wasn't found, and the folder chosen (for the settings).
    picker: crate::folders::Picker,
    game_dir_picked: Option<Option<PathBuf>>,
    /// `--tab bottom` (screenshots): the page scrolled to its end, to see the cards under the first screenful.
    to_bottom: bool,
}

impl Default for HudUi {
    fn default() -> Self {
        HudUi {
            tab: Tab::Colours,
            glare: Default::default(),
            cockpit: Default::default(),
            file: None,
            current: Ok(None),
            installs: Vec::new(),
            base: HudMatrix::IDENTITY,
            adjust: Adjust::default(),
            mode: Mode::Simple,
            view: View::Yours,
            status: None,
            paste: String::new(),
            theme_name: String::new(),
            more: false,
            start_preset: None,
            start_hue: None,
            hook_folder: None,
            hook: None,
            hook_hud_ready: false,
            protect: Protect::default(),
            protect_options: false,
            protect_status: None,
            game_dir_seen: None,
            picker: Default::default(),
            game_dir_picked: None,
            to_bottom: false,
        }
    }
}

impl HudUi {
    /// Opens the Cockpit lights tab (from the notice about an old dimmer install).
    pub fn show_cockpit(&mut self) {
        self.tab = Tab::Cockpit;
    }

    /// Whether Cockpit lights is currently recording a calibration.
    pub fn recording(&self) -> bool {
        self.cockpit.recording()
    }

    /// Finishes a running cockpit-light calibration when the game closes, even while another page or tab is open.
    pub fn poll_calibration(&mut self, ctx: &egui::Context, playing: bool, game: super::cockpit::GameBuild) {
        let was_recording = self.cockpit.recording();
        self.cockpit.poll_calibration(ctx, &self.installs, playing, game);
        if was_recording && !self.cockpit.recording() {
            self.read_hook();
        }
    }

    /// `tab` (screenshots): `glare` opens Glare and exposure, `cockpit` Cockpit lights; a preset name
    /// such as `mocha` or `royalpurple` starts the colours from that theme; `hue:<degrees>` (0 to 360)
    /// sets the Colour slider on top of it; `options` opens the protection's options; `matrix` shows the nine numbers,
    /// `share` opens "Use a theme someone shared"; `bottom` scrolls to the page's end; `install` and `remove` (with `cockpit`) show what Install and Remove
    /// ask first. Combine them with commas: `empireblue,options`, `mocha,hue:120`. Nothing is written to the game.
    pub fn new(tab: Option<&str>) -> Self {
        let mut st = HudUi::default();
        for t in tab.unwrap_or_default().split(',').map(str::trim).filter(|t| !t.is_empty()) {
            let lower = t.to_ascii_lowercase();
            if let Some(hue) = lower.strip_prefix("hue:") {
                // A hue that isn't a number is left out, not taken for a theme's name.
                st.start_hue = hue.trim().parse::<f32>().ok().filter(|h| h.is_finite()).map(|h| h.clamp(0.0, 360.0));
                continue;
            }
            match lower.as_str() {
                "glare" => st.tab = Tab::Glare,
                "cockpit" => st.tab = Tab::Cockpit,
                "options" => st.protect_options = true,
                "matrix" => st.mode = Mode::Matrix,
                "share" => st.more = true,
                "bottom" => st.to_bottom = true,
                "install" | "remove" => st.cockpit.screenshot_confirm(&lower),
                _ => st.start_preset = Some(t.to_owned()),
            }
        }
        st
    }

    /// Screenshots: the theme asked for with `--tab`, then the hue on top of it (starting from a theme resets the
    /// simple controls, so the hue comes second).
    fn start_as_asked(&mut self) {
        let wanted = self.start_preset.take().map(|t| t.replace([' ', '-', '_'], "").to_ascii_lowercase());
        if let Some(p) = wanted.and_then(|t| presets::ALL.iter().find(|p| p.name.replace(' ', "").eq_ignore_ascii_case(&t))) {
            self.start_from(p.matrix);
        }
        if let Some(hue) = self.start_hue.take() {
            self.adjust.hue = hue;
        }
    }

    /// Reads what's in the game folder: is the graphics hook there, and how is the protection set.
    fn read_hook(&mut self) {
        self.hook_folder = super::cockpit::game_folder(&self.installs);
        self.hook = self.hook_folder.as_deref().map(dimmer::status);
        self.hook_hud_ready = self.hook_folder.as_deref().and_then(dimmer::read_calibration).is_some_and(|c| !c.hud.is_empty());
        if let Some(Status::Installed { config }) = &self.hook {
            self.protect = config.protect;
        }
    }

    /// The protection as the game will apply it: `None` while it's off or can't run.
    fn protection(&self) -> Option<Protect> {
        (matches!(self.hook, Some(Status::Installed { .. })) && self.protect.on).then_some(self.protect)
    }

    fn saved_protect(&self) -> Option<Protect> {
        match &self.hook {
            Some(Status::Installed { config }) => Some(config.protect),
            _ => None,
        }
    }

    /// Writes the protection into the game's 3Dmigoto config, keeping the dimmer's settings there.
    fn save_protect(&mut self) {
        let Some(folder) = self.hook_folder.clone() else { return };
        let before = self.saved_protect();
        let result = match dimmer::status(&folder) {
            Status::Installed { config } => dimmer::save_config(&folder, &HookConfig { protect: self.protect, ..config }),
            _ => Err(dimmer::DimmerError::NotOurs),
        };
        self.protect_status = Some(match result {
            Ok(()) => (
                true,
                match (before.is_some_and(|b| b.on), self.protect.on) {
                    (false, true) => "Saved. From its next start the game keeps hostile red, friendly green and shield blue, and your theme colours only the HUD's orange.",
                    (true, false) => "Saved. From its next start the game themes every HUD colour again.",
                    _ => "Saved. The game uses these shares from its next start.",
                }
                .into(),
            ),
            Err(e) => (false, e.to_string()),
        });
        // Show what's really in the file now (the old settings, if saving failed).
        self.read_hook();
    }

    fn edit(&self) -> HudMatrix {
        self.base.then(&HudMatrix::from_adjust(&self.adjust))
    }

    fn start_from(&mut self, m: HudMatrix) {
        self.base = m;
        self.adjust = Adjust::default();
    }

    /// Reads the override file and starts editing what it holds; looks for the game's folders.
    fn load(&mut self) {
        let file = nexus_hud::default_graphics_dir().ok_or_else(|| nexus_hud::HudError::NoOptionsDir.to_string()).and_then(|d| OverrideFile::load(&d).map_err(|e| e.to_string()));
        self.current = match &file {
            Ok(f) => f.matrix().map_err(|e| e.to_string()),
            Err(e) => Err(e.clone()),
        };
        self.start_from(self.current.clone().ok().flatten().unwrap_or(HudMatrix::IDENTITY));
        self.file = Some(file);
        self.find_game();
        self.start_as_asked();
    }

    /// Looks for the game folders (the one chosen in Settings, else every one found) and what's in them.
    fn find_game(&mut self) {
        self.game_dir_seen = nexus_hud::install::game_dir();
        self.installs = nexus_hud::install::installs();
        self.read_hook();
        self.glare.reload(self.file.as_ref(), &self.installs);
        self.cockpit.reload();
    }

    fn apply(&mut self) {
        let m = self.edit();
        let Some(Ok(file)) = self.file.as_mut() else { return };
        // The standard matrix is written as "no override", which leaves the file as the game made it.
        let target = (!m.is_identity()).then_some(m);
        self.status = Some(match file.save(target.as_ref()) {
            Ok(()) => {
                self.current = Ok(target);
                (true, if target.is_some() { "Saved. Elite Dangerous shows the new colours the next time it starts.".into() } else { "Back to the standard orange the next time Elite Dangerous starts.".into() })
            }
            Err(e) => (false, e.to_string()),
        });
    }

    /// The game folder with EDHM switched on, if any.
    fn edhm(&self) -> Option<&GameInstall> {
        self.installs.iter().find(|i| i.shader_mod.is_some_and(|m| m.edhm && m.enabled))
    }
}

/// The page's tabs, drawn in its header bar (`widgets::page_tabs`).
const TABS: [(Tab, &str); 3] = [(Tab::Colours, "HUD colours"), (Tab::Glare, "Glare and exposure"), (Tab::Cockpit, "Cockpit lights")];

/// The page's tabs and the one open, for the header bar.
pub fn bar_tabs(st: &HudUi) -> widgets::BarTabs {
    widgets::bar_tabs(&TABS, st.tab)
}

/// Returns true when the saved themes or the game folder changed (settings to save).
pub fn show(ui: &mut Ui, st: &mut HudUi, themes: &mut Vec<HudTheme>, game_dir: &mut Option<PathBuf>, playing: bool, game: super::cockpit::GameBuild, rt: &tokio::runtime::Handle) -> bool {
    if st.file.is_none() {
        st.load();
    } else if st.game_dir_seen != nexus_hud::install::game_dir() {
        // Chosen in Settings or on one of these tabs.
        st.find_game();
    }
    if let Some(t) = widgets::page_tabs(ui, st.tab, &TABS) {
        if t != st.tab {
            // HUD colours and Cockpit lights share the graphics hook: each shows what the other did.
            st.read_hook();
            st.cockpit.reload();
        }
        st.tab = t;
    }
    let mut changed = match st.tab {
        Tab::Colours => colours(ui, st, themes, playing),
        Tab::Glare => {
            super::glare::show(ui, &mut st.glare, &mut st.file, playing);
            false
        }
        Tab::Cockpit => {
            super::cockpit::show(ui, &mut st.cockpit, &st.installs, playing, game, rt);
            false
        }
    };
    if st.to_bottom {
        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
    }
    for picked in [st.game_dir_picked.take(), st.cockpit.game_dir_picked.take()].into_iter().flatten() {
        *game_dir = picked;
        changed = true;
    }
    changed
}


fn colours(ui: &mut Ui, st: &mut HudUi, themes: &mut Vec<HudTheme>, playing: bool) -> bool {
    let mut changed = false;
    if let Some(g) = st.edhm() {
        let detail = "It colours the HUD with its own shaders and needs this setting left at the standard orange: use EDHM's own colour settings instead, and expect EDHM-UI to reset what you apply here.";
        let folder = g.folder.display().to_string();
        ui.scope(|ui| widgets::banner(ui, Tone::Warn, &format!("EDHM is installed ({} game folder).", g.store), detail)).response.on_hover_text(folder);
        widgets::page_gap(ui);
    }
    if playing {
        widgets::state_banner(ui, "hud.game-running", "The game is running:", "it reads these colours only when it starts, so they appear after you quit to the desktop and start it again.");
        widgets::page_gap(ui);
    }
    let edit = st.edit();
    let protect = st.protection();
    let view = Cell::new(st.view);
    // From a wide window on, the preview in a card of its own beside the controls, with what the setting can't do under
    // it; narrower, the preview first, the controls under it and what the setting can't do last.
    let wide = ui.available_width() >= 2.0 * PANE + widgets::GAP;
    widgets::split(
        ui,
        0.5,
        PANE,
        |ui| {
            preview_card(ui, &edit, protect.as_ref(), &view);
            if wide {
                widgets::page_gap(ui);
                limits_card(ui);
            }
        },
        |ui| {
            changed |= controls(ui, st, themes, playing, &edit);
            if !wide {
                widgets::page_gap(ui);
                limits_card(ui);
            }
        },
    );
    st.view = view.get();
    changed
}

/// The narrowest a pane of a tab's two may be before they stack.
pub(super) const PANE: f32 = 400.0;

/// The preview, its key of standard colours and what the colours put at risk.
fn preview_card(ui: &mut Ui, edit: &HudMatrix, protect: Option<&Protect>, view: &Cell<View>) {
    card_with(
        ui,
        "Preview",
        |ui| {
            let mut v = view.get();
            widgets::segmented(ui, &mut v, &[(View::Yours, "Your colours"), (View::Standard, "Standard")]);
            view.set(v);
        },
        |ui| {
            let shown = if view.get() == View::Standard { HudMatrix::IDENTITY } else { *edit };
            preview(ui, &shown, protect);
            ui.add_space(space::S12);
            swatches(ui, &shown, protect);
            for w in palette::concerns(edit, protect) {
                ui.add_space(space::S12);
                widgets::callout(ui, Tone::Warn, w, "", "");
            }
            ui.add_space(space::S8);
            footnote(ui, "An impression, not a screenshot: the game draws its HUD with glow and transparency, and Odyssey renders some colours (reds especially) a little differently.");
        },
    );
}

fn controls(ui: &mut Ui, st: &mut HudUi, themes: &mut Vec<HudTheme>, playing: bool, edit: &HudMatrix) -> bool {
    let mut changed = false;
    let reload = Cell::new(false);
    card_with(
        ui,
        "In the game",
        |ui| {
            if widgets::icon_button(ui, icon::ARROW_CLOCKWISE, "Read the file again").clicked() {
                reload.set(true);
            }
        },
        |ui| in_the_game(ui, st, themes, playing, edit),
    );
    if reload.get() {
        st.load();
        st.status = None;
    }
    widgets::page_gap(ui);
    card(ui, "Start from", |ui| {
        let mut tiles: Vec<widgets::ColourChoice> = presets::ALL
            .iter()
            .map(|p| widgets::ColourChoice { colour: colour(&p.matrix, palette::ORANGE.rgb), title: p.name, tip: p.note, picked: st.base.approx_eq(&p.matrix) && st.adjust == Adjust::default() })
            .collect();
        tiles.extend(themes.iter().map(|t| widgets::ColourChoice {
            colour: colour(&t.matrix, palette::ORANGE.rgb),
            title: &t.name,
            tip: "Your theme. Right-click to delete it.",
            picked: st.base.approx_eq(&t.matrix) && st.adjust == Adjust::default(),
        }));
        let responses = widgets::colour_choices(ui, &tiles, 0.0);
        let mut remove = None;
        for (i, r) in responses.into_iter().enumerate() {
            match i.checked_sub(presets::ALL.len()) {
                None => {
                    if r.clicked() {
                        st.start_from(presets::ALL[i].matrix);
                    }
                }
                Some(k) => {
                    let Some(t) = themes.get(k) else { continue };
                    if r.clicked() {
                        st.start_from(t.matrix);
                    }
                    r.context_menu(|ui| {
                        if ui.button(format!("{} Delete \"{}\"", icon::TRASH, t.name)).clicked() {
                            remove = Some(k);
                            ui.close();
                        }
                    });
                }
            }
        }
        if let Some(i) = remove {
            themes.remove(i);
            changed = true;
        }
    });
    widgets::page_gap(ui);
    let shown_mode = st.mode;
    let picked = Cell::new(None);
    card_with(
        ui,
        "Adjust",
        |ui| {
            let mut mode = shown_mode;
            if widgets::segmented(ui, &mut mode, &[(Mode::Simple, "Simple"), (Mode::Matrix, "Matrix")]) {
                picked.set(Some(mode));
            }
        },
        |ui| {
            if let Some(mode) = picked.take() {
                if mode == Mode::Matrix {
                    // The matrix view edits the combined result directly.
                    st.start_from(st.edit());
                }
                st.mode = mode;
            }
            match st.mode {
                Mode::Simple => simple(ui, st),
                Mode::Matrix => matrix_grid(ui, st),
            }
        },
    );
    widgets::page_gap(ui);
    card(ui, "Share and keep", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let save_w = 120.0;
            let w = (ui.available_width() - save_w - space::S8).max(120.0);
            widgets::text_field(ui, &mut st.theme_name, "Name this theme", w);
            let name = st.theme_name.trim().to_string();
            if ui.add_enabled_ui(!name.is_empty(), |ui| widgets::action_tall(ui, "Save theme", widgets::Action::Secondary)).inner.clicked() {
                match themes.iter_mut().find(|t| t.name == name) {
                    Some(t) => t.matrix = *edit,
                    None => themes.push(HudTheme { name, matrix: *edit }),
                }
                st.theme_name.clear();
                changed = true;
            }
        });
        ui.add_space(space::S12);
        ui.horizontal_wrapped(|ui| {
            if widgets::button(ui, &format!("{} Copy as XML", icon::COPY)).on_hover_text("The three <Matrix…> lines commanders share on forums").clicked() {
                ui.ctx().copy_text(edit.to_snippet());
                st.status = Some((true, "Copied the three matrix lines to the clipboard.".into()));
            }
        });
        ui.add_space(space::S8);
        widgets::disclosure(ui, &mut st.more, "Use a theme someone shared");
        if st.more {
            widgets::mono_well(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut st.paste)
                        .frame(egui::Frame::NONE)
                        .hint_text(role::MONO.with_color(pal::DIM).text("Paste the <MatrixRed>, <MatrixGreen> and <MatrixBlue> lines"))
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
            });
            ui.add_space(space::S8);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                let parsed = HudMatrix::from_snippet(&st.paste);
                if ui.add_enabled_ui(parsed.is_some(), |ui| widgets::button(ui, "Use it")).inner.clicked()
                    && let Some(m) = parsed {
                        st.start_from(m);
                        st.mode = Mode::Matrix;
                        st.paste.clear();
                    }
                if !st.paste.trim().is_empty() && parsed.is_none() {
                    ui.label(role::SECONDARY.with_color(pal::WARN).text(format!("{}  No <MatrixRed>-style lines with three numbers found.", icon::WARNING)));
                }
            });
        }
    });
    changed
}

/// What the game uses now, Apply and Undo, and the protection of hostile red, friendly green and shield blue.
fn in_the_game(ui: &mut Ui, st: &mut HudUi, themes: &[HudTheme], playing: bool, edit: &HudMatrix) {
    match &st.current {
        Ok(current) => {
            let (m, name) = match current {
                None => (HudMatrix::IDENTITY, "Standard orange"),
                Some(m) => (*m, presets::ALL.iter().find(|p| p.matrix.approx_eq(m)).map(|p| p.name).or_else(|| themes.iter().find(|t| t.matrix.approx_eq(m)).map(|t| t.name.as_str())).unwrap_or("Your own colours")),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                dot(ui, colour(&m, palette::ORANGE.rgb), 8.0);
                ui.label(role::HEADING.text(name));
            });
        }
        Err(e) => {
            let detail = if matches!(st.file, Some(Ok(_))) { "The game most likely ignores a file it can't read, too. Elite Nexus won't change it: fix or delete it, then reload." } else { "" };
            widgets::callout(ui, Tone::Danger, e, detail, "");
        }
    }
    if let Some(Ok(f)) = &st.file {
        let path = f.path.display().to_string();
        ui.add(egui::Label::new(role::SECONDARY.text(&path)).truncate()).on_hover_text(path);
    }
    let unsaved = st.current.as_ref().ok().is_some_and(|c| !c.unwrap_or(HudMatrix::IDENTITY).approx_eq(edit));
    let can_save = matches!(st.file, Some(Ok(_))) && st.current.is_ok();
    if can_save {
        widgets::block_gap(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if unsaved {
                if widgets::primary_button(ui, &format!("{} Apply to Elite Dangerous", icon::CHECK)).clicked() {
                    st.apply();
                }
                if widgets::button(ui, "Undo changes").clicked() {
                    st.start_from(st.current.clone().ok().flatten().unwrap_or(HudMatrix::IDENTITY));
                    st.status = None;
                }
                if st.status.is_none() {
                    widgets::badge(ui, "Not applied yet", pal::WARN);
                }
            } else {
                ui.label(role::SECONDARY.text("Pick a theme or adjust the colours, then apply them here."));
            }
        });
    }
    if let Some((ok, msg)) = &st.status {
        ui.add_space(space::S8);
        outcome(ui, *ok, msg);
    }
    if !playing {
        footnote(ui, "The game reads these colours when it starts.");
    }
    if let Some(Ok(f)) = &st.file
        && f.backup_path().exists() {
            let b = f.backup_path().display().to_string();
            ui.scope(|ui| footnote(ui, "Your file as it was before Elite Nexus first changed it is kept next to it.")).response.on_hover_text(b);
        }
    widgets::divider(ui);
    protect_controls(ui, st);
}

/// Hue, saturation and brightness on top of the theme picked under "Start from".
fn simple(ui: &mut Ui, st: &mut HudUi) {
    widgets::labelled(ui, "Colour", |ui| hue_strip(ui, st));
    ui.add_space(space::S16);
    let right = ui.max_rect().right();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S24, space::S12);
        widgets::labelled(ui, "Saturation", |ui| {
            let mut pct = f64::from(st.adjust.saturation * 100.0);
            if widgets::number_field(ui, &mut pct, 0.0..=150.0, Steps::By(5.0), 0, " %").changed() {
                st.adjust.saturation = pct as f32 / 100.0;
            }
        });
        widgets::labelled(ui, "Brightness", |ui| {
            let mut pct = f64::from(st.adjust.brightness * 100.0);
            if widgets::number_field(ui, &mut pct, 20.0..=150.0, Steps::By(5.0), 0, " %").changed() {
                st.adjust.brightness = pct as f32 / 100.0;
            }
        });
        if st.adjust != Adjust::default() {
            // A labelled field doesn't wrap by itself (it takes the row's room before it knows its size, and the row's own
            // room isn't the card's): the button goes to a row of its own where it wouldn't fit beside the fields before
            // the card's edge.
            if right - ui.cursor().min.x < 180.0 {
                ui.end_row();
            }
            widgets::labelled(ui, " ", |ui| {
                if widgets::action_tall(ui, "Reset adjustments", widgets::Action::Secondary).clicked() {
                    st.adjust = Adjust::default();
                }
            });
        }
    });
    ui.add_space(space::S12);
    footnote(ui, "Brightness below 100 % dims the whole HUD.");
    if st.protection().is_some() {
        footnote(ui, "Turning the colour moves the HUD's orange round the wheel; hostile red, friendly green and shield blue keep their colours while \"Keep hostile red…\" is on.");
    } else {
        footnote(ui, "Turning the colour moves every HUD colour round the wheel together, so hostile red and shield blue change too: check them in the preview.");
    }
}

/// "Keep hostile red, friendly green and shield blue": needs Elite Nexus's graphics hook; saved to
/// the game's 3Dmigoto config as soon as a change settles, and read by the game when it starts.
fn protect_controls(ui: &mut Ui, st: &mut HudUi) {
    const TITLE: &str = "Keep hostile red, friendly green and shield blue";
    let open_cockpit = match &st.hook {
        Some(Status::Installed { .. }) => {
            group(ui, |g| g.switch(&mut st.protect.on, TITLE, "Your theme then colours only the HUD's orange."));
            false
        }
        Some(Status::None) => why_not(ui, Tone::Info, TITLE, "Needs Elite Nexus's graphics hook, which the Cockpit lights tab installs. Its dimmer can be switched off there if you only want this.", true),
        Some(Status::Unmanaged { .. }) => why_not(ui, Tone::Info, TITLE, "Needs Elite Nexus to manage the graphics hook in the game folder: Cockpit lights › Let Elite Nexus manage it.", true),
        Some(Status::Foreign { edhm: true }) => why_not(ui, Tone::Warn, TITLE, "Can't be used with EDHM: it needs Elite Nexus's graphics hook, and EDHM already holds the game's d3d11.dll.", false),
        Some(Status::Foreign { edhm: false }) => why_not(ui, Tone::Warn, TITLE, "Can't be used with the other 3Dmigoto mod in the game folder: it needs Elite Nexus's graphics hook, and the two can't share the game's d3d11.dll.", false),
        Some(Status::Incomplete) => why_not(ui, Tone::Warn, TITLE, "Needs Elite Nexus's graphics hook, and an install of it stopped part-way: Remove on Cockpit lights deletes what's left, then install it again.", true),
        Some(Status::StrayHook) => why_not(ui, Tone::Warn, TITLE, "Needs Elite Nexus's graphics hook. 3Dmigoto's d3d11.dll is in the game folder without its configuration: Cockpit lights says what to do.", true),
        None if nexus_hud::install::game_dir().is_some() => why_not(ui, Tone::Warn, TITLE, "Needs Elite Dangerous's folder.", false),
        None => why_not(ui, Tone::Warn, TITLE, &format!("Needs Elite Dangerous's folder. {}", crate::folders::game_not_found()), false),
    };
    if open_cockpit {
        st.tab = Tab::Cockpit;
        st.cockpit.reload();
    }
    if st.hook.is_none() {
        let mut dir = nexus_hud::install::game_dir();
        if crate::folders::choose_game_folder(ui, &mut st.picker, &mut dir) {
            st.game_dir_picked = Some(dir);
        }
        return;
    }
    if !matches!(st.hook, Some(Status::Installed { .. })) {
        return;
    }
    if st.protect.on && !st.hook_hud_ready {
        ui.add_space(space::S8);
        widgets::callout(ui, Tone::Warn, "Not calibrated yet:", "until the Cockpit lights tab has calibrated the graphics hook, the game has no HUD fix to load and your theme still colours every HUD colour.", "");
    }
    let mut busy = false;
    ui.add_space(space::S8);
    widgets::disclosure(ui, &mut st.protect_options, "Options");
    if st.protect_options {
        let p = &mut st.protect;
        group(ui, |g| {
            busy |= share(g, "Most green", "In the HUD's orange, as a share of its red. Yellower colours keep theirs.", &mut p.max_gr);
            busy |= share(g, "Most blue", "As a share of red. Bluer colours, such as pinks, keep theirs.", &mut p.max_br);
            busy |= share(g, "Least green", "As a share of red. Redder colours, such as hostile red, keep theirs.", &mut p.min_gr);
        });
        footnote(ui, "Frontier documents none of this: adjust if hostile contacts still change colour or parts of the HUD stay orange.");
        let defaults = Protect { on: st.protect.on, ..Protect::default() };
        if st.protect != defaults && widgets::button(ui, "Back to the defaults").clicked() {
            st.protect = defaults;
        }
    }
    // Saved once a change settles, not while a value is being dragged or typed.
    if !busy && st.saved_protect() != Some(st.protect) {
        st.save_protect();
    }
    if let Some((ok, msg)) = &st.protect_status {
        ui.add_space(space::S8);
        outcome(ui, *ok, msg);
    }
}

/// A setting that can't be switched on yet: its title and why on a callout, and (with `link`) the way to the Cockpit
/// lights tab. Returns true when that link is clicked.
fn why_not(ui: &mut Ui, tone: Tone, title: &str, detail: &str, link: bool) -> bool {
    widgets::callout(ui, tone, title, detail, if link { "Go to Cockpit lights" } else { "" })
}

/// A share of red, edited as a percentage. Returns true while it's being dragged or typed.
fn share(g: &mut Group, title: &str, detail: &str, value: &mut f32) -> bool {
    g.row(title, detail, |ui| {
        let mut pct = f64::from(*value * 100.0);
        let r = widgets::number_field(ui, &mut pct, 0.0..=100.0, Steps::By(0.5), 1, " %");
        if r.changed() {
            *value = (pct as f32 * 10.0).round() / 1000.0;
        }
        r.dragged() || r.has_focus()
    })
}

/// What a click did: a tick and the sentence when it worked, a danger callout when it didn't.
pub(super) fn outcome(ui: &mut Ui, ok: bool, msg: &str) {
    if !ok {
        widgets::callout(ui, Tone::Danger, msg, "", "");
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(role::SECONDARY.with_color(pal::GOOD).text(icon::CHECK_CIRCLE));
        ui.add(egui::Label::new(role::SECONDARY.with_color(pal::TEXT).paragraph(msg)).wrap());
    });
}

/// What a setting does or can't do, one point to a line with hairlines between, in `look` (`role::BODY` for what
/// matters most, `role::SECONDARY` for what's elsewhere).
pub(super) fn points(ui: &mut Ui, look: crate::theme::Role, lines: &[&str]) {
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            ui.add_space(space::S8);
            widgets::hairline(ui);
            ui.add_space(space::S8);
        }
        ui.add(egui::Label::new(look.paragraph(*l)).wrap());
    }
}

/// A heading inside a card, over a block of [`points`].
pub(super) fn subhead(ui: &mut Ui, title: &str) {
    widgets::block_gap(ui);
    ui.label(role::LABEL.text(title));
    ui.add_space(space::S8 - ui.spacing().item_spacing.y);
}

/// A strip showing what the HUD orange becomes at each hue; click or drag to pick.
fn hue_strip(ui: &mut Ui, st: &mut HudUi) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click_and_drag());
    // Inset by the knob's radius so the knob stays inside at either end.
    let bar = rect.shrink2(vec2(12.0, 5.0));
    if let Some(p) = resp.interact_pointer_pos() {
        st.adjust.hue = ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * 360.0;
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let n = 72;
    let at = |hue: f32| st.base.then(&HudMatrix::from_adjust(&Adjust { hue, ..st.adjust })).apply_srgb(palette::ORANGE.rgb);
    let clip = p.with_clip_rect(bar);
    // Rounded ends: paint the segments, then mask the corners with the card colour.
    for i in 0..n {
        let x0 = bar.left() + bar.width() * i as f32 / n as f32;
        let x1 = bar.left() + bar.width() * (i + 1) as f32 / n as f32 + 0.5;
        clip.rect_filled(Rect::from_x_y_ranges(x0..=x1, bar.y_range()), 0.0, rgb(at(360.0 * (i as f32 + 0.5) / n as f32)));
    }
    p.rect_stroke(bar.expand(0.5), CornerRadius::same(8), Stroke::new(2.0, pal::CARD), egui::StrokeKind::Outside);
    let x = bar.left() + bar.width() * st.adjust.hue / 360.0;
    let knob = pos2(x, rect.center().y);
    p.circle_filled(knob, 10.0, rgb(at(st.adjust.hue)));
    p.circle_stroke(knob, 10.0, Stroke::new(2.5, pal::TEXT));
    resp.on_hover_text(format!("{:.0}°", st.adjust.hue));
}

/// The nine numbers, for exact themes, on a well of monospaced text.
fn matrix_grid(ui: &mut Ui, st: &mut HudUi) {
    ui.add(egui::Label::new(role::SECONDARY.paragraph("Each row says where one colour of the standard HUD goes: how much of it is shown as red, green and blue.")).wrap());
    ui.add_space(space::S8);
    let mut m = st.edit();
    let mut touched = false;
    widgets::mono_well(ui, |ui| {
        egui::Grid::new("hud-matrix").num_columns(4).spacing([space::S16, space::S8]).show(ui, |ui| {
            ui.label("");
            for h in ["Red", "Green", "Blue"] {
                ui.label(role::MONO.with_color(pal::DIM).text(format!("→ {h}")));
            }
            ui.end_row();
            for (i, name) in ["Red", "Green", "Blue"].iter().enumerate() {
                ui.label(role::MONO.with_color(pal::DIM).text(format!("{name} {}", HudMatrix::ROW_NAMES[i]))).on_hover_text(format!("<{}> in the file", HudMatrix::ROW_NAMES[i]));
                for v in m.row_mut(i).iter_mut() {
                    touched |= ui.add(egui::DragValue::new(v).range(-2.0..=2.0).speed(0.005).fixed_decimals(2)).changed();
                }
                ui.end_row();
            }
        });
    });
    if touched {
        st.start_from(m);
    }
}

/// What the matrix can't do, and the tool that can.
fn limits_card(ui: &mut Ui) {
    card(ui, "What this setting changes, and what it can't", |ui| {
        points(
            ui,
            role::BODY,
            &[
                "One colour matrix for the whole interface: cockpit HUD, panels, scanner contacts, shields, station menus, the on-foot HUD and the portraits on mission boards (strong themes give them colour bands). It can't give one element, say the scanner, a colour of its own.",
                "Friend and foe colours move with everything else, which is why the preview warns when hostile and friendly contacts end up alike, or hostile ones turn green. \"Keep hostile red, friendly green and shield blue\" changes that, with Elite Nexus's graphics hook.",
                "The main menu and the store's ship previews stay in the standard colours.",
                "It doesn't touch the cockpit's own lighting: dashboard lights and cabin glow keep their colour and brightness.",
                "The game reads it only at launch; there is no way to reload it while playing.",
            ],
        );
        subhead(ui, "Elsewhere on this page");
        points(
            ui,
            role::SECONDARY,
            &[
                "Cockpit lights: the game has no setting for them, so the Cockpit lights tab dims them with Elite Nexus's own dimmer.",
                "Glare and exposure: how bright lights glare and how the picture is exposed, in the same file as these colours.",
                "Colours for single HUD elements: the game's setting can't do them. Elite Nexus's graphics hook can keep hostile red, friendly green and shield blue out of a theme (the switch under In the game), but can't yet give one element, such as the scanner, a colour of its own.",
            ],
        );
    });
}

// ---------------------------------------------------------------------------------------------
// Painting

fn rgb(c: nexus_hud::Rgb) -> Color32 {
    Color32::from_rgb((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)
}

fn colour(m: &HudMatrix, c: nexus_hud::Rgb) -> Color32 {
    rgb(m.apply_srgb(c))
}

fn dot(ui: &mut Ui, c: Color32, r: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(r * 2.0 + 2.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), r, c);
}

/// "standard → yours" for each standard colour, with what it's used for: a key under the preview, each entry a capsule
/// that wraps whole onto the next line.
fn swatches(ui: &mut Ui, m: &HudMatrix, protect: Option<&Protect>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S8, space::S8);
        for s in palette::ALL {
            let label = ui.painter().layout_no_wrap(s.name.to_string(), role::LABEL.font(), pal::TEXT);
            let size = vec2(10.0 + 14.0 + 18.0 + 14.0 + 8.0 + label.size().x + 12.0, 28.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, corner::ROUND, pal::FIELD);
            let y = rect.center().y;
            let x = rect.left() + 10.0;
            p.circle_filled(pos2(x + 7.0, y), 7.0, rgb(s.rgb));
            p.text(pos2(x + 14.0 + 9.0, y), Align2::CENTER_CENTER, icon::ARROW_RIGHT, role::LABEL.font(), pal::DIM);
            p.circle_filled(pos2(x + 14.0 + 18.0 + 7.0, y), 7.0, rgb(m.apply_srgb_protected(s.rgb, protect)));
            p.galley(pos2(x + 46.0 + 8.0, y - label.size().y / 2.0), label, pal::TEXT);
            resp.on_hover_text(s.used_for);
        }
    });
}

/// A cockpit view with the HUD drawn in the matrix's colours (only its orange while `protect` is on).
fn preview(ui: &mut Ui, m: &HudMatrix, protect: Option<&Protect>) {
    let w = ui.available_width();
    let h = (w * 0.56).clamp(240.0, 440.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_hud(&ui.painter_at(rect), rect, m, protect);
    }
}

fn paint_hud(p: &egui::Painter, r: Rect, m: &HudMatrix, protect: Option<&Protect>) {
    let c = |s: palette::Swatch, a: f32| rgb(m.apply_srgb_protected(s.rgb, protect)).gamma_multiply(a);
    let o = |a: f32| c(palette::ORANGE, a);
    let x = |f: f32| r.left() + f * r.width();
    let y = |f: f32| r.top() + f * r.height();
    let u = r.height() / 100.0;
    let font = |pt: f32| FontId::proportional(pt.max(size::CAPTION));

    // The world outside: the colour setting doesn't touch it.
    p.rect_filled(r, CornerRadius::same(12), Color32::from_rgb(4, 6, 10));
    let mut seed = 0x9e37_79b9_u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 10_000) as f32 / 10_000.0
    };
    for _ in 0..90 {
        let pos = pos2(x(rnd()), y(rnd() * 0.6));
        let a = 40 + (rnd() * 150.0) as u8;
        p.circle_filled(pos, 0.5 + rnd(), Color32::from_white_alpha(a));
    }
    // A planet's limb low on the right, unaffected by the HUD colours.
    p.circle_filled(pos2(x(0.86), y(0.05)), 13.0 * u, Color32::from_rgb(36, 58, 92));
    p.circle_filled(pos2(x(0.875), y(0.03)), 12.0 * u, Color32::from_rgb(4, 6, 10).gamma_multiply(0.75));
    // The dashboard the HUD sits on.
    let dash = vec![pos2(r.left(), y(0.66)), pos2(x(0.2), y(0.6)), pos2(x(0.8), y(0.6)), pos2(r.right(), y(0.66)), pos2(r.right(), r.bottom()), pos2(r.left(), r.bottom())];
    p.add(Shape::convex_polygon(dash, Color32::from_rgb(15, 16, 20), Stroke::NONE));
    p.line_segment([pos2(x(0.2), y(0.6)), pos2(x(0.8), y(0.6))], Stroke::new(1.0, Color32::from_rgb(34, 36, 42)));

    // Reticle.
    let ret = pos2(x(0.5), y(0.34));
    p.circle_stroke(ret, 6.0 * u, Stroke::new(1.3, o(0.9)));
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
        p.line_segment([ret + d * 4.0 * u, ret + d * 8.5 * u], Stroke::new(1.3, o(0.9)));
    }
    // A hostile target ahead, a friendly one to the left.
    bracket(p, pos2(x(0.63), y(0.2)), 3.2 * u, c(palette::RED, 1.0));
    p.text(pos2(x(0.63) + 4.5 * u, y(0.2)), Align2::LEFT_CENTER, "WANTED", font(2.6 * u), c(palette::RED, 1.0));
    bracket(p, pos2(x(0.36), y(0.27)), 2.6 * u, c(palette::GREEN, 1.0));

    // Navigation panel, top left.
    let panel = Rect::from_min_max(pos2(x(0.035), y(0.07)), pos2(x(0.3), y(0.47)));
    p.rect_filled(panel, CornerRadius::same(2), o(0.06));
    p.rect_stroke(panel, CornerRadius::same(2), Stroke::new(1.0, o(0.45)), egui::StrokeKind::Inside);
    let line_h = panel.height() / 5.5;
    p.text(panel.left_top() + vec2(1.5 * u, line_h * 0.55), Align2::LEFT_CENTER, "NAVIGATION", font(2.8 * u), o(1.0));
    // Short names: at small sizes the text stays at the 12 pt minimum while the panel shrinks.
    for (i, (name, ly)) in [("Deciat", "12.4"), ("Sol", "48.0"), ("Colonia", "22k")].iter().enumerate() {
        let row = Rect::from_min_size(pos2(panel.left() + 1.0 * u, panel.top() + line_h * (1.2 + i as f32)), vec2(panel.width() - 2.0 * u, line_h * 0.86));
        let (fill, text) = if i == 0 { (o(0.9), Color32::from_rgb(10, 8, 6)) } else { (Color32::TRANSPARENT, o(0.85)) };
        p.rect_filled(row, CornerRadius::same(1), fill);
        p.text(row.left_center() + vec2(1.0 * u, 0.0), Align2::LEFT_CENTER, *name, font(2.5 * u), text);
        p.text(row.right_center() - vec2(1.0 * u, 0.0), Align2::RIGHT_CENTER, format!("{ly} ly"), font(2.5 * u), text);
    }

    // Scanner.
    let sc = pos2(x(0.5), y(0.83));
    let rad = vec2(r.width() * 0.15, 9.5 * u);
    p.add(Shape::ellipse_filled(sc, rad, o(0.07)));
    p.add(Shape::ellipse_stroke(sc, rad, Stroke::new(1.4, o(0.85))));
    p.add(Shape::ellipse_stroke(sc, rad * 0.55, Stroke::new(1.0, o(0.4))));
    p.line_segment([sc - vec2(rad.x, 0.0), sc + vec2(rad.x, 0.0)], Stroke::new(1.0, o(0.3)));
    for s in [-1.0, 1.0] {
        p.line_segment([sc, sc + vec2(s * rad.x * 0.62, -rad.y * 0.78)], Stroke::new(1.0, o(0.35)));
    }
    let contacts = [(-0.5, -0.35, 5.0, palette::RED, true), (0.42, -0.5, -3.5, palette::GREEN, false), (0.62, 0.25, 3.0, palette::ORANGE, true), (-0.2, 0.45, 2.5, palette::BLUE, false), (0.1, -0.2, 6.0, palette::ORANGE, false)];
    for (dx, dy, hgt, s, square) in contacts {
        let base = sc + vec2(dx * rad.x, dy * rad.y);
        let top = base - vec2(0.0, hgt * u);
        let col = c(s, 1.0);
        p.line_segment([base, top], Stroke::new(1.0, col.gamma_multiply(0.7)));
        if square {
            p.rect_filled(Rect::from_center_size(top, Vec2::splat(1.6 * u)), 0.0, col);
        } else {
            p.add(Shape::convex_polygon(vec![top + vec2(0.0, -1.2 * u), top + vec2(1.1 * u, 0.9 * u), top + vec2(-1.1 * u, 0.9 * u)], col, Stroke::NONE));
        }
    }
    p.text(sc - vec2(0.0, rad.y + 3.2 * u), Align2::CENTER_BOTTOM, "MASS LOCKED", font(2.4 * u), o(0.9));

    // Your ship and its shields (left), the target and its shields (right).
    for (cx, s) in [(0.3, palette::ORANGE), (0.7, palette::RED)] {
        let at = pos2(x(cx), y(0.8));
        for (i, a) in [0.95, 0.65, 0.4].iter().enumerate() {
            let rr = (6.0 + 1.6 * i as f32) * u;
            arc(p, at, rr, Stroke::new(1.6, c(palette::BLUE, *a)));
        }
        let ship = vec![at + vec2(0.0, -4.0 * u), at + vec2(3.0 * u, 3.5 * u), at + vec2(0.0, 2.0 * u), at + vec2(-3.0 * u, 3.5 * u)];
        p.add(Shape::closed_line(ship, Stroke::new(1.3, c(s, 1.0))));
    }
    // Power distributor pips under your ship.
    for (col, n) in [2, 4, 3].iter().enumerate() {
        for k in 0..4 {
            let pip = Rect::from_center_size(pos2(x(0.3) + (col as f32 - 1.0) * 4.5 * u, y(0.95) - k as f32 * 1.7 * u), vec2(3.4 * u, 1.1 * u));
            p.rect_filled(pip, 0.0, if k < *n { o(0.9) } else { o(0.18) });
        }
    }
    // Target hull under the target.
    let hull = Rect::from_min_size(pos2(x(0.7) - 6.0 * u, y(0.93)), vec2(12.0 * u, 1.2 * u));
    p.rect_filled(hull, 0.0, o(0.18));
    p.rect_filled(Rect::from_min_size(hull.min, vec2(hull.width() * 0.62, hull.height())), 0.0, o(0.9));
    p.text(hull.center_top() - vec2(0.0, 0.6 * u), Align2::CENTER_BOTTOM, "62%", font(2.3 * u), o(0.9));

    // Throttle with its blue zone (left) and fuel / heat (right).
    let thr = Rect::from_min_max(pos2(x(0.15), y(0.66)), pos2(x(0.15) + 2.0 * u, y(0.95)));
    p.rect_stroke(thr, 0.0, Stroke::new(1.0, o(0.6)), egui::StrokeKind::Inside);
    let lvl = |f: f32| thr.bottom() - thr.height() * f;
    p.rect_filled(Rect::from_min_max(pos2(thr.left(), lvl(0.55)), thr.max), 0.0, o(0.8));
    p.rect_filled(Rect::from_min_max(pos2(thr.right() + 0.6 * u, lvl(0.6)), pos2(thr.right() + 1.6 * u, lvl(0.42))), 0.0, c(palette::BLUE, 1.0));
    for (i, f) in [0.8, 0.3].iter().enumerate() {
        let bar = Rect::from_min_max(pos2(x(0.84) + i as f32 * 3.0 * u, y(0.66)), pos2(x(0.84) + i as f32 * 3.0 * u + 1.6 * u, y(0.95)));
        p.rect_stroke(bar, 0.0, Stroke::new(1.0, o(0.5)), egui::StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(pos2(bar.left(), bar.bottom() - bar.height() * f), bar.max), 0.0, o(0.8));
    }
    // A highlighted line of text.
    p.text(pos2(x(0.5), y(0.06)), Align2::CENTER_TOP, "DOCKING GRANTED  ·  PAD 07", font(2.6 * u), c(palette::WHITE, 0.9));
}

/// Target brackets: four corners around `at`.
fn bracket(p: &egui::Painter, at: Pos2, half: f32, c: Color32) {
    let k = half * 0.45;
    let s = Stroke::new(1.4, c);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = at + vec2(sx * half, sy * half);
        p.line_segment([corner, corner - vec2(sx * k, 0.0)], s);
        p.line_segment([corner, corner - vec2(0.0, sy * k)], s);
    }
    p.circle_filled(at, half * 0.22, c);
}

/// The upper half-ring of a shield, as the ship display draws them.
fn arc(p: &egui::Painter, at: Pos2, r: f32, s: Stroke) {
    let pts: Vec<Pos2> = (0..=24).map(|i| {
        let a = std::f32::consts::PI * (1.1 + 0.8 * i as f32 / 24.0);
        at + vec2(a.cos() * r, a.sin() * r)
    }).collect();
    p.add(Shape::line(pts, s));
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_hud::dimmer::Dimmer;

    #[test]
    fn the_switch_saves_the_protection_and_keeps_the_dimmer() {
        let game = std::env::temp_dir().join(format!("nexus-app-protect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("EliteDangerous64.exe"), b"game").unwrap();
        let mut st = HudUi { installs: vec![GameInstall { folder: game.clone(), store: "custom", shader_mod: None }], ..Default::default() };
        // No hook yet: nothing to switch.
        st.read_hook();
        assert_eq!(st.hook, Some(Status::None));
        assert!(st.protection().is_none());

        let dimmer = Dimmer { on: true, strength: 0.15, reach: 8.0 };
        let fake = vec![("d3d11.dll", b"fake".to_vec()), ("d3dcompiler_47.dll", b"fake".to_vec())];
        dimmer::install(&game, &fake, &HookConfig { dimmer, ..HookConfig::default() }).unwrap();
        st.read_hook();
        assert!(st.protection().is_none());
        st.protect.on = true;
        st.protect.min_gr = 0.05;
        st.save_protect();
        assert!(st.protect_status.as_ref().is_some_and(|(ok, msg)| *ok && msg.contains("keeps hostile red")), "{:?}", st.protect_status);
        let want = Protect { on: true, min_gr: 0.05, ..Protect::default() };
        assert_eq!(dimmer::status(&game), Status::Installed { config: HookConfig { dimmer, protect: want, recording: false } });
        assert_eq!(st.protection(), Some(want));

        // Removed from the Cockpit lights tab: the protection can't run, whatever was saved.
        dimmer::uninstall(&game).unwrap();
        st.read_hook();
        assert!(st.protection().is_none());
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn screenshot_tabs_combine() {
        let st = HudUi::new(Some("empireblue,options"));
        assert!(st.tab == Tab::Colours && st.protect_options && st.start_preset.as_deref() == Some("empireblue"));
        assert!(HudUi::new(Some("cockpit")).tab == Tab::Cockpit);
        assert!(HudUi::new(None).start_preset.is_none());
        // Screenshot words are no theme's name.
        let st = HudUi::new(Some("matrix,share"));
        assert!(st.mode == Mode::Matrix && st.more && st.start_preset.is_none());
        let st = HudUi::new(Some("cockpit,install"));
        assert!(st.tab == Tab::Cockpit && st.start_preset.is_none());
    }

    #[test]
    fn screenshot_hue_goes_on_top_of_the_theme() {
        let mut st = HudUi::new(Some("mocha, hue:120"));
        assert_eq!((st.start_preset.as_deref(), st.start_hue), (Some("mocha"), Some(120.0)));
        // Starting from the theme resets the simple controls: the hue is set after it.
        st.start_as_asked();
        let mocha = presets::ALL.iter().find(|p| p.name == "Mocha").map(|p| p.matrix);
        assert_eq!((Some(st.base), st.adjust.hue), (mocha, 120.0));
        assert!(st.start_preset.is_none() && st.start_hue.is_none());
        // Without a theme, the hue goes on top of what the game's file holds.
        let mut alone = HudUi::new(Some("HUE:45.5"));
        alone.start_as_asked();
        assert_eq!((alone.base, alone.adjust.hue), (HudMatrix::IDENTITY, 45.5));
        // Out of range is brought into the slider's 0 to 360; a hue that isn't a number is no theme either.
        assert_eq!(HudUi::new(Some("hue:400")).start_hue, Some(360.0));
        assert_eq!(HudUi::new(Some("hue:-5")).start_hue, Some(0.0));
        let bad = HudUi::new(Some("hue:red,cockpit"));
        assert!(bad.start_hue.is_none() && bad.start_preset.is_none() && bad.tab == Tab::Cockpit);
    }
}
