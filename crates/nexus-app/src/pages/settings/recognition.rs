use super::{RichText, SettingsCtx, SettingsUi, Ui, Steps, pal, widgets};
use crate::theme::{display, size};
use crate::widgets::{group, section};
use crate::recognition::{VoiceCommand, download_mb};
use parking_lot::Mutex;
use std::{sync::Arc, time::Duration};

#[derive(Default)]
pub(super) struct CommandWindow {
    editor: Option<Arc<Mutex<CommandEditor>>>,
}

#[derive(Default)]
struct CommandEditor {
    commands: Vec<VoiceCommand>,
    search: String,
    enabled_only: bool,
    changed: bool,
    closed: bool,
    selected: Option<usize>,
    confirm_remove: Option<usize>,
    presets_added: Option<usize>,
    recording: Option<HotkeyRecording>,
    restore_hotkey_focus: Option<usize>,
}

struct HotkeyRecording {
    row: usize,
    keys: Vec<egui::Key>,
    side_button: Option<&'static str>,
    modifiers: egui::Modifiers,
}

impl HotkeyRecording {
    fn label(&self) -> String {
        [
            (self.modifiers.ctrl, "Ctrl"),
            (self.modifiers.alt, "Alt"),
            (self.modifiers.shift, "Shift"),
            (self.modifiers.mac_cmd, "Cmd"),
        ]
        .into_iter()
        .filter_map(|(active, name)| active.then_some(name))
        .chain(self.keys.iter().map(|key| key.name()))
        .chain(self.side_button)
        .collect::<Vec<_>>()
        .join(" + ")
    }
}

