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
const MAX_RETRIES: u8 = 3;
const RETRY_BACKOFF: Duration = Duration::from_secs(5);
const HEALTHY_AFTER: Duration = Duration::from_secs(10);

/// State sent from the main process to the XWayland overlay worker as one JSON line over `stdin`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub view: IslandView,
    pub look: Look,
    pub position: Option<[f32; 2]>,
    #[serde(default)]
    pub monitor_rect: Option<[f32; 4]>,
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
    started_at: Instant,
    last_stderr: Arc<Mutex<Option<String>>>,
}

/// Parent-side handle to the XWayland overlay child process.
#[derive(Default)]
pub struct Client {
    running: Option<Running>,
    last_spawn: Option<Instant>,
    failures: u8,
    error: Option<String>,
}

impl Client {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn reset_error(&mut self) {
        self.failures = 0;
        self.error = None;
        self.last_spawn = None;
    }

    fn record_failure(&mut self, detail: String) {
        tracing::warn!("XWayland overlay worker failed ({}/{}): {detail}", self.failures + 1, MAX_RETRIES);
        self.failures = self.failures.saturating_add(1);
        if self.failures >= MAX_RETRIES {
            self.error = Some(format!(
                "The XWayland overlay helper stopped working ({detail}). See nexus.log for details, or start Elite Nexus with WAYLAND_DISPLAY= ./EliteNexus."
            ));
        }
    }

    pub fn sync(&mut self, frame: &Frame) -> Vec<Reply> {
        if self.error.is_some() {
            return Vec::new();
        }
        let see_through = frame.look.see_through && !frame.look.vr;
        if self.running.as_ref().is_some_and(|r| r.see_through != see_through) {
            self.stop();
        }
        if let Some(r) = self.running.as_mut() {
            match r.child.try_wait() {
                Ok(Some(status)) => {
                    let healthy = r.started_at.elapsed() >= HEALTHY_AFTER;
                    let stderr = r.last_stderr.lock().clone();
                    let detail = match stderr {
                        Some(s) => format!("exited with {status}: {s}"),
                        None => format!("exited with {status}"),
                    };
                    self.stop();
                    if healthy {
                        self.failures = 0;
                    }
                    self.record_failure(detail);
                    if self.error.is_some() {
                        return Vec::new();
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    let detail = format!("wait failed: {e}");
                    self.stop();
                    self.record_failure(detail);
                    if self.error.is_some() {
                        return Vec::new();
                    }
                }
            }
        }
        if self.running.is_none() {
            if self.last_spawn.is_some_and(|t| t.elapsed() < RETRY_BACKOFF) {
                return Vec::new();
            }
            self.last_spawn = Some(Instant::now());
            match spawn(see_through) {
                Ok(r) => self.running = Some(r),
                Err(detail) => {
                    self.record_failure(detail);
                    return Vec::new();
                }
            }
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
                let stderr = r.last_stderr.lock().clone();
                self.stop();
                self.record_failure(stderr.unwrap_or_else(|| "pipe closed".into()));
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

fn spawn(see_through: bool) -> Result<Running, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--overlay-x11")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if see_through {
        cmd.arg("--see-through");
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {e}"))?;
    let stdin = child.stdin.take().ok_or_else(|| "missing worker stdin".to_string())?;
    let stdout = child.stdout.take().ok_or_else(|| "missing worker stdout".to_string())?;
    let stderr = child.stderr.take().ok_or_else(|| "missing worker stderr".to_string())?;
    let last_stderr = Arc::new(Mutex::new(None));
    let last_stderr_reader = Arc::clone(&last_stderr);
    let _ = std::thread::Builder::new().name("overlay-x11-stderr".into()).spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                tracing::warn!(target: "overlay_x11", "{trimmed}");
                *last_stderr_reader.lock() = Some(trimmed.to_owned());
            }
        }
    });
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
        .map_err(|e| format!("reader thread failed: {e}"))?;
    Ok(Running { child, stdin, replies: rx, last_sent: None, see_through, started_at: Instant::now(), last_stderr })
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
    cutout: Option<draw::Cutout>,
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

    fn persist_egui_memory(&self) -> bool {
        false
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
        let canvas = frame.look.canvas() * draw::scale_of(&ctx, &frame.look);
        if frame.look.cut()
            && let Some(c) = draw::cutout(&ctx, &frame.view, &frame.look)
        {
            self.cutout = Some(c);
        }
        let (size, offset) = match self.cutout.as_ref().filter(|_| frame.look.cut()) {
            Some(c) => (c.rect.size(), c.rect.min.to_vec2()),
            None => (canvas, Vec2::ZERO),
        };
        let canvas_pos = frame.position.map(|[x, y]| Pos2::new(x, y)).or_else(|| {
            let rect = frame
                .monitor_rect
                .map(|[x, y, w, h]| egui::Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)))
                .or_else(|| ctx.input(|i| i.viewport().monitor_size).map(|ms| egui::Rect::from_min_size(Pos2::ZERO, ms)))?;
            Some(super::window::place(frame.look.anchor, rect, canvas))
        });
        let pos = canvas_pos.map(|p| p + offset);

        if self.size != Some(size) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            self.size = Some(size);
        }
        if let Some(pos) = pos
            && self.placed.is_none_or(|(p, _)| p != pos)
        {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            self.placed = Some((pos, Instant::now()));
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
            ctx.request_repaint();
        }
        if self.shown_at.is_some_and(|at| self.painted > at) && self.passthrough != Some(frame.look.locked) {
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(frame.look.locked));
            self.passthrough = Some(frame.look.locked);
            ctx.request_repaint();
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
            let canvas = outer - offset;
            Self::send_reply(&Reply::Moved([canvas.x, canvas.y]));
        }
        if out.animating && self.visible == Some(true) {
            ctx.request_repaint();
        }
    }
}

/// Entry point for `EliteNexus --overlay-x11`.
pub fn run() -> eframe::Result {
    let see_through = std::env::args().skip(1).any(|a| a == "--see-through");
    let data_dir = crate::settings::data_dir();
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
        .with_override_redirect(true)
        .with_visible(false)
        .with_inner_size([440.0, 260.0]);
    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        persistence_path: Some(data_dir.join("overlay-worker-ui-state.ron")),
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
                cutout: None,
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
            look: Look { scale: 1.25, see_through: true, vr: false, anchor: Anchor::Centre, locked: true, christmas: false },
            position: Some([740.0, 0.0]),
            monitor_rect: Some([1920.0, 0.0, 2560.0, 1440.0]),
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

    #[test]
    fn client_stops_retrying_after_max_failures_until_reset() {
        let mut client = Client::default();
        assert!(client.error().is_none());
        client.record_failure("first".into());
        client.record_failure("second".into());
        assert!(client.error().is_none());
        client.record_failure("third".into());
        assert!(client.error().is_some());
        assert!(client.sync(&Frame { view: IslandView::default(), look: Look { scale: 1.0, see_through: false, vr: false, anchor: Anchor::Centre, locked: true, christmas: false }, position: None, monitor_rect: None, in_front: true }).is_empty());
        client.reset_error();
        assert!(client.error().is_none());
    }
}
