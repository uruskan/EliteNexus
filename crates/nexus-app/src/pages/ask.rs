//! "Ask": the built-in assistant. A conversation column (the commander's questions in tinted bubbles at the right, the
//! assistant's answers at the left under its mark, the sources each answer used as quiet rows), the question box pinned
//! at the bottom. Setup is a form card: a single pasted key, with other providers and the model under a disclosure.

use crate::assistant::AssistantService;
use crate::secrets;
use crate::settings::AiSettings;
use crate::theme::{corner, pal, role, space};
use crate::widgets::{self, Tone};
use egui::text::LayoutJob;
use egui::{Align, Align2, FontId, Frame, Label, Layout, Margin, ScrollArea, Sense, Stroke, TextEdit, TextFormat, Ui, Vec2};
use egui_phosphor::regular as icon;
use nexus_ai::{ImageAttachment, ProviderKind};

const MAX_IMAGES: usize = 4;
const MAX_IMAGE_FILE_BYTES: u64 = 25 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 1920;

#[derive(Default)]
pub struct AskUi {
    pub input: String,
    key_input: String,
    show_setup: bool,
    show_other: bool,
    /// Screenshot runs (`--demo`): show the conversation without a configured provider.
    pub preview: bool,
    /// What Ask can see and do, open.
    show_tools: bool,
    /// The Address as it was when its edit began; `None` while it isn't being edited.
    address_before: Option<String>,
    /// Images queued to send with the next question (up to [`MAX_IMAGES`]).
    pending_images: Vec<ImageAttachment>,
    /// Error from attaching an unreadable or unsupported image.
    image_error: Option<String>,
    /// Background file-picker results (`rfd::FileDialog`).
    pick_rx: Option<crossbeam_channel::Receiver<Vec<std::path::PathBuf>>>,
}

impl AskUi {
    /// `preview`: show the conversation without a configured provider (screenshot runs); `show_tools`: open what Ask can
    /// see and do (screenshot runs, `--tab tools`).
    pub fn new(preview: bool, show_tools: bool) -> Self {
        AskUi { preview, show_tools, ..Default::default() }
    }
}

pub enum AskAction {
    None,
    Ask(String, Vec<ImageAttachment>),
    SettingsChanged,
}

const SUGGESTIONS: &[&str] = &[
    "Where can I make the most money in the next hour?",
    "Where should I sell my cargo?",
    "What's the best deal near me right now?",
    "Plan an exobiology trip near me worth a billion credits",
    "Where's the nearest raw material trader for my ship?",
];

/// Readable column width for the conversation.
const COLUMN: f32 = 820.0;
/// The question box's height, and the room it keeps under the conversation.
const INPUT_H: f32 = 52.0;
/// The assistant's mark, leading each answer.
const AVATAR: f32 = 30.0;

pub fn show(ui: &mut Ui, svc: &mut AssistantService, st: &mut AskUi, ai: &mut AiSettings) -> AskAction {
    if (!ai.is_ready() && !st.preview) || st.show_setup {
        return setup(ui, st, ai);
    }
    chat(ui, svc, st)
}

fn short_name(k: ProviderKind) -> &'static str {
    match k {
        ProviderKind::Gemini => "Gemini",
        ProviderKind::Claude => "Claude",
        ProviderKind::Local => "local",
        ProviderKind::Custom => "API",
    }
}

/// A centred column of at most `width`.
fn centered<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width().min(width);
    let side = ((ui.available_width() - w) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(w);
            add(ui)
        })
        .inner
    })
    .inner
}

/// The assistant's mark: its sparkle on a round `CARD_HI` tile.
fn mark(ui: &mut Ui, side: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    ui.painter().circle_filled(rect.center(), side / 2.0, pal::CARD_HI);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon::SPARKLE, FontId::proportional(side * 0.5), pal::TEXT);
}

/// The head of a view: the mark, a heading and a line under it, centred.
fn hero(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        mark(ui, 56.0);
        ui.add_space(space::S12);
        ui.label(role::HEADING.text(title));
        ui.add_space(space::S4);
        ui.add(Label::new(role::BODY.with_color(pal::DIM).text(subtitle)).wrap());
    });
}