pub(super) fn show(ui: &mut Ui, cx: &mut SettingsCtx<'_>) {
    let service = cx.recognition;
    let status = service.status();
    let settings = &mut cx.settings.recognition;
    let mut pending_install = cx.ui.recognition_install;
    let show_install = pending_install;
    let mut pending_remove = cx.ui.recognition_remove;

    widgets::settings_card(ui, "Voice commands", |_| {}, |g| {
        if status.busy {
            g.content(|ui| {
                if let Some(progress) = status.progress {
                    super::package_progress(ui, progress);
                } else {
                    ui.label(&status.note);
                }
            });
        } else if status.installed {
            let mut enabled = settings.enabled;
            if g.switch(&mut enabled, "Listen for commands", "Vosk · English · Offline") {
                settings.enabled = enabled;
                service.configure(enabled, &settings.microphone);
                cx.changed = true;
            }
        } else {
            g.row(
                "Vosk English",
                &format!("{:.1} MB · Runs offline", download_mb()),
                |ui| {
                    if widgets::primary_button(ui, "Install Vosk").clicked() {
                        pending_install = true;
                    }
                },
            );
        }
        let count = settings.commands.iter().filter(|c| c.enabled).count();
        g.row(
            "Commands",
            &format!("{count} enabled of {}", settings.commands.len()),
            |ui| {
                if widgets::button(ui, "Edit commands…").clicked() {
                    let window = &mut cx.ui.command_window;
                    if window.editor.is_some() {
                        ui.ctx()
                            .send_viewport_cmd_to(command_viewport(), egui::ViewportCommand::Focus);
                    } else {
                        window.editor = Some(Arc::new(Mutex::new(CommandEditor {
                            commands: settings.commands.clone(),
                            ..Default::default()
                        })));
                        ui.ctx().request_repaint_of(command_viewport());
                    }
                }
            },
        );
        if status.installed && !status.busy {
            g.row("Microphone", "", |ui| {
                let selected = if settings.microphone.is_empty() {
                    "System default".into()
                } else {
                    settings.microphone.clone()
                };
                ui.add_enabled_ui(!status.busy, |ui| {
                    let changed = widgets::select(ui, "recognition_mic", &selected, ui.available_width().min(215.0), |ui| {
                            let mut changed = ui
                                .selectable_value(&mut settings.microphone, String::new(), "System default")
                                .changed();
                            for mic in &status.devices {
                                changed |= ui
                                    .selectable_value(&mut settings.microphone, mic.clone(), mic)
                                    .changed();
                            }
                            changed
                        }).unwrap_or(false);
                    if changed {
                        service.configure(settings.enabled, &settings.microphone);
                        cx.changed = true;
                    }
                });
            });
            let input_detail = if status.input_active {
                format!("Microphone active · {} Hz", status.sample_rate)
            } else if status.listening {
                "Waiting for audio from the microphone…".into()
            } else {
                "Microphone inactive".into()
            };
            g.row("Input level", &input_detail, |ui| {
                ui.add(egui::ProgressBar::new(status.level).desired_width(ui.available_width().min(150.0)));
            });
            if status.dropped_frames > 0 {
                g.content(|ui| {
                    ui.colored_label(
                        pal::WARN,
                        format!(
                            "Recognition could not keep up and lost {:.1} s of audio since the microphone opened.",
                            status.dropped_frames as f64 * 0.05
                        ),
                    );
                });
            }
            g.content(|ui| {
                if widgets::button(
                    ui,
                    if settings.enabled {
                        "Restart listening"
                    } else {
                        "Refresh microphones"
                    },
                )
                .on_hover_text("Refresh inputs and reload Vosk if listening is enabled.")
                .clicked()
                {
                    service.refresh();
                }
            });
            g.row("Vosk confidence", "Raise to reject uncertain matches.", |ui| {
                let mut threshold = u32::from(settings.vosk_min_confidence.clamp(50, 99));
                if widgets::whole_field(ui, &mut threshold, 50..=99, Steps::By(1.0), " %").changed() {
                    settings.vosk_min_confidence = threshold as u8;
                    cx.changed = true;
                }
            });
        }
        if !status.busy && (!status.note.is_empty() || !status.phrase.is_empty()) {
            g.content(|ui| {
                if !status.note.is_empty() {
                    ui.label(&status.note);
                }
                if !status.phrase.is_empty() {
                    widgets::footnote(ui, &format!("Last phrase heard: {}", status.phrase));
                }
            });
        }
        #[cfg(target_os = "linux")]
        if crate::overlay::platform::is_wayland_session() {
            let hk = service.hotkey_status();
            let detail = match settings.wayland_hotkey_backend {
                crate::recognition::WaylandHotkeyBackend::Auto => match hk.effective {
                    Some(b) => format!("Automatic · {}", b.short_label()),
                    None => "Automatic · no backend ready".into(),
                },
                crate::recognition::WaylandHotkeyBackend::Uinput => {
                    if hk.uinput_writable {
                        "/dev/uinput · enabled".into()
                    } else {
                        "/dev/uinput · permission needed".into()
                    }
                }
                crate::recognition::WaylandHotkeyBackend::RemoteDesktopPortal => match hk.portal_state {
                    crate::recognition::PortalState::Authorized => "XDG RemoteDesktop · enabled".into(),
                    crate::recognition::PortalState::SavedToken => "XDG RemoteDesktop · saved".into(),
                    crate::recognition::PortalState::Authorizing => "XDG RemoteDesktop · authorizing…".into(),
                    crate::recognition::PortalState::NotAuthorized => "XDG RemoteDesktop · approval needed".into(),
                    crate::recognition::PortalState::Unavailable => "XDG RemoteDesktop · unavailable".into(),
                    crate::recognition::PortalState::Error(_) => "XDG RemoteDesktop · error".into(),
                },
                crate::recognition::WaylandHotkeyBackend::XWaylandXTest => {
                    if hk.xtest_available {
                        "XWayland XTest · ready".into()
                    } else {
                        "XWayland XTest · unavailable".into()
                    }
                }
            };
            g.row("Wayland hotkeys", &detail, |ui| {
                if widgets::button(ui, "Advanced setup…").clicked() {
                    cx.ui.wayland_hotkeys_dialog = true;
                    service.recheck_hotkeys();
                }
            });
        }
        #[cfg(target_os = "linux")]
        g.content(|ui| {
            let note = if crate::overlay::platform::is_wayland_session() {
                "Microphone input needs parec. On Wayland, hotkeys fire only while the game is running and Elite Nexus is not focused."
            } else {
                "Microphone input needs parec. Hotkeys require X11 and libXtst."
            };
            widgets::footnote(ui, note);
        });
        if status.present && !status.busy {
            g.content(|ui| {
                if pending_remove {
                    ui.label("Remove Vosk and stop listening? Commands and hotkeys will be kept.");
                    ui.horizontal_wrapped(|ui| {
                        if widgets::button(ui, "Cancel").clicked() {
                            pending_remove = false;
                        }
                        if widgets::button(ui, "Remove Vosk").clicked() {
                            settings.enabled = false;
                            cx.changed = true;
                            service.remove();
                            pending_remove = false;
                        }
                    });
                } else if widgets::button(ui, "Uninstall Vosk").clicked() {
                    pending_remove = true;
                }
            });
        }
    });

    if show_install {
        let dialog = modal(ui.ctx(), "voice_recognition_install", "Install Vosk?", |ui| {
            ui.label(
                RichText::new(format!(
                    "Download {:.1} MB and enable the microphone for English commands. Audio stays on this computer.",
                    download_mb(),
                ))
                .color(pal::DIM),
            );
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let cancel = widgets::button(ui, "Cancel").clicked();
                let install = widgets::primary_button(ui, "Install and enable").clicked();
                (install, cancel)
            })
            .inner
        });
        let (install, cancel) = dialog.inner;
        if install {
            settings.enabled = true;
            service.install(&settings.microphone);
            pending_remove = false;
            cx.changed = true;
        }
        if install || cancel || dialog.should_close() {
            pending_install = false;
        }
    } else if pending_install {
        ui.ctx().request_repaint();
    }
    #[cfg(target_os = "linux")]
    if cx.ui.wayland_hotkeys_dialog {
        wayland_hotkeys_dialog(ui.ctx(), cx);
    }
    cx.ui.recognition_install = pending_install;
    cx.ui.recognition_remove = pending_remove;
    if status.listening {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

#[cfg(target_os = "linux")]
fn wayland_hotkeys_dialog(ctx: &egui::Context, cx: &mut SettingsCtx<'_>) {
    use crate::recognition::{PortalState, WaylandHotkeyBackend};
    const UDEV_RULE_CMD: &str = "echo 'KERNEL==\"uinput\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"' | sudo tee /etc/udev/rules.d/99-uinput.rules";
    const UDEV_RELOAD_CMD: &str = "sudo modprobe uinput && sudo udevadm control --reload-rules && sudo udevadm trigger /dev/uinput";

    let service = cx.recognition;
    let hk = service.hotkey_status();
    let settings = &mut cx.settings.recognition;
    let dialog = modal_sized(ctx, "wayland_hotkeys_setup", "Wayland hotkey setup", 480.0, |ui| {
        ui.label(
            RichText::new("Choose how voice commands send keystrokes on Wayland.")
                .color(pal::DIM),
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Backend").color(pal::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut picked = settings.wayland_hotkey_backend;
                let changed = widgets::select(ui, "wayland_hotkey_backend", picked.label(), 270.0, |ui| {
                    let mut c = false;
                    for candidate in [
                        WaylandHotkeyBackend::Auto,
                        WaylandHotkeyBackend::Uinput,
                        WaylandHotkeyBackend::RemoteDesktopPortal,
                        WaylandHotkeyBackend::XWaylandXTest,
                    ] {
                        c |= ui.selectable_value(&mut picked, candidate, candidate.label()).changed();
                    }
                    c
                })
                .unwrap_or(false);
                if changed && picked != settings.wayland_hotkey_backend {
                    settings.wayland_hotkey_backend = picked;
                    service.configure_hotkeys(picked, settings.portal_restore_token.clone());
                    cx.changed = true;
                }
            });
        });
        if settings.wayland_hotkey_backend == WaylandHotkeyBackend::Auto {
            ui.add_space(6.0);
            match hk.effective {
                Some(active) => {
                    ui.label(RichText::new(format!("Automatic selection: {}", active.short_label())).color(pal::DIM));
                }
                None => {
                    ui.colored_label(pal::WARN, "No Wayland hotkey backend is ready yet.");
                }
            }
        }

        ui.add_space(12.0);
        let inspect = match settings.wayland_hotkey_backend {
            WaylandHotkeyBackend::Auto => hk.effective.unwrap_or(WaylandHotkeyBackend::Uinput),
            other => other,
        };
        match inspect {
            WaylandHotkeyBackend::Uinput => {
                if hk.uinput_writable {
                    ui.colored_label(pal::GOOD, "Enabled — /dev/uinput is writable.");
                    ui.add_space(4.0);
                    ui.label(RichText::new("Works with every Wayland compositor and native Wayland Proton games without permission popups.").color(pal::DIM));
                } else {
                    ui.colored_label(pal::WARN, "/dev/uinput is not writable by your user.");
                    ui.add_space(6.0);
                    ui.label("To enable /dev/uinput without running as root:");
                    ui.add_space(4.0);
                    ui.label(RichText::new("1. Create a udev rule granting desktop-session write access:").color(pal::DIM));
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(UDEV_RULE_CMD).monospace().color(pal::TEXT)).wrap());
                        super::copy_button(ui, "uinput-rule", "Copy", UDEV_RULE_CMD);
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("2. Load uinput and apply the rule now (no logout needed):").color(pal::DIM));
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(RichText::new(UDEV_RELOAD_CMD).monospace().color(pal::TEXT)).wrap());
                        super::copy_button(ui, "uinput-reload", "Copy", UDEV_RELOAD_CMD);
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("3. Click Re-check below.").color(pal::DIM));
                }
            }
            WaylandHotkeyBackend::RemoteDesktopPortal => {
                match &hk.portal_state {
                    PortalState::Authorized => {
                        ui.colored_label(pal::GOOD, "Enabled — authorized via XDG RemoteDesktop portal.");
                    }
                    PortalState::SavedToken => {
                        ui.label(RichText::new("Saved portal permission found — restores automatically on the first hotkey.").color(pal::DIM));
                        ui.add_space(6.0);
                        if widgets::primary_button(ui, "Authorize now").clicked() {
                            service.authorize_portal();
                        }
                    }
                    PortalState::Authorizing => {
                        ui.label(RichText::new("Waiting for desktop approval…").color(pal::DIM));
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    PortalState::NotAuthorized => {
                        ui.label(RichText::new("Approve keyboard access before playing. Commands during approval are skipped.").color(pal::DIM));
                        ui.add_space(6.0);
                        if widgets::primary_button(ui, "Authorize now").clicked() {
                            service.authorize_portal();
                        }
                    }
                    PortalState::Unavailable => {
                        ui.colored_label(pal::WARN, "XDG RemoteDesktop portal (keyboard support) was not found on the session bus.");
                    }
                    PortalState::Error(msg) => {
                        ui.colored_label(pal::WARN, format!("Portal error: {msg}"));
                        ui.add_space(6.0);
                        if widgets::button(ui, "Try again").clicked() {
                            service.authorize_portal();
                        }
                    }
                }
            }
            WaylandHotkeyBackend::XWaylandXTest => {
                if hk.xtest_available {
                    ui.colored_label(pal::GOOD, "Available — XWayland ($DISPLAY) and libXtst found.");
                } else {
                    ui.colored_label(pal::WARN, "Unavailable — requires XWayland ($DISPLAY) and libXtst.");
                }
                ui.add_space(4.0);
                ui.label(RichText::new("On KDE Plasma or GNOME, XWayland may prompt to allow remote input or require enabling Legacy X11 App Support.").color(pal::DIM));
            }
            WaylandHotkeyBackend::Auto => {}
        }

        if let Some(err) = &hk.last_error {
            ui.add_space(8.0);
            ui.colored_label(pal::WARN, err);
        }

        ui.add_space(10.0);
        widgets::footnote(
            ui,
            "Note: Wayland cannot verify which other app window has focus, so hotkeys fire whenever the game is running and Elite Nexus is not focused. Pause listening when typing in other apps.",
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let recheck = widgets::button(ui, "Re-check").clicked();
            if recheck {
                service.recheck_hotkeys();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::button(ui, "Close").clicked()
            })
            .inner
        })
        .inner
    });
    if dialog.inner || dialog.should_close() {
        cx.ui.wayland_hotkeys_dialog = false;
    }
}

