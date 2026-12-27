//! Optional "Minimize to system tray on close" (GitHub #49).
//!
//! - Windows: native Win32 `Shell_NotifyIconW` on a dedicated message-loop thread using the
//!   embedded application icon and a right-click menu (`Open Elite Nexus`, `Quit Elite Nexus`).
//! - macOS: closing hides/minimizes the window to the Dock while Cmd+Q / Dock Quit exits.
//! - Linux: zero linked desktop-tray shared libraries (per AGENTS.md hard rule), so tray mode
//!   reports unsupported and window close exits normally.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Quit,
}

pub struct Tray {
    enabled: bool,
    open_req: Arc<AtomicBool>,
    quit_req: Arc<AtomicBool>,
    #[cfg(windows)]
    handle: Option<win::TrayHandle>,
}

impl Default for Tray {
    fn default() -> Self {
        Self::new()
    }
}

impl Tray {
    pub fn new() -> Self {
        Tray {
            enabled: false,
            open_req: Arc::new(AtomicBool::new(false)),
            quit_req: Arc::new(AtomicBool::new(false)),
            #[cfg(windows)]
            handle: None,
        }
    }

    /// True on platforms where minimizing on close is supported without linking optional system libraries.
    pub fn is_supported() -> bool {
        cfg!(any(windows, target_os = "macos"))
    }

    /// True when the tray/close-interception is active and ready to restore the window.
    pub fn is_active(&self) -> bool {
        #[cfg(windows)]
        {
            self.enabled && self.handle.as_ref().is_some_and(|h| h.ready.load(Ordering::Acquire))
        }
        #[cfg(target_os = "macos")]
        {
            self.enabled
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            false
        }
    }

    /// True once the user explicitly chose Quit from the tray menu.
    pub fn quit_requested(&self) -> bool {
        self.quit_req.load(Ordering::Acquire)
    }

    /// True when a root-viewport close request should be cancelled and hidden to the tray/Dock instead of exiting.
    /// Explicit tray Quit and an update's "Restart now" must always bypass close-to-tray so the process exits cleanly.
    pub fn should_hide_on_close(&self, update_restart: bool, close_requested: bool) -> bool {
        hide_on_close(self.is_active(), self.quit_requested(), update_restart, close_requested)
    }

    /// Starts or stops the tray icon to match `on` (always `false` on non-live / screenshot runs).
    pub fn set_enabled(&mut self, on: bool, ctx: &egui::Context) {
        let on = on && Self::is_supported();
        if self.enabled == on {
            return;
        }
        self.enabled = on;
        #[cfg(windows)]
        {
            if on {
                self.handle = win::spawn(self.open_req.clone(), self.quit_req.clone(), ctx.clone());
            } else {
                self.handle = None;
            }
        }
        #[cfg(not(windows))]
        let _ = ctx;
    }

    /// Polls for an Open or Quit request triggered from the tray icon.
    pub fn poll(&self) -> Option<TrayEvent> {
        if self.quit_req.load(Ordering::Acquire) {
            return Some(TrayEvent::Quit);
        }
        if self.open_req.swap(false, Ordering::AcqRel) {
            return Some(TrayEvent::Open);
        }
        None
    }
}