fn setup(ui: &mut Ui, st: &mut AskUi, ai: &mut AiSettings) -> AskAction {
    let mut action = AskAction::None;
    ScrollArea::vertical().id_salt("ask-setup").auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(space::S32);
        centered(ui, 560.0, |ui| {
            hero(ui, "Ask Elite Nexus", "An AI co-pilot that knows your ship, cargo, journal and the live galaxy market. Ask things like “Where can I make the most money in the next hour?”");
            ui.add_space(space::S24);
            let kind = ai.provider;
            let address = ai.address();
            // A local model's address may be another machine: then questions leave this computer.
            let here = nexus_ai::is_loopback(&address);
            let title = match (kind.needs_key(), here) {
                (true, _) => "Connect once",
                (false, true) => "Connect to a model on this computer",
                (false, false) => "Connect to your model",
            };
            widgets::card_with(ui, "", |_| {}, |ui| {
                ui.label(role::PANEL_TITLE.text(title));
                ui.add_space(space::S12);
                if kind.needs_key() {
                    ui.spacing_mut().item_spacing.y = space::S12;
                    if let Some(url) = kind.key_url() {
                        step(ui, "1", |ui| {
                            if widgets::link(ui, &format!("Get a free {} key {}", short_name(kind), icon::ARROW_SQUARE_OUT)).on_hover_text(url).clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                            }
                        });
                    }
                    step(ui, if kind.key_url().is_some() { "2" } else { "1" }, |ui| {
                        ui.label(role::BODY.text("Paste it here"));
                    });
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        let w = (ui.available_width() - 104.0).max(160.0);
                        let field = widgets::text_edit_field(ui, TextEdit::singleline(&mut st.key_input).id(egui::Id::new("ask-key")).password(true), "API key", w);
                        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (widgets::action_tall(ui, "Connect", widgets::Action::Primary).clicked() || enter) && !st.key_input.trim().is_empty() {
                            ai.api_key = secrets::seal(st.key_input.trim());
                            st.key_input.clear();
                            st.show_setup = false;
                            action = AskAction::SettingsChanged;
                        }
                    });
                    if !ai.api_key.is_empty() {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S12;
                            widgets::status_dot(ui, pal::GOOD, &format!("A key is saved, {}", secrets::KEPT));
                            if widgets::ghost_button(ui, "Remove").clicked() {
                                ai.api_key.clear();
                                action = AskAction::SettingsChanged;
                            }
                        });
                    }
                } else {
                    let how = if here {
                        "Uses a model running on this computer: start Ollama or LM Studio with a model that supports tools."
                    } else {
                        "Uses the model at the address under Other providers and model: start Ollama or LM Studio there with a model that supports tools."
                    };
                    ui.add(Label::new(role::BODY.with_color(pal::DIM).text(how)).wrap());
                    ui.add_space(space::S12);
                    if widgets::primary_button(ui, "Connect").clicked() {
                        st.show_setup = false;
                        action = AskAction::SettingsChanged;
                    }
                }
                ui.add_space(space::S4);
                let kept = format!("Your key stays {}.", secrets::KEPT);
                let note = match kind {
                    ProviderKind::Gemini => format!("{kept} On Google's free tier, questions may be used to improve Google's models; paid use is not."),
                    ProviderKind::Claude => format!("{kept} Claude Haiku costs about a tenth of a cent per question."),
                    ProviderKind::Local if here => "Nothing leaves this computer.".to_string(),
                    ProviderKind::Local => format!("Your questions and the game data they need go to {address}."),
                    ProviderKind::Custom => kept,
                };
                widgets::footnote(ui, &note);
            });
            ui.add_space(space::S12);
            // Hidden depth: other providers, model, address.
            if widgets::disclosure(ui, &mut st.show_other, "Other providers and model") {
                widgets::card(ui, "", |ui| {
                    ui.spacing_mut().item_spacing.y = space::S16;
                    let w = ui.available_width();
                    widgets::labelled(ui, "Provider", |ui| {
                        widgets::select(ui, "ai-provider", ai.provider.label(), w - 2.0 * space::S12 - 20.0, |ui| {
                            for k in ProviderKind::ALL {
                                // The key, address and model belong to the provider they were set for.
                                if ui.selectable_label(ai.provider == k, k.label()).clicked() && ai.set_provider(k) {
                                    st.key_input.clear();
                                    st.address_before = None;
                                    action = AskAction::SettingsChanged;
                                }
                            }
                        });
                    });
                    let auto = ai.provider.preferred_models().first().map(|m| format!("Automatic ({m})")).unwrap_or_else(|| "Automatic".into());
                    widgets::labelled(ui, "Model", |ui| {
                        if widgets::text_field(ui, &mut ai.model, &auto, w).changed() {
                            action = AskAction::SettingsChanged;
                        }
                    });
                    if ai.provider.takes_address() {
                        let hint = match ai.provider.default_base_url() {
                            "" => "https://…/v1/",
                            u => u,
                        };
                        widgets::labelled(ui, "Address", |ui| {
                            let before = ai.base_url.clone();
                            let field = widgets::text_field(ui, &mut ai.base_url, hint, w);
                            if field.changed() {
                                // Against the address the edit began from: a key saved for another host is removed,
                                // and one pasted before any address was set stays while the address is typed.
                                let from = st.address_before.get_or_insert(before);
                                ai.address_edited(from);
                                action = AskAction::SettingsChanged;
                            }
                            if !field.has_focus() {
                                st.address_before = None;
                            }
                        });
                    }
                });
            }
            if ai.is_ready() && st.show_setup {
                ui.add_space(space::S12);
                if widgets::button(ui, "Done").clicked() {
                    st.show_setup = false;
                }
            }
        });
    });
    action
}

