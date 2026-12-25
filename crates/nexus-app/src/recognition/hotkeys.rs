use crossbeam_channel::{Sender, bounded};
use egui::Key;
use std::{mem::size_of, thread, time::Duration};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::*,
    WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId},
};

pub(super) struct GameHotkeys(Sender<(isize, String)>);

impl GameHotkeys {
    pub(super) fn start() -> Self {
        let (sender, receiver) = bounded::<(isize, String)>(1);
        if let Err(error) = thread::Builder::new().name("nexus-game-hotkeys".into()).spawn(move || {
            for (window, binding) in receiver {
                if let Err(reason) = send_to_game(window, &binding) {
                    tracing::warn!(%binding, %reason, "Voice hotkey failed");
                }
            }
        }) {
            tracing::warn!(%error, "Could not start voice hotkeys");
        }
        Self(sender)
    }

    pub(super) fn trigger(&self, binding: &str) {
        if binding.trim().is_empty() {
            return;
        }
        if let Some((window, _)) = foreground_game()
            && let Err(error) = self.0.try_send((window, binding.to_owned()))
        {
            tracing::warn!(%error, "Could not queue voice hotkey");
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

fn send_to_game(window: isize, binding: &str) -> Result<(), String> {
    let Some((foreground, thread)) = foreground_game() else {
        return Ok(());
    };
    if foreground != window {
        return Ok(());
    }
    // SAFETY: GetKeyboardLayout accepts the game window's thread ID.
    let layout = unsafe { GetKeyboardLayout(thread) };
    let keys = virtual_keys(binding, layout)?;
    let mut pressed = Vec::new();
    for vk in keys {
        // SAFETY: these are virtual keys. Only release keys this worker pressed.
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            continue;
        }
        pressed.push(scan_event(vk, layout)?);
    }
    if pressed.is_empty() || foreground_game().is_none_or(|(active, _)| active != window) {
        return Ok(());
    }
    let down = insert(&pressed);
    let error = (down != pressed.len()).then(std::io::Error::last_os_error);
    if down != 0 {
        if error.is_none() {
            thread::sleep(Duration::from_millis(55));
        }
        pressed.truncate(down);
        pressed.reverse();
        for input in &mut pressed {
            // SAFETY: every input in this vector was constructed as INPUT_KEYBOARD.
            unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_KEYUP };
        }
        let up = insert(&pressed);
        if up < pressed.len() && insert(&pressed[up..]) != pressed.len() - up {
            return Err(format!(
                "Windows could not release the hotkey: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    if let Some(error) = error {
        return Err(format!("Windows accepted {down} key presses: {error}"));
    }
    tracing::debug!(%binding, "Sent voice hotkey to Elite Dangerous");
    Ok(())
}

fn insert(input: &[INPUT]) -> usize {
    // SAFETY: input is valid for the specified number and size of INPUT entries.
    unsafe { SendInput(input.len() as u32, input.as_ptr(), size_of::<INPUT>() as i32) as usize }
}

fn scan_event(vk: u16, layout: HKL) -> Result<INPUT, String> {
    // SAFETY: maps a virtual key using a keyboard layout handle returned by Windows.
    let scan = unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC_EX, layout) };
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
                dwFlags: KEYEVENTF_SCANCODE | extended,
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
