//! Linux Wayland fallback when the compositor lacks `zwlr_layer_shell_v1` (e.g. GNOME): the main window stays a
//! native Wayland client while the overlay island runs in a small XWayland child process (`--overlay-x11`).

use super::draw::{self, Anim, Look};
use super::{IslandView, Moment, Size};
use crossbeam_channel::{Receiver, Sender};
use egui::{Pos2, Vec2, ViewportBuilder, ViewportCommand, WindowLevel, X11WindowType};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TITLE: &str = "Elite Nexus overlay";

/// State sent from the main process to the XWayland overlay worker as one JSON line over `stdin`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub view: IslandView,
    pub look: Look,
    pub pos: Option<[f32; 2]>,
    pub size: [f32; 2],
    pub in_front: bool,
}

/// Events sent from the XWayland overlay worker back to the main process as one JSON line over `stdout`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Clicked(Option<Moment>),
    Moved([f32; 2]),
    Closed,
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<Reply>,
    last_sent: Option<Frame>,
    see_through: bool,
}

/// Parent-side handle to the XWayland overlay child process.
#[derive(Default)]
pub struct Client {
    running: Option<Running>,
    last_spawn: Option<Instant>,
}

impl Client {
    pub fn sync(&mut self, frame: &Frame) -> Vec<Reply> {
        let see_through = frame.look.see_through && !frame.look.vr;
        if self.running.as_mut().is_some_and(|r| r.see_through != see_through || r.child.try_wait().ok().flatten().is_some()) {
            self.stop();
        }
        if self.running.is_none() {
            // Avoid rapid respawn if XWayland refuses the connection.
            if self.last_spawn.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                return Vec::new();
            }
            self.last_spawn = Some(Instant::now());
            self.running = spawn(see_through);
        }
        let Some(r) = self.running.as_mut() else { return Vec::new() };
        let out: Vec<Reply> = r.replies.try_iter().collect();
        if r.last_sent.as_ref() != Some(frame)
            && let Ok(mut line) = serde_json::to_string(frame)
        {
            line.push('\n');
            if r.stdin.write_all(line.as_bytes()).and_then(|()| r.stdin.flush()).is_ok() {
                r.last_sent = Some(frame.clone());
            } else {
                self.stop();
            }
        }
        out
    }

    pub fn stop(&mut self) {
        if let Some(mut r) = self.running.take() {
            drop(r.stdin);
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn(see_through: bool) -> Option<Running> {
    let exe = std::env::current_exe().ok()?;
    let mut cmd = Command::new(exe);
    cmd.arg("--overlay-x11")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if see_through {
        cmd.arg("--see-through");
    }
    let mut child = cmd.spawn().ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (tx, rx): (Sender<Reply>, Receiver<Reply>) = crossbeam_channel::unbounded();
    std::thread::Builder::new()
        .name("overlay-x11-read".into())
        .spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(reply) = serde_json::from_str::<Reply>(&line)
                    && tx.send(reply).is_err()
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(Running { child, stdin, replies: rx, last_sent: None, see_through })
}

#[derive(Default)]
struct SharedState {
    frame: Option<Frame>,
    eof: bool,
    ctx: Option<egui::Context>,
}

struct WorkerApp {
    shared: Arc<Mutex<SharedState>>,
    anim: Anim,
    painted: u64,
    shown_at: Option<u64>,
    visible: Option<bool>,
    passthrough: Option<bool>,
    size: Option<Vec2>,
    placed: Option<(Pos2, Instant)>,
}

impl WorkerApp {
    fn send_reply(reply: &Reply) {
        if let Ok(mut line) = serde_json::to_string(reply) {
            line.push('\n');
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(line.as_bytes());
            let _ = out.flush();
        }
    }
}

impl eframe::App for WorkerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (frame, eof) = {
            let mut s = self.shared.lock();
            if s.ctx.is_none() {
                s.ctx = Some(ctx.clone());
            }
            (s.frame.clone(), s.eof)
        };
        if eof {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            Self::send_reply(&Reply::Closed);
            return;
        }
        let Some(frame) = frame else { return };
        let size = Vec2::new(frame.size[0], frame.size[1]);
        if self.size != Some(size) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            self.size = Some(size);
        }
        if let Some([x, y]) = frame.pos {
            let pos = Pos2::new(x, y);
            if self.placed.is_none_or(|(p, _)| p != pos) {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
                self.placed = Some((pos, Instant::now()));
            }
        }
        let out = draw::island(ui, &frame.view, &frame.look, &mut self.anim);
        self.painted += 1;
        let gone = frame.view.size == Size::Gone;
        let idle = gone && frame.look.locked && (out.faded_out || self.shown_at.is_none());
        let show = frame.look.vr || (frame.in_front && !idle);
        if show && self.visible != Some(true) {
            if self.shown_at.is_none() {
                self.anim = Anim::default();
            }
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            self.visible = Some(true);
            self.shown_at = Some(self.painted);
            ctx.request_repaint();
        } else if !show && self.visible == Some(true) {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.visible = Some(false);
        }
        if self.shown_at.is_some_and(|at| self.painted > at) && self.passthrough != Some(frame.look.locked) {
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(frame.look.locked));
            self.passthrough = Some(frame.look.locked);
        }
        if out.clicked {
            Self::send_reply(&Reply::Clicked(frame.view.moment));
        }
        let outer = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);
        if !frame.look.locked
            && let (Some((placed, at)), Some(outer)) = (self.placed, outer)
            && at.elapsed() >= Duration::from_secs(1)
            && placed.distance(outer) > 2.0
        {
            self.placed = Some((outer, Instant::now()));
            Self::send_reply(&Reply::Moved([outer.x, outer.y]));
        }
        if out.animating && self.visible == Some(true) {
            ctx.request_repaint();
        }
    }
}