/// A numbered step of a setup: its number on a small round tile, then what to do.
fn step(ui: &mut Ui, n: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 12.0, pal::CARD_HI);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, n, role::SECONDARY.semibold().font(), pal::TEXT);
        add(ui);
    });
}

fn load_image_file(path: &std::path::Path) -> Result<ImageAttachment, String> {
    use base64::Engine as _;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("image").to_string();
    let meta = std::fs::metadata(path).map_err(|e| format!("Could not read {name}: {e}"))?;
    if meta.len() > MAX_IMAGE_FILE_BYTES {
        return Err(format!("{name} is too large (over 25 MB)."));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {name}: {e}"))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("{name} is not a supported image: {e}"))?;
    let resized = if img.width() > MAX_IMAGE_DIM || img.height() > MAX_IMAGE_DIM {
        img.resize(MAX_IMAGE_DIM, MAX_IMAGE_DIM, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    let (media_type, encode_res) = if resized.color().has_alpha() {
        ("image/png", resized.write_to(&mut buf, image::ImageFormat::Png))
    } else {
        ("image/jpeg", resized.write_to(&mut buf, image::ImageFormat::Jpeg))
    };
    encode_res.map_err(|e| format!("Could not encode {name}: {e}"))?;
    let data_base64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(ImageAttachment { name, media_type: media_type.to_string(), data_base64 })
}

fn attach_paths(st: &mut AskUi, paths: Vec<std::path::PathBuf>) {
    st.image_error = None;
    for path in paths {
        if st.pending_images.len() >= MAX_IMAGES {
            st.image_error = Some(format!("You can attach up to {MAX_IMAGES} images per question."));
            break;
        }
        match load_image_file(&path) {
            Ok(img) => st.pending_images.push(img),
            Err(e) => st.image_error = Some(e),
        }
    }
}

fn chat(ui: &mut Ui, svc: &mut AssistantService, st: &mut AskUi) -> AskAction {
    let mut action = AskAction::None;
    // Poll background file picker results.
    if let Some(rx) = &st.pick_rx
        && let Ok(paths) = rx.try_recv()
    {
        st.pick_rx = None;
        attach_paths(st, paths);
    }
    // Accept images dragged and dropped onto the Ask page.
    let dropped: Vec<std::path::PathBuf> = ui.ctx().input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp"))
            })
            .collect()
    });
    if !dropped.is_empty() {
        attach_paths(st, dropped);
    }
    // Toolbar: the model in use, a new conversation, settings.
    centered(ui, COLUMN, |ui| {
        ui.horizontal(|ui| {
            if let Some(m) = &svc.model {
                ui.label(role::SECONDARY.text("Model"));
                widgets::badge_mono(ui, m);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, icon::GEAR_SIX, "Assistant settings").clicked() {
                    st.show_setup = true;
                }
                if widgets::icon_button(ui, icon::LIST_CHECKS, "What Ask can see and do").clicked() {
                    st.show_tools = !st.show_tools;
                }
                if !svc.exchanges.is_empty() && widgets::icon_button(ui, icon::NOTE_PENCIL, "New conversation").clicked() {
                    svc.clear();
                }
            });
        });
    });
    // What Ask can see and do: under the toolbar, scrolling on its own, so a long conversation doesn't hide it.
    if st.show_tools {
        ui.add_space(space::S8);
        ScrollArea::vertical().id_salt("ask-tools").max_height(ui.available_height() * 0.6).auto_shrink([false, true]).show(ui, |ui| {
            centered(ui, COLUMN, |ui| {
                if capabilities(ui) {
                    st.show_tools = false;
                }
            });
        });
    }
    ui.add_space(space::S8);
    let extra_h = if st.pending_images.is_empty() { 0.0 } else { 34.0 } + if st.image_error.is_some() { 26.0 } else { 0.0 };
    ScrollArea::vertical()
        .id_salt("ask-chat")
        // The question box, any attachment bar, the space above it and the item spacing stay clear.
        .max_height((ui.available_height() - INPUT_H - extra_h - space::S12 - 2.0 * ui.spacing().item_spacing.y).max(120.0))
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            centered(ui, COLUMN, |ui| {
                if svc.exchanges.is_empty() {
                    ui.add_space(space::S32);
                    hero(ui, "What do you want to do, Commander?", "I can see your ship, cargo and journal, the live market and Spansh's route planners. Drop or attach a screenshot to ask about it too.");
                    ui.add_space(space::S24);
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = space::S8;
                        for s in SUGGESTIONS {
                            if widgets::chip(ui, s).clicked() {
                                action = AskAction::Ask((*s).to_string(), Vec::new());
                            }
                        }
                        if !st.show_tools {
                            ui.add_space(space::S8);
                            if widgets::link(ui, &format!("{} What I can see and do", icon::LIST_CHECKS)).clicked() {
                                st.show_tools = true;
                            }
                        }
                    });
                }
                let width = ui.available_width();
                for ex in &svc.exchanges {
                    ui.add_space(space::S16);
                    if !ex.images.is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = space::S8;
                            for name in &ex.images {
                                widgets::badge(ui, &format!("{} {name}", icon::IMAGE), pal::CYAN);
                            }
                        });
                        ui.add_space(space::S4);
                    }
                    question_bubble(ui, &ex.question, width);
                    ui.add_space(space::S16);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S12;
                        mark(ui, AVATAR);
                        ui.vertical(|ui| {
                            ui.set_width(width - AVATAR - space::S12);
                            match &ex.answer {
                                None if ex.stopped => {
                                    ui.add_space(5.0);
                                    widgets::status_dot(ui, pal::GRAY, "Stopped");
                                }
                                None => {
                                    ui.horizontal(|ui| {
                                        typing(ui);
                                        ui.label(role::BODY.with_color(pal::DIM).text(svc.status.clone().unwrap_or_else(|| "Thinking…".into())));
                                    });
                                }
                                Some(Ok(text)) => {
                                    ui.add_space(5.0);
                                    if !ex.tools.is_empty() {
                                        sources(ui, ex);
                                        ui.add_space(space::S8);
                                    }
                                    markdown(ui, text);
                                }
                                Some(Err(e)) => {
                                    widgets::callout(ui, Tone::Danger, e, "", "");
                                }
                            }
                        });
                    });
                }
                ui.add_space(space::S12);
            });
        });
    ui.add_space(space::S12);
    centered(ui, COLUMN, |ui| {
        if let Some(err) = &st.image_error {
            ui.label(role::SECONDARY.with_color(pal::WARN).text(err));
            ui.add_space(space::S4);
        }
        if !st.pending_images.is_empty() {
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(space::S8, space::S4);
                for (i, img) in st.pending_images.iter().enumerate() {
                    if widgets::badge(ui, &format!("{} {}  {}", icon::IMAGE, img.name, icon::X), pal::CYAN)
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Remove attached image")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                }
            });
            if let Some(i) = remove {
                st.pending_images.remove(i);
            }
            ui.add_space(space::S4);
        }
        Frame::new()
            .fill(pal::CARD)
            .stroke(Stroke::new(1.0, pal::CARD_HI))
            .corner_radius(corner::CARD)
            .inner_margin(Margin { left: 10, right: 8, top: 8, bottom: 8 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let attach = widgets::icon_button(ui, icon::IMAGE, "Attach a screenshot (PNG, JPG, WebP, BMP) — or drag and drop onto Ask");
                    if attach.clicked() && st.pick_rx.is_none() && st.pending_images.len() < MAX_IMAGES {
                        let (tx, rx) = crossbeam_channel::bounded(1);
                        let ctx = ui.ctx().clone();
                        st.pick_rx = Some(rx);
                        let _ = std::thread::Builder::new().name("ask-image-picker".into()).spawn(move || {
                            let picked = rfd::FileDialog::new()
                                .set_title("Attach screenshots for Ask")
                                .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp"])
                                .pick_files()
                                .unwrap_or_default();
                            let _ = tx.send(picked);
                            ctx.request_repaint();
                        });
                    }
                    let w = (ui.available_width() - 44.0).max(120.0);
                    let field = ui.add_sized(
                        [w, 36.0],
                        TextEdit::singleline(&mut st.input).frame(Frame::NONE).hint_text(role::BODY.with_color(pal::DIM).text("Ask anything (or drop a screenshot)")).font(role::BODY.font()).text_color(pal::TEXT).vertical_align(Align::Center),
                    );
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let busy = svc.busy();
                    let ready = !busy && (!st.input.trim().is_empty() || !st.pending_images.is_empty());
                    // Send, or Stop while the assistant works.
                    let (rect, send) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                    let (fill, glyph, col) = match (busy, ready) {
                        (true, _) => (pal::ACCENT, icon::STOP, pal::ON_ACCENT),
                        (false, true) => (pal::ACCENT, icon::ARROW_UP, pal::ON_ACCENT),
                        (false, false) => (pal::CARD_HI, icon::ARROW_UP, pal::DIM),
                    };
                    let fill = if send.hovered() && fill == pal::ACCENT { pal::ACCENT_SOFT } else { fill };
                    ui.painter().circle_filled(rect.center(), 18.0, fill);
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(18.0), col);
                    if busy {
                        if send.on_hover_text("Stop").clicked() {
                            svc.stop();
                        }
                    } else if (enter || send.on_hover_text("Send").clicked()) && ready {
                        let imgs = std::mem::take(&mut st.pending_images);
                        st.image_error = None;
                        action = AskAction::Ask(std::mem::take(&mut st.input), imgs);
                        field.request_focus();
                    }
                });
            });
    });
    action
}

