use crossbeam_channel::{Sender, bounded};
use egui::Key;
use std::{mem::size_of, thread, time::Duration};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::*,
    WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId},
};

use std::time::Instant;

struct Request {
    window: isize,
    binding: String,
    hold_ms: u32,
}

pub(super) struct GameHotkeys {
    sender: Option<Sender<Request>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for GameHotkeys {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl GameHotkeys {
    pub(super) fn start() -> Self {
        let (sender, receiver) = bounded::<Request>(8);
        let worker = thread::Builder::new().name("nexus-game-hotkeys".into()).spawn(move || {
            let mut active: Option<Held> = None;
            loop {
                let request = if let Some(held) = &active {
                    let wait = held.until.saturating_duration_since(Instant::now());
                    if wait.is_zero() || foreground_game().is_none_or(|(w, _)| w != held.window) {
                        active.take();
                        continue;
                    }
                    match receiver.recv_timeout(wait.min(Duration::from_millis(10))) {
                        Ok(req) => req,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
                        Err(_) => break,
                    }
                } else if let Ok(req) = receiver.recv() {
                    req
                } else {
                    break;
                };
                // A new command ends the preceding hold so its modifiers cannot leak.
                active.take();
                match send_to_game(request.window, &request.binding, request.hold_ms) {
                    Ok(held) => active = held,
                    Err(reason) => tracing::warn!(binding = %request.binding, %reason, "Voice hotkey failed"),
                }
            }
        }).map_err(|error| tracing::warn!(%error, "Could not start voice hotkeys")).ok();
        Self { sender: Some(sender), worker }
    }

    pub(super) fn trigger(&self, binding: &str, hold_ms: u32) {
        if !binding.trim().is_empty()
            && let Some((window, _)) = foreground_game()
            && let Some(sender) = &self.sender
            && let Err(error) = sender.try_send(Request { window, binding: binding.to_owned(), hold_ms })
        {
            tracing::warn!(%error, "Could not queue voice hotkey");
        }
    }
}

struct Held {
    window: isize,
    until: Instant,
    releases: Vec<INPUT>,
}

impl Drop for Held {
    fn drop(&mut self) {
        let up = insert(&self.releases);
        if up < self.releases.len() && insert(&self.releases[up..]) != self.releases.len() - up {
            tracing::warn!("Windows could not release the hotkey");
        }
    }
}

fn foreground_game() -> Option<(isize, u32)> {
    let mut name = [0u16; 64];
    // SAFETY: name is a writable buffer and the handle is used only for queries.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let count = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32);
        if count <= 0
            || !name[..count as usize]
                .iter()
                .copied()
                .eq(crate::overlay::platform::GAME_CLASS.encode_utf16())
        {
            return None;
        }
        let thread = GetWindowThreadProcessId(window, std::ptr::null_mut());
        (thread != 0).then_some((window as isize, thread))
    }
}

fn send_to_game(window: isize, binding: &str, hold_ms: u32) -> Result<Option<Held>, String> {
    let Some((foreground, thread)) = foreground_game() else {
        return Ok(None);
    };
    if foreground != window {
        return Ok(None);
    }
    // SAFETY: GetKeyboardLayout accepts the game window's thread ID.
    let layout = unsafe { GetKeyboardLayout(thread) };
    let keys = virtual_keys(binding, layout)?;
    let mut pressed = Vec::new();
    for vk in keys {
        // SAFETY: these are virtual keys. Only release keys this worker pressed.
        if unsafe { GetAsyncKeyState(i32::from(if vk == NUM_ENTER { VK_RETURN } else { vk })) } < 0 {
            continue;
        }
        pressed.push((input_event(vk, layout, false)?, input_event(vk, layout, true)?));
    }
    if pressed.is_empty() || foreground_game().is_none_or(|(active, _)| active != window) {
        return Ok(None);
    }
    let (downs, mut releases): (Vec<_>, Vec<_>) = pressed.into_iter().unzip();
    let down = insert(&downs);
    releases.truncate(down);
    releases.reverse();
    let held = Held {
        window,
        until: Instant::now() + Duration::from_millis(u64::from(hold_ms.clamp(55, 5000))),
        releases,
    };
    if down != downs.len() {
        return Err(format!("Windows accepted {down} presses: {}", std::io::Error::last_os_error()));
    }
    Ok(Some(held))
}

fn insert(input: &[INPUT]) -> usize {
    // SAFETY: input is valid for the specified number and size of INPUT entries.
    unsafe { SendInput(input.len() as u32, input.as_ptr(), size_of::<INPUT>() as i32) as usize }
}

const NUM_ENTER: u16 = 0x100;
const SPECIAL_CODES: [u16; super::SPECIAL_KEYS.len()] = [
    VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2,
    VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4,
    VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9,
    VK_DECIMAL, VK_ADD, VK_SUBTRACT, VK_MULTIPLY, VK_DIVIDE, NUM_ENTER,
];

fn input_event(vk: u16, layout: HKL, up: bool) -> Result<INPUT, String> {
    let mouse = match vk {
        VK_LBUTTON => Some((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0)),
        VK_RBUTTON => Some((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0)),
        VK_MBUTTON => Some((MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0)),
        VK_XBUTTON1 | VK_XBUTTON2 => Some((MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, if vk == VK_XBUTTON1 { 1 } else { 2 })),
        _ => None,
    };
    if let Some((press, release, data)) = mouse {
        return Ok(INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi: MOUSEINPUT {
                dx: 0, dy: 0, mouseData: data, dwFlags: if up { release } else { press }, time: 0, dwExtraInfo: 0,
            } },
        });
    }
    // SAFETY: maps a virtual key using a keyboard layout handle returned by Windows.
    let scan = if vk == NUM_ENTER { 0xe01c } else { unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC_EX, layout) } };
    if scan == 0 {
        return Err(format!("No scan code for virtual key {vk}"));
    }
    let extended = if scan >> 8 == 0xe0 { KEYEVENTF_EXTENDEDKEY } else { 0 };
    Ok(INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: (scan & 0xff) as u16,
                dwFlags: KEYEVENTF_SCANCODE | extended | if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    })
}