/// Entry point for `EliteNexus --overlay-x11`.
pub fn run() -> eframe::Result {
    let see_through = std::env::args().skip(1).any(|a| a == "--see-through");
    let shared = Arc::new(Mutex::new(SharedState::default()));
    let shared_reader = shared.clone();
    std::thread::Builder::new()
        .name("overlay-x11-stdin".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                if let Ok(frame) = serde_json::from_str::<Frame>(&line) {
                    let mut s = shared_reader.lock();
                    s.frame = Some(frame);
                    if let Some(ctx) = s.ctx.as_ref() {
                        ctx.request_repaint();
                    }
                }
            }
            let mut s = shared_reader.lock();
            s.eof = true;
            if let Some(ctx) = s.ctx.as_ref() {
                ctx.request_repaint();
            }
        })
        .ok();

    let viewport = ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("elite-nexus-overlay")
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(see_through)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_active(false)
        .with_taskbar(false)
        .with_has_shadow(false)
        .with_window_type(X11WindowType::Notification)
        .with_visible(false)
        .with_inner_size([440.0, 260.0]);
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        persistence_path: None,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            crate::theme::install(&cc.egui_ctx);
            Ok(Box::new(WorkerApp {
                shared,
                anim: Anim::default(),
                painted: 0,
                shown_at: None,
                visible: None,
                passthrough: None,
                size: None,
                placed: None,
            }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::draw::Anchor;
    use crate::overlay::{Compact, Glyph, Piece, Side, Span, Style, Tint};
    use egui_phosphor::fill as glyph;

    #[test]
    fn frame_and_reply_roundtrip_json() {
        let frame = Frame {
            view: IslandView {
                moment: Some(Moment::NextJump),
                size: Size::Compact,
                compact: Some(Compact {
                    lead: vec![
                        Piece::Glyph(Glyph::Icon { icon: glyph::COMPASS, tint: Tint::Cyan, size: 15 }),
                        Piece::Text(Span { text: "Scoopable".into(), style: Style::Label, tint: Tint::White }),
                    ],
                    trail: vec![Piece::Fuel(80)],
                }),
                expanded: None,
                side: Some(Side { icon: glyph::WARNING, tint: Tint::Yellow, label: "Low fuel".into(), value: "1".into() }),
                next_change: Some(12.5),
            },
            look: Look { scale: 1.25, see_through: true, vr: false, anchor: Anchor::Centre, locked: true },
            pos: Some([740.0, 0.0]),
            size: [440.0, 260.0],
            in_front: true,
        };
        let encoded = serde_json::to_string(&frame).unwrap();
        let decoded: Frame = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, frame);

        for reply in [Reply::Clicked(Some(Moment::Sampling)), Reply::Moved([100.0, 20.0]), Reply::Closed] {
            let encoded = serde_json::to_string(&reply).unwrap();
            let decoded: Reply = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, reply);
        }
    }
}