/// The sources an answer used, one quiet row each in the order first used (two tools can share one: "Spansh"); a hover
/// says what the answer cost in tokens.
fn sources(ui: &mut Ui, ex: &crate::assistant::Exchange) {
    let mut nouns: Vec<&str> = Vec::new();
    for n in ex.tools.iter().map(|t| crate::ai_tools::noun(t)) {
        if !nouns.contains(&n) {
            nouns.push(n);
        }
    }
    let tokens = format!("{} input tokens ({} cached), {} output tokens", ex.usage.input_tokens, ex.usage.cached_tokens, ex.usage.output_tokens);
    let r = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        // Rows as tall as their text, not a control's height.
        ui.spacing_mut().interact_size.y = 0.0;
        for n in nouns {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.label(role::LABEL.text(icon::CHECK_CIRCLE));
                ui.label(role::SECONDARY.text(n));
            });
        }
    });
    r.response.on_hover_text(tokens);
}

/// The first sentence of a tool's description: what it is, without the details the model gets. "e.g." and "i.e." don't
/// end one.
fn first_sentence(text: &str) -> &str {
    let mut from = 0;
    while let Some(i) = text[from..].find(". ").map(|i| i + from) {
        if !(text[..i].ends_with("e.g") || text[..i].ends_with("i.e")) {
            return &text[..=i];
        }
        from = i + 2;
    }
    text
}

