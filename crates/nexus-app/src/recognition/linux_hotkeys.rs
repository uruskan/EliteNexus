//! X11 only. Never use the overlay's permissive fallback for unknown focus.
use crate::overlay::platform::x11::Conn;
use crossbeam_channel::{Sender, bounded};
use std::{ffi::CString, thread, time::Duration};
use x11_dl::xtest::Xf86vmode;

pub(super) struct GameHotkeys(Sender<String>);

impl GameHotkeys {
    pub(super) fn start() -> Self {
        let (tx, rx) = bounded::<String>(1);
        if let Err(e) = thread::Builder::new().name("nexus-game-hotkeys".into()).spawn(move || {
            if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
                return;
            }
            let (Some(conn), Ok(test)) = (Conn::open(false), Xf86vmode::open()) else {
                return;
            };
            for binding in rx {
                send(&conn, &test, &binding);
            }
        }) {
            tracing::warn!(%e, "Could not start X11 voice hotkeys");
        }
        Self(tx)
    }

    pub(super) fn trigger(&self, binding: &str) {
        if !binding.trim().is_empty() {
            let _ = self.0.try_send(binding.to_owned());
        }
    }
}

fn send(conn: &Conn, test: &Xf86vmode, binding: &str) {
    if !conn.game_has_focus() {
        return;
    }
    let display = conn.display;
    let mut held = [0; 32];
    let mut codes = Vec::new();
    // SAFETY: this thread owns the display. XQueryKeymap fills exactly 32 bytes.
    unsafe {
        (conn.lib.XQueryKeymap)(display, held.as_mut_ptr());
        for part in binding.split(" + ") {
            let name = match part {
                "Ctrl" | "Control" | "ControlLeft" => "Control_L",
                "ControlRight" => "Control_R",
                "Alt" | "AltLeft" => "Alt_L",
                "AltRight" => "Alt_R",
                "Shift" | "ShiftLeft" => "Shift_L",
                "ShiftRight" => "Shift_R",
                "Space" => "space",
                "Enter" => "Return",
                "Backspace" => "BackSpace",
                "PageUp" => "Page_Up",
                "PageDown" => "Page_Down",
                "+" => "plus",
                "-" => "minus",
                "." => "period",
                "," => "comma",
                "/" => "slash",
                ";" => "semicolon",
                "=" => "equal",
                other => other.strip_prefix("Arrow").unwrap_or(other),
            };
            let Ok(key) = CString::new(name) else { return };
            let symbol = (conn.lib.XStringToKeysym)(key.as_ptr());
            if symbol == 0 {
                return;
            }
            let code = (conn.lib.XKeysymToKeycode)(display, symbol);
            if code == 0 {
                return;
            }
            if held[usize::from(code / 8)] & (1 << (code % 8)) == 0 && !codes.contains(&code) {
                codes.push(code);
            }
        }
        if codes.is_empty() || !conn.game_has_focus() {
            return;
        }
        for &code in &codes {
            (test.XTestFakeKeyEvent)(display, u32::from(code), 1, 0);
        }
        (conn.lib.XFlush)(display);
        thread::sleep(Duration::from_millis(55));
        for code in codes.into_iter().rev() {
            (test.XTestFakeKeyEvent)(display, u32::from(code), 0, 0);
        }
        (conn.lib.XFlush)(display);
    }
}