fn modal<T>(ctx: &egui::Context, id: &str, title: &str, content: impl FnOnce(&mut Ui) -> T) -> egui::ModalResponse<T> {
    modal_sized(ctx, id, title, 330.0, content)
}

fn modal_sized<T>(ctx: &egui::Context, id: &str, title: &str, width: f32, content: impl FnOnce(&mut Ui) -> T) -> egui::ModalResponse<T> {
    egui::Modal::new(egui::Id::new(id))
        .frame(
            egui::Frame::new()
                .fill(pal::SIDEBAR)
                .corner_radius(egui::CornerRadius::same(18))
                .inner_margin(egui::Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.label(RichText::new(title).font(display(size::TITLE3)).color(pal::TEXT));
            ui.add_space(4.0);
            content(ui)
        })
}

fn command_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("voice_commands")
}

pub fn voice_commands(ctx: &egui::Context, settings_ui: &mut SettingsUi, commands: &mut Vec<VoiceCommand>) -> bool {
    let window = &mut settings_ui.command_window;
    let Some(editor) = window.editor.clone() else {
        return false;
    };
    let (changed, closed) = {
        let mut state = editor.lock();
        let changed = std::mem::take(&mut state.changed);
        if changed {
            commands.clone_from(&state.commands);
        }
        (changed, state.closed)
    };
    if closed {
        window.editor = None;
        return changed;
    }

    // Paint and handle input independently, so mouse/scroll events don't redraw Settings.
    ctx.show_viewport_deferred(
        command_viewport(),
        egui::ViewportBuilder::default()
            .with_title("Voice commands")
            .with_inner_size([980.0, 700.0])
            .with_min_inner_size([740.0, 440.0]),
        move |ui, _| {
            let mut editor = editor.lock();
            if ui.input(|input| input.viewport().close_requested()) {
                editor.closed = true;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            let changed = egui::CentralPanel::default()
                .show(ui, |ui| {
                    if editor.recording.is_some() {
                        ui.add_enabled_ui(false, |ui| command_table(ui, &mut editor));
                        record_hotkey(ui, &mut editor)
                    } else {
                        command_table(ui, &mut editor)
                    }
                })
                .inner;
            if changed {
                editor.changed = true;
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
        },
    );
    changed
}

/// Render the deferred editor in the root viewport for off-screen layout checks.
pub fn commands_preview(ui: &mut Ui, commands: &[VoiceCommand]) {
    let mut editor = CommandEditor {
        commands: commands.to_vec(),
        selected: commands.iter().position(|c| c.game_binding.as_deref() == Some("Hyperspace")),
        ..Default::default()
    };
    command_table(ui, &mut editor);
}

fn command_table(ui: &mut Ui, window: &mut CommandEditor) -> bool {
    let mut changed = false;
    let commands = &mut window.commands;
    let remove = window.confirm_remove;
    let mut reveal = false;
    ui.horizontal_wrapped(|ui| {
        widgets::search_field(ui, &mut window.search, "Search commands, phrases or keys", 290.0);
        widgets::segmented(ui, &mut window.enabled_only, &[(false, "All"), (true, "Enabled")]);
        if widgets::primary_button(ui, "Add command").clicked() {
            window.selected = Some(commands.len());
            commands.push(VoiceCommand {
                phrases: vec![String::new()],
                ..Default::default()
            });
            reveal = true;
            changed = true;
        }
        if widgets::button(ui, "Restore missing presets")
            .on_hover_text("Add missing Elite commands, disabled. Keep existing edits.")
            .clicked()
        {
            let start = commands.len();
            let count = crate::recognition::presets::add_missing(commands);
            window.presets_added = Some(count);
            if count > 0 {
                window.selected = Some(start);
                reveal = true;
                changed = true;
            }
        }
        if let Some(count) = window.presets_added {
            ui.weak(if count == 0 {
                "All presets present".into()
            } else {
                format!("Added {count}")
            });
        }
    });
    if reveal {
        window.search.clear();
        window.enabled_only = false;
    }
    let query = window.search.trim().to_lowercase();
    let rows: Vec<_> = commands
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            (!window.enabled_only || c.enabled)
                && (query.is_empty()
                    || c.description.to_lowercase().contains(&query)
                    || c.hotkeys.to_lowercase().contains(&query)
                    || c.phrases.iter().any(|p| p.to_lowercase().contains(&query)))
        })
        .map(|(i, _)| i)
        .collect();
    if window.selected.is_none_or(|index| !rows.contains(&index)) {
        window.selected = rows.first().copied();
    }
    ui.add_space(8.0);
    ui.horizontal_top(|ui| {
        let left = (ui.available_width() * 0.36).clamp(265.0, 420.0);
        let height = ui.available_height();
        ui.allocate_ui_with_layout(egui::vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            section(ui, &format!("Commands · {}", rows.len()));
            egui::ScrollArea::vertical().id_salt("command_list").auto_shrink([false, false]).show(ui, |ui| {
                if rows.is_empty() { ui.label("No matching commands."); }
                for &index in &rows {
                    ui.push_id(index, |ui| {
                        let c = &mut commands[index];
                        let title = if c.description.trim().is_empty() {
                            c.phrases.iter().find(|p| !p.trim().is_empty()).map_or("New command", String::as_str)
                        } else { &c.description };
                        ui.horizontal(|ui| {
                            changed |= widgets::switch(ui, &mut c.enabled).changed();
                            let selected = window.selected == Some(index);
                            let label = if c.hotkeys.is_empty() { title.to_owned() } else { format!("{title}  ·  {}", c.hotkeys) };
                            let button = egui::Button::selectable(selected, &label).truncate();
                            let response = ui.add_sized([ui.available_width(), 30.0], button).on_hover_text(&label);
                            if response.clicked() { window.selected = Some(index); }
                            if reveal && selected { response.scroll_to_me(Some(egui::Align::Center)); }
                        });
                    });
                }
            });
        });
        ui.separator();
        ui.vertical(|ui| {
            let Some(index) = window.selected else {
                widgets::footnote(ui, "Choose a command or add a new one.");
                return;
            };
            let command = &mut commands[index];
            egui::ScrollArea::vertical().id_salt(("command_details", index)).auto_shrink([false, false]).show(ui, |ui| {
                ui.push_id(("command", index), |ui| {
                    section(ui, "Command");
                    group(ui, |g| {
                        g.content(|ui| {
                            changed |= ui.add(egui::TextEdit::singleline(&mut command.description).desired_width(f32::INFINITY).hint_text("Command name")).changed();
                        });
                        changed |= g.switch(&mut command.enabled, "Enabled", "");
                        g.row("Hotkey", command.game_binding.as_deref().unwrap_or("Optional"), |ui| {
                            let label = if command.hotkeys.is_empty() {
                                "Record…"
                            } else {
                                &command.hotkeys
                            };
                            let mut help = "Record a key or combination. Press Esc while focused to clear.".to_owned();
                            if let Some(binding) = &command.game_binding {
                                help.push_str(&format!("\nElite Dangerous binding: {binding}"));
                            }
                            let button = widgets::button(ui, label).on_hover_text(help);
                            if window.restore_hotkey_focus == Some(index) {
                                button.request_focus();
                                window.restore_hotkey_focus = None;
                            }
                            if window.recording.is_none()
                                && remove.is_none()
                                && (button.has_focus() || button.lost_focus())
                                && ui.input_mut(|input| {
                                    let fresh_escape = input.events.iter().any(|event| {
                                        matches!(
                                            event,
                                            egui::Event::Key {
                                                key: egui::Key::Escape,
                                                pressed: true,
                                                repeat: false,
                                                ..
                                            }
                                        )
                                    });
                                    fresh_escape && input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                                })
                            {
                                changed |= !command.hotkeys.is_empty();
                                command.hotkeys.clear();
                            } else if button.clicked() {
                                button.surrender_focus();
                                window.recording = Some(HotkeyRecording {
                                    row: index,
                                    keys: Vec::new(),
                                    side_button: None,
                                    modifiers: egui::Modifiers::NONE,
                                });
                                ui.ctx().request_repaint();
                            }
                        });
                        #[cfg(windows)]
                        {
                            g.row("Mouse or numpad", "Choose instead of recording. Keeps Ctrl, Alt and Shift.", |ui| {
                                widgets::select(ui, "special_input", "Choose input…", 164.0, |ui| {
                                    for &key in crate::recognition::SPECIAL_KEYS {
                                        if ui.selectable_label(command.hotkeys.ends_with(key), key).clicked() {
                                            let mut parts: Vec<_> = command.hotkeys.split(" + ")
                                                .filter(|s| matches!(*s, "Ctrl" | "Shift" | "Alt")).collect();
                                            parts.push(key);
                                            command.hotkeys = parts.join(" + ");
                                            changed = true;
                                            ui.close();
                                            break;
                                        }
                                    }
                                });
                            });
                            g.row("Hold (ms)", "55 ms for a normal press. Ends on the next shortcut or loss of game focus.", |ui| {
                                changed |= widgets::whole_field(ui, &mut command.hold_ms, 55..=5000, Steps::By(5.0), " ms").changed();
                            });
                        }
                    });
                    changed |= variants(ui, "What you say", &mut command.phrases, "phrase");
                    changed |= variants(ui, "Spoken replies", &mut command.replies, "reply");
                    widgets::footnote(ui, "Any phrase triggers the command. One reply is chosen at random. Leave replies empty for silence.");
                    ui.add_space(10.0);
                    if widgets::button(ui, "Remove command…").clicked() {
                        window.confirm_remove = Some(index);
                    }
                });
            });
        });
    });

    if let Some(index) = remove.filter(|&index| index < commands.len()) {
        let label = commands[index]
            .phrases
            .iter()
            .map(|phrase| phrase.trim())
            .find(|phrase| !phrase.is_empty())
            .unwrap_or_default();
        let label = if label.is_empty() { "this command" } else { label };
        let dialog = modal(ui.ctx(), "remove_voice_command", "Remove command?", |ui| {
            ui.label(format!("Remove {label:?} from the list?"));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let cancel = widgets::button(ui, "Cancel").clicked();
                let remove = widgets::primary_button(ui, "Remove command").clicked();
                (remove, cancel)
            })
            .inner
        });
        let (confirmed, cancel) = dialog.inner;
        if confirmed {
            commands.remove(index);
            window.selected = None;
            changed = true;
        }
        if confirmed || cancel || dialog.should_close() {
            window.confirm_remove = None;
        }
    } else if window.confirm_remove.is_some() {
        ui.ctx().request_repaint();
    }
    changed
}