/// Which tools a group of the list shows.
type Pick = fn(&crate::ai_tools::Tool) -> bool;

/// "your fleet" for "Your fleet", inside a sentence.
fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// What Ask can see and do, from the tool registry (`ai_tools::TOOLS`), so it is always the list the model gets: what
/// it reads, what it asks online services, what it changes, and what AI agents may read besides. True when closed.
fn capabilities(ui: &mut Ui) -> bool {
    use crate::ai_tools::{Caller, TOOLS, Tool};
    let groups: [(&str, Pick, &str); 3] = [
        ("Reads your game and Elite Nexus' own database", |t| t.read_only && !t.online, "A system the galaxy database doesn't know is looked up on Spansh."),
        ("Asks Spansh and EDGalaxyData", |t| t.read_only && t.online, ""),
        ("Changes something in Elite Nexus", |t| !t.read_only, ""),
    ];
    let mut closed = false;
    widgets::panel(
        ui,
        "What I can see and do",
        "Every answer comes from these tools, and the rows above it name the ones it used. Hover over one for what the model is told about it.",
        |ui| closed = widgets::icon_button(ui, icon::X, "Close").clicked(),
        |ui| {
            let cols = if ui.available_width() > 620.0 { 2 } else { 1 };
            for (heading, pick, note) in groups {
                let tools: Vec<&Tool> = TOOLS.iter().filter(|t| t.offered_to(Caller::Ask) && pick(t)).collect();
                if tools.is_empty() {
                    continue;
                }
                widgets::divider(ui);
                ui.label(role::CARD_TITLE.text(heading));
                ui.columns(cols, |c| {
                    for (i, t) in tools.iter().enumerate() {
                        // Plain top-down: the columns' own layout would justify the text.
                        c[i % cols].vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add_space(space::S8);
                            ui.label(role::BODY.text(t.title)).on_hover_text(t.description);
                            ui.add(Label::new(role::SECONDARY.text(first_sentence(t.description))).wrap());
                        });
                    }
                });
                if !note.is_empty() {
                    ui.add_space(space::S8);
                    widgets::footnote(ui, note);
                }
            }
            let agents: Vec<String> = TOOLS.iter().filter(|t| t.offered_to(Caller::Mcp) && !t.offered_to(Caller::Ask)).map(|t| lower_first(t.title)).collect();
            if !agents.is_empty() {
                widgets::divider(ui);
                widgets::footnote(ui, &format!("AI agents (Settings › AI agents) may also read {}. They can't change anything.", agents.join(", ")));
            }
        },
    );
    closed
}