fn virtual_keys(binding: &str, layout: HKL) -> Result<Vec<u16>, String> {
    let mut modifiers = Vec::new();
    let mut keys = Vec::new();
    let binding = binding.trim();
    let parts: Vec<_> = if binding == "+" || binding.contains(" + ") {
        binding.split(" + ").collect()
    } else {
        binding.split('+').map(str::trim).collect()
    };
    let has_side = |left, right| parts.contains(&left) || parts.contains(&right);
    for part in parts.iter().copied() {
        let modifier = match part {
            "Ctrl" | "Control" if has_side("ControlLeft", "ControlRight") => continue,
            "Alt" if has_side("AltLeft", "AltRight") => continue,
            "Shift" if has_side("ShiftLeft", "ShiftRight") => continue,
            "Ctrl" | "Control" | "ControlLeft" => Some(VK_LCONTROL),
            "Alt" | "AltLeft" => Some(VK_LMENU),
            "Shift" | "ShiftLeft" => Some(VK_LSHIFT),
            "ControlRight" => Some(VK_RCONTROL),
            "AltRight" => Some(VK_RMENU),
            "ShiftRight" => Some(VK_RSHIFT),
            _ => None,
        };
        if let Some(vk) = modifier {
            modifiers.push(vk);
            continue;
        }
        if let Some(index) = super::SPECIAL_KEYS.iter().position(|name| *name == part) {
            keys.push(SPECIAL_CODES[index]);
            continue;
        }
        let key = Key::from_name(part).ok_or_else(|| format!("Unknown key {part:?}"))?;
        let vk = match key {
            Key::ArrowDown => VK_DOWN,
            Key::ArrowLeft => VK_LEFT,
            Key::ArrowRight => VK_RIGHT,
            Key::ArrowUp => VK_UP,
            Key::Escape => VK_ESCAPE,
            Key::Tab => VK_TAB,
            Key::Backspace => VK_BACK,
            Key::Enter => VK_RETURN,
            Key::Space => VK_SPACE,
            Key::Insert => VK_INSERT,
            Key::Delete => VK_DELETE,
            Key::Home => VK_HOME,
            Key::End => VK_END,
            Key::PageUp => VK_PRIOR,
            Key::PageDown => VK_NEXT,
            Key::BrowserBack => VK_BROWSER_BACK,
            Key::IntlBackslash => VK_OEM_102,
            _ => {
                let name = key.name().as_bytes();
                if let [byte] = name
                    && byte.is_ascii_alphanumeric()
                {
                    u16::from(*byte)
                } else if let Some(number) = key.name().strip_prefix('F').and_then(|n| n.parse::<u16>().ok())
                    && (1..=24).contains(&number)
                {
                    VK_F1 + number - 1
                } else {
                    let symbol = match key {
                        Key::Minus => "-",
                        Key::Quote => "'",
                        _ => key.symbol_or_name(),
                    };
                    let [character] = symbol.as_bytes() else {
                        return Err(format!("Unsupported hotkey {part:?}"));
                    };
                    // SAFETY: maps an ASCII symbol with the game's Windows keyboard layout.
                    let mapped = unsafe { VkKeyScanExW(u16::from(*character), layout) };
                    if mapped == -1 {
                        return Err(format!("Key {part:?} is unavailable in the game keyboard layout"));
                    }
                    for (bit, vk) in [(1, VK_LSHIFT), (2, VK_LCONTROL), (4, VK_LMENU)] {
                        if (mapped >> 8) & bit != 0 {
                            modifiers.push(vk);
                        }
                    }
                    (mapped as u16) & 0xff
                }
            }
        };
        keys.push(vk);
    }

    let mut chord = Vec::new();
    for vk in modifiers.into_iter().chain(keys) {
        if !chord.contains(&vk) {
            chord.push(vk);
        }
    }
    Ok(chord)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_inputs_are_distinct_and_releasable() {
        // SAFETY: thread zero selects the calling thread.
        let layout = unsafe { GetKeyboardLayout(0) };
        let mut seen = std::collections::HashSet::new();
        for name in super::super::SPECIAL_KEYS {
            let keys = virtual_keys(&format!("Ctrl + {name}"), layout).unwrap();
            assert_eq!(keys[0], VK_LCONTROL);
            assert!(seen.insert(keys[1]));
            for up in [false, true] {
                let input = input_event(keys[1], layout, up).unwrap();
                // SAFETY: input_event tags each initialized union member.
                unsafe {
                    if input.r#type == INPUT_MOUSE {
                        let m = input.Anonymous.mi;
                        if matches!(*name, "Mouse 4" | "Mouse 5") {
                            assert_eq!(m.mouseData, if *name == "Mouse 4" { 1 } else { 2 });
                            assert_eq!(m.dwFlags, if up { MOUSEEVENTF_XUP } else { MOUSEEVENTF_XDOWN });
                        }
                    } else {
                        let k = input.Anonymous.ki;
                        assert_eq!(k.dwFlags & KEYEVENTF_KEYUP != 0, up);
                        if *name == "Num Enter" {
                            assert_ne!(k.dwFlags & KEYEVENTF_EXTENDEDKEY, 0);
                        }
                    }
                }
            }
        }
        assert_ne!(virtual_keys("1", layout).unwrap(), virtual_keys("Num 1", layout).unwrap());
    }
}