fn hide_on_close(active: bool, quit_requested: bool, update_restart: bool, close_requested: bool) -> bool {
    close_requested && active && !quit_requested && !update_restart
}

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, IDI_APPLICATION, LoadIconW, MF_STRING, MSG,
        PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, TPM_BOTTOMALIGN,
        TPM_LEFTALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_COMMAND,
        WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    };

    const WM_TRAY: u32 = WM_APP + 1;
    const WM_TRAY_SHUTDOWN: u32 = WM_APP + 2;
    const CMD_OPEN: usize = 1001;
    const CMD_QUIT: usize = 1002;
    const TRAY_UID: u32 = 1;

    struct TrayState {
        open_req: Arc<AtomicBool>,
        quit_req: Arc<AtomicBool>,
        ctx: egui::Context,
    }

    // Stored for the single tray window thread so WndProc can signal the app cleanly.
    static STATE: parking_lot::Mutex<Option<TrayState>> = parking_lot::Mutex::new(None);

    pub struct TrayHandle {
        hwnd: Arc<AtomicIsize>,
        pub ready: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for TrayHandle {
        fn drop(&mut self) {
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                unsafe {
                    PostMessageW(raw as HWND, WM_TRAY_SHUTDOWN, 0, 0);
                }
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            *STATE.lock() = None;
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn spawn(
        open_req: Arc<AtomicBool>,
        quit_req: Arc<AtomicBool>,
        ctx: egui::Context,
    ) -> Option<TrayHandle> {
        *STATE.lock() = Some(TrayState { open_req, quit_req, ctx });
        let hwnd_slot = Arc::new(AtomicIsize::new(0));
        let ready = Arc::new(AtomicBool::new(false));
        let hwnd_t = hwnd_slot.clone();
        let ready_t = ready.clone();
        let thread = std::thread::Builder::new()
            .name("nexus-tray".into())
            .spawn(move || run_tray(hwnd_t, ready_t))
            .ok()?;
        Some(TrayHandle { hwnd: hwnd_slot, ready, thread: Some(thread) })
    }

    fn run_tray(hwnd_slot: Arc<AtomicIsize>, ready: Arc<AtomicBool>) {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let class_name = wide("EliteNexusTrayWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                lpszClassName: class_name.as_ptr(),
                ..std::mem::zeroed()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                tracing::warn!("tray: CreateWindowExW failed");
                return;
            }
            hwnd_slot.store(hwnd as isize, Ordering::Release);

            // Load embedded app icon (resource ID 1 from build.rs/embed-resource), fallback to default app icon.
            #[allow(clippy::manual_dangling_ptr)]
            let app_icon_res: *const u16 = std::ptr::without_provenance(1);
            let mut hicon = LoadIconW(hinst, app_icon_res);
            if hicon.is_null() {
                hicon = LoadIconW(null_mut(), IDI_APPLICATION);
            }

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = TRAY_UID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = hicon;
            let tip = wide("Elite Nexus");
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);

            if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                tracing::warn!("tray: Shell_NotifyIconW(NIM_ADD) failed");
                DestroyWindow(hwnd);
                hwnd_slot.store(0, Ordering::Release);
                return;
            }
            ready.store(true, Ordering::Release);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            ready.store(false, Ordering::Release);
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            hwnd_slot.store(0, Ordering::Release);
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_TRAY => {
                let ev = (lparam as u32) & 0xFFFF;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    signal_open();
                } else if ev == WM_RBUTTONUP {
                    unsafe { show_menu(hwnd) };
                }
                0
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                if id == CMD_OPEN {
                    signal_open();
                } else if id == CMD_QUIT {
                    signal_quit();
                }
                0
            }
            WM_TRAY_SHUTDOWN => {
                unsafe { DestroyWindow(hwnd) };
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    unsafe fn show_menu(hwnd: HWND) {
        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }
        let open_lbl = wide("Open Elite Nexus");
        let quit_lbl = wide("Quit Elite Nexus");
        unsafe {
            AppendMenuW(menu, MF_STRING, CMD_OPEN, open_lbl.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_QUIT, quit_lbl.as_ptr());
            let mut pt: POINT = std::mem::zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu);
        }
    }

    fn signal_open() {
        if let Some(st) = STATE.lock().as_ref() {
            st.open_req.store(true, Ordering::Release);
            st.ctx.request_repaint();
        }
    }

    fn signal_quit() {
        if let Some(st) = STATE.lock().as_ref() {
            st.quit_req.store(true, Ordering::Release);
            st.ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::hide_on_close;

    #[test]
    fn close_to_tray_yields_to_tray_quit_and_update_restart() {
        assert!(!hide_on_close(true, false, false, false), "no close requested");
        assert!(!hide_on_close(false, false, false, true), "tray inactive");
        assert!(hide_on_close(true, false, false, true), "normal window X hides to tray");
        assert!(!hide_on_close(true, true, false, true), "tray Quit exits");
        assert!(!hide_on_close(true, false, true, true), "update Restart now exits to swap and relaunch");
        assert!(!hide_on_close(true, true, true, true));
    }
}