/// The commander's question: a bubble in the accent's tint on the right ("you"), wrapping at 75 % of the column.
fn question_bubble(ui: &mut Ui, text: &str, width: f32) {
    let max_w = (width * 0.75).max(220.0);
    let pad = Vec2::new(16.0, 11.0);
    let galley = ui.painter().layout(text.to_owned(), role::BODY.font(), pal::TEXT, max_w - 2.0 * pad.x);
    let size = galley.size() + 2.0 * pad;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_filled(rect, corner::CARD, pal::ACCENT_BG);
        ui.painter().galley(rect.min + pad, galley, pal::TEXT);
    });
}

/// Three pulsing dots while the assistant works, as in Messages.
fn typing(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 24.0), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    for i in 0..3 {
        let phase = (t * 4.0 - i as f32 * 0.7).sin() * 0.5 + 0.5;
        let c = egui::pos2(rect.left() + 10.0 + i as f32 * 12.0, rect.center().y);
        ui.painter().circle_filled(c, 3.5, pal::DIM.gamma_multiply(0.35 + 0.65 * phase));
    }
    ui.ctx().request_repaint();
}

/// Simple Markdown: headings, bullet and numbered lists (hanging indent), **bold**.
fn markdown(ui: &mut Ui, text: &str) {
    for line in text.lines() {
        let t = line.trim_end();
        if t.trim().is_empty() {
            ui.add_space(6.0);
            continue;
        }
        let trimmed = t.trim_start();
        let level = ((t.len() - trimmed.len()) / 2).min(3) as f32;
        let (heading, body, marker) = if let Some(h) = trimmed.strip_prefix("### ").or_else(|| trimmed.strip_prefix("## ")).or_else(|| trimmed.strip_prefix("# ")) {
            (true, h, None)
        } else if let Some(b) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")).or_else(|| trimmed.strip_prefix("• ")) {
            (false, b, Some("•".to_string()))
        } else if let Some((n, rest)) = trimmed.split_once(". ").filter(|(n, _)| !n.is_empty() && n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit())) {
            (false, rest, Some(format!("{n}.")))
        } else {
            (false, trimmed, None)
        };
        let (plain, bold) = if heading { (role::PANEL_TITLE, role::PANEL_TITLE) } else { (role::BODY, role::BODY.semibold()) };
        // A little more air between lines than a label's, for reading.
        let line_h = plain.line + 2.0;
        let format = |r: crate::theme::Role| TextFormat { line_height: Some(line_h), ..r.format() };
        let mut job = LayoutJob::default();
        for (i, part) in body.split("**").enumerate() {
            if !part.is_empty() {
                // Single *emphasis* markers are dropped rather than shown.
                let part = part.replace('*', "");
                job.append(&part, 0.0, if i % 2 == 1 { format(bold) } else { format(plain) });
            }
        }
        if heading {
            ui.add_space(4.0);
        }
        match marker {
            Some(m) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(level * 16.0 + 2.0);
                    ui.add_sized([18.0, line_h], Label::new(role::BODY.with_color(pal::DIM).text(m)));
                    ui.add(Label::new(job).wrap());
                });
            }
            None => {
                ui.add(Label::new(job).wrap());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;

    #[test]
    fn load_image_file_supports_opaque_bmp_png_jpeg_and_alpha_png() {
        let dir = std::env::temp_dir().join(format!("nexus-ask-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        let rgb = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 24, image::Rgb([255, 159, 10])));
        let rgba = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(32, 24, image::Rgba([48, 209, 88, 200])));

        for (filename, fmt) in [
            ("screenshot.bmp", image::ImageFormat::Bmp),
            ("opaque.png", image::ImageFormat::Png),
            ("photo.jpg", image::ImageFormat::Jpeg),
        ] {
            let path = dir.join(filename);
            rgb.save_with_format(&path, fmt).expect("save opaque");
            let att = load_image_file(&path).unwrap_or_else(|e| panic!("{filename} failed: {e}"));
            assert_eq!(att.media_type, "image/jpeg", "{filename}");
            let raw = base64::engine::general_purpose::STANDARD.decode(&att.data_base64).expect("base64");
            let decoded = image::load_from_memory(&raw).expect("decode jpeg");
            assert_eq!((decoded.width(), decoded.height()), (32, 24));
        }

        let alpha_path = dir.join("overlay.png");
        rgba.save_with_format(&alpha_path, image::ImageFormat::Png).expect("save alpha");
        let att = load_image_file(&alpha_path).expect("load alpha png");
        assert_eq!(att.media_type, "image/png");
        let raw = base64::engine::general_purpose::STANDARD.decode(&att.data_base64).expect("base64");
        let decoded = image::load_from_memory(&raw).expect("decode png");
        assert_eq!((decoded.width(), decoded.height()), (32, 24));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