fn record_hotkey(ui: &mut Ui, window: &mut CommandEditor) -> bool {
    let recording = window.recording.as_mut().expect("recording is active");
    let mut cancel = false;
    let mut finished = false;
    ui.input_mut(|input| {
        cancel = !input.focused;
        for event in &input.events {
            #[cfg(windows)]
            if !finished && let egui::Event::PointerButton { button, pressed: true, modifiers, .. } = event {
                recording.side_button = match button {
                    egui::PointerButton::Extra1 => Some("Mouse 4"),
                    egui::PointerButton::Extra2 => Some("Mouse 5"),
                    _ => None,
                };
                if recording.side_button.is_some() {
                    recording.modifiers = *modifiers;
                    finished = true;
                    break;
                }
            }
            let (key, pressed, repeat, modifiers) = match event {
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    modifiers,
                    ..
                } => (*key, *pressed, *repeat, *modifiers),
                egui::Event::Copy => (egui::Key::C, true, false, input.modifiers),
                egui::Event::Cut => (egui::Key::X, true, false, input.modifiers),
                egui::Event::Paste(_) => (egui::Key::V, true, false, input.modifiers),
                _ => continue,
            };
            if key == egui::Key::Escape && pressed {
                cancel = true;
                break;
            }
            if finished || repeat {
                continue;
            }
            if pressed && !recording.keys.contains(&key) {
                recording.keys.push(key);
                recording.modifiers = modifiers;
            } else if !pressed && recording.keys.contains(&key) {
                finished = true;
            } else if !pressed && modifiers.command && key == egui::Key::V && recording.keys.is_empty() {
                // The platform skips the press event when the clipboard is empty.
                recording.keys.push(key);
                recording.modifiers = modifiers;
                finished = true;
            }
        }
        if !finished && recording.keys.is_empty() {
            if input.modifiers.any() {
                recording.modifiers = input.modifiers;
            } else {
                finished = recording.modifiers.any();
            }
        }
        input.events.retain(|event| {
            !matches!(
                event,
                egui::Event::Key { .. }
                    | egui::Event::Copy
                    | egui::Event::Cut
                    | egui::Event::Paste(_)
                    | egui::Event::Text(_)
            )
        });
    });

    let dialog = modal(ui.ctx(), "record_voice_hotkey", "Recording", |ui| {
        ui.label("Press a key or hold a combination, then release. Esc cancels.");
        #[cfg(windows)]
        ui.label("Press Mouse 4 or 5 here. Use the selector for other mouse buttons and numpad keys.");
        ui.label(RichText::new(recording.label()).strong());
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let clear = widgets::button(ui, "Clear").clicked();
            let cancel = widgets::button(ui, "Cancel").clicked();
            (clear, cancel)
        })
        .inner
    });
    let (clear, cancelled_by_button) = dialog.inner;
    if !cancel && !clear && !cancelled_by_button && !finished && !dialog.should_close() {
        return false;
    }

    let row = recording.row;
    let mut changed = false;
    if !cancel
        && !cancelled_by_button
        && (clear || finished)
        && let Some(command) = window.commands.get_mut(row)
    {
        let binding = if clear { String::new() } else { recording.label() };
        changed = command.hotkeys != binding;
        command.hotkeys = binding;
    }
    window.recording = None;
    window.restore_hotkey_focus = Some(row);
    ui.ctx().request_repaint();
    changed
}

fn variants(ui: &mut Ui, title: &str, values: &mut Vec<String>, label: &str) -> bool {
    let mut changed = false;
    ui.push_id(label, |ui| {
        section(ui, title);
        let mut remove = None;
        for (i, value) in values.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 52.0).max(80.0);
                let edit = egui::TextEdit::singleline(value)
                    .id_salt(i)
                    .desired_width(width)
                    .hint_text(label);
                changed |= ui.add(edit).changed();
                if widgets::button(ui, "−")
                    .on_hover_text(format!("Remove {label}"))
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if let Some(index) = remove {
            values.remove(index);
            changed = true;
        }
        if widgets::button(ui, &format!("+ Add {label}")).clicked() {
            values.push(String::new());
            changed = true;
        }
    });
    changed
}
