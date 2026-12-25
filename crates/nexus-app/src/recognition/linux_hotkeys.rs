//! Linux voice hotkey injection: plain X11 uses XTest gated on game focus; Wayland supports
//! `/dev/uinput`, the XDG `RemoteDesktop` portal (over D-Bus via `zbus`), and XWayland `XTest`.

use super::WaylandHotkeyBackend;
use crate::overlay::platform::{
    self,
    x11::{Conn, lost as x11_lost},
};
use crossbeam_channel::{Sender, bounded};
use egui::Key;
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    ffi::CString,
    fs::{File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
    os::unix::fs::OpenOptionsExt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
use x11_dl::xtest::Xf86vmode;
use zbus::{
    Connection, Proxy,
    proxy::CacheProperties,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const HOLD_KEY: Duration = Duration::from_millis(55);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortalState {
    Unavailable,
    NotAuthorized,
    SavedToken,
    Authorizing,
    Authorized,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct HotkeyStatus {
    pub effective: Option<WaylandHotkeyBackend>,
    pub uinput_writable: bool,
    pub portal_state: PortalState,
    pub xtest_available: bool,
    pub last_error: Option<String>,
}

impl Default for HotkeyStatus {
    fn default() -> Self {
        Self {
            effective: None,
            uinput_writable: false,
            portal_state: PortalState::NotAuthorized,
            xtest_available: false,
            last_error: None,
        }
    }
}

// Control changes supersede pending keys. No lock is held during I/O or portal approval.
#[derive(Default)]
struct Pending {
    config: Option<(WaylandHotkeyBackend, Option<String>)>,
    recheck: bool,
    authorize: bool,
    approving: bool,
    keys: std::collections::VecDeque<(String, Duration)>,
    generation: u64,
}

impl Pending {
    fn invalidate(&mut self) {
        self.keys.clear();
        self.authorize = false;
        self.generation = self.generation.wrapping_add(1);
    }

    fn enqueue(&mut self, binding: &str) {
        if !self.approving && !self.authorize && self.keys.len() < 16 && !binding.trim().is_empty() {
            self.keys.push_back((binding.to_owned(), suspend_time()));
        }
    }

    fn next(&mut self) -> Option<HotkeyCmd> {
        if let Some((backend, token)) = self.config.take() {
            return Some(HotkeyCmd::Configure(backend, token));
        }
        if std::mem::take(&mut self.recheck) {
            return Some(HotkeyCmd::Recheck);
        }
        if std::mem::take(&mut self.authorize) {
            return Some(HotkeyCmd::AuthorizePortal);
        }
        self.keys.pop_front().map(|(key, sleep)| HotkeyCmd::Trigger(key, sleep, self.generation))
    }
}

// BOOTTIME includes suspend, MONOTONIC excludes it. CPU load advances both clocks.
fn suspend_time() -> Duration {
    fn clock(id: libc::clockid_t) -> Duration {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: ts is writable and the clock IDs are Linux constants.
        if unsafe { libc::clock_gettime(id, &mut ts) } != 0 {
            return Duration::ZERO;
        }
        Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }
    clock(libc::CLOCK_BOOTTIME).saturating_sub(clock(libc::CLOCK_MONOTONIC))
}

enum HotkeyCmd {
    Trigger(String, Duration, u64),
    Configure(WaylandHotkeyBackend, Option<String>),
    Recheck,
    AuthorizePortal,
}

pub(super) struct GameHotkeys {
    tx: Sender<()>,
    pending: Arc<Mutex<Pending>>,
    status: Arc<Mutex<HotkeyStatus>>,
    new_restore_token: Arc<Mutex<Option<String>>>,
}

impl Drop for GameHotkeys {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl GameHotkeys {
    pub(super) fn start(ctx: egui::Context) -> Self {
        let (tx, rx) = bounded::<()>(1);
        let pending = Arc::new(Mutex::new(Pending::default()));
        let queue = pending.clone();
        let status = Arc::new(Mutex::new(HotkeyStatus::default()));
        let new_restore_token = Arc::new(Mutex::new(None));
        let worker_status = status.clone();
        let worker_token = new_restore_token.clone();
        if let Err(e) = thread::Builder::new().name("nexus-game-hotkeys".into()).spawn(move || {
            run_worker(ctx, rx, worker_status, worker_token, queue);
        }) {
            tracing::warn!(%e, "Could not start voice hotkeys");
            status.lock().last_error = Some(e.to_string());
        }
        Self {
            tx,
            pending,
            status,
            new_restore_token,
        }
    }

    pub(super) fn trigger(&self, binding: &str) {
        self.pending.lock().enqueue(binding);
        // A full channel already has a wake-up queued.
        let _ = self.tx.try_send(());
    }

    pub(super) fn invalidate(&self) {
        self.pending.lock().invalidate();
    }

    pub(super) fn configure(&self, backend: WaylandHotkeyBackend, restore_token: Option<String>) {
        let mut queue = self.pending.lock();
        queue.invalidate();
        queue.config = Some((backend, restore_token));
        let _ = self.tx.try_send(());
    }

    pub(super) fn recheck(&self) {
        let mut queue = self.pending.lock();
        queue.invalidate();
        queue.recheck = true;
        let _ = self.tx.try_send(());
    }

    pub(super) fn authorize_portal(&self) {
        let mut queue = self.pending.lock();
        if !queue.approving && !queue.authorize {
            queue.invalidate();
            queue.authorize = true;
            let _ = self.tx.try_send(());
        }
    }

    pub(super) fn status(&self) -> HotkeyStatus {
        self.status.lock().clone()
    }

    pub(super) fn take_restore_token(&self) -> Option<String> {
        self.new_restore_token.lock().take()
    }
}

struct Capabilities {
    uinput: bool,
    portal: bool,
    xtest: bool,
}

impl Capabilities {
    fn probe(portal_rt: Option<&tokio::runtime::Runtime>) -> Self {
        Self {
            uinput: probe_uinput(),
            portal: platform::is_wayland_session() && probe_portal(portal_rt),
            xtest: probe_xtest(),
        }
    }
}

fn resolve_backend(configured: WaylandHotkeyBackend, uinput: bool, portal: bool, xtest: bool) -> Option<WaylandHotkeyBackend> {
    match configured {
        WaylandHotkeyBackend::Auto => {
            if uinput {
                Some(WaylandHotkeyBackend::Uinput)
            } else if portal {
                Some(WaylandHotkeyBackend::RemoteDesktopPortal)
            } else if xtest {
                Some(WaylandHotkeyBackend::XWaylandXTest)
            } else {
                None
            }
        }
        WaylandHotkeyBackend::Uinput => uinput.then_some(WaylandHotkeyBackend::Uinput),
        WaylandHotkeyBackend::RemoteDesktopPortal => portal.then_some(WaylandHotkeyBackend::RemoteDesktopPortal),
        WaylandHotkeyBackend::XWaylandXTest => xtest.then_some(WaylandHotkeyBackend::XWaylandXTest),
    }
}

struct WorkerState {
    pending: Arc<Mutex<Pending>>,
    ctx: egui::Context,
    status: Arc<Mutex<HotkeyStatus>>,
    new_restore_token: Arc<Mutex<Option<String>>>,
    configured: WaylandHotkeyBackend,
    restore_token: Option<String>,
    caps: Capabilities,
    uinput: Option<UinputKeyboard>,
    portal: Option<PortalSession>,
    portal_rt: Option<tokio::runtime::Runtime>,
    xtest: Option<(Conn, Xf86vmode)>,
    last_error: Option<String>,
}

impl WorkerState {
    fn portal_state(&self, override_state: Option<PortalState>) -> PortalState {
        if let Some(state) = override_state {
            return state;
        }
        if !self.caps.portal {
            PortalState::Unavailable
        } else if self.portal.is_some() {
            PortalState::Authorized
        } else if self.restore_token.is_some() {
            PortalState::SavedToken
        } else {
            PortalState::NotAuthorized
        }
    }

    fn publish(&self, portal_override: Option<PortalState>) {
        let effective = resolve_backend(self.configured, self.caps.uinput, self.caps.portal, self.caps.xtest);
        *self.status.lock() = HotkeyStatus {
            effective,
            uinput_writable: self.caps.uinput,
            portal_state: self.portal_state(portal_override),
            xtest_available: self.caps.xtest,
            last_error: self.last_error.clone(),
        };
        self.ctx.request_repaint();
    }

    fn authorize_portal(&mut self) {
        let generation = {
            let mut queue = self.pending.lock();
            queue.approving = true;
            queue.keys.clear();
            queue.generation
        };
        self.request_portal(generation);
        self.pending.lock().approving = false;
    }

    fn request_portal(&mut self, generation: u64) {
        self.caps.portal = probe_portal(self.portal_rt.as_ref());
        if !self.caps.portal {
            self.portal = None;
            self.last_error = Some("XDG RemoteDesktop portal is unavailable on this desktop session.".into());
            self.publish(Some(PortalState::Unavailable));
            return;
        }
        let Some(rt) = self.portal_rt.as_ref() else {
            self.portal = None;
            self.last_error = Some("Could not start async runtime for XDG RemoteDesktop portal.".into());
            self.publish(Some(PortalState::Unavailable));
            return;
        };
        self.last_error = None;
        self.publish(Some(PortalState::Authorizing));
        let result = PortalSession::authorize(rt, self.restore_token.as_deref(), &self.pending, generation);
        if self.pending.lock().generation != generation {
            self.publish(None);
            return;
        }
        match result {
            Ok((session, new_token)) => {
                self.portal = Some(session);
                if let Some(token) = new_token {
                    self.restore_token = Some(token.clone());
                    *self.new_restore_token.lock() = Some(token);
                }
                self.publish(Some(PortalState::Authorized));
            }
            Err(PortalAuthError::Cancelled) => {
                self.portal = None;
                self.publish(Some(PortalState::NotAuthorized));
            }
            Err(PortalAuthError::Failed(msg)) => {
                self.portal = None;
                self.last_error = Some(msg.clone());
                self.publish(Some(PortalState::Error(msg)));
            }
        }
    }

    fn trigger(&mut self, binding: &str, generation: u64) {
        if !platform::is_wayland_session() {
            if let Err(err) = self.trigger_xtest(binding, true) {
                self.last_error = Some(err);
                self.publish(None);
            }
            return;
        }
        let Some(backend) = resolve_backend(self.configured, self.caps.uinput, self.caps.portal, self.caps.xtest) else {
            self.caps = Capabilities::probe(self.portal_rt.as_ref());
            self.last_error = Some("No Wayland hotkey backend is available (check Wayland hotkeys setup in Settings).".into());
            self.publish(None);
            return;
        };
        let result = match backend {
            WaylandHotkeyBackend::Uinput => self.trigger_uinput(binding, generation),
            WaylandHotkeyBackend::RemoteDesktopPortal => self.trigger_portal(binding, generation),
            WaylandHotkeyBackend::XWaylandXTest => self.trigger_xtest(binding, false),
            WaylandHotkeyBackend::Auto => unreachable!("resolve_backend always returns a concrete backend"),
        };
        match result {
            Ok(()) => {
                if self.last_error.take().is_some() {
                    self.publish(None);
                }
            }
            Err(err) => {
                tracing::warn!(%binding, %err, "Wayland voice hotkey failed");
                self.last_error = Some(err);
                self.publish(None);
            }
        }
    }

    fn trigger_uinput(&mut self, binding: &str, generation: u64) -> Result<(), String> {
        let codes = binding_to_evdev(binding)?;
        if self.uinput.is_none() {
            match UinputKeyboard::open() {
                Ok(kb) => self.uinput = Some(kb),
                Err(err) => {
                    self.caps.uinput = probe_uinput();
                    return Err(err);
                }
            }
        }
        let Some(kb) = self.uinput.as_mut() else {
            return Err("Virtual keyboard unavailable".into());
        };
        // The first open sleeps while the compositor discovers the keyboard.
        if self.pending.lock().generation != generation { return Ok(()); }
        if let Err(err) = kb.send(&codes) {
            self.uinput = None;
            self.caps.uinput = probe_uinput();
            return Err(err);
        }
        Ok(())
    }

    fn trigger_portal(&mut self, binding: &str, generation: u64) -> Result<(), String> {
        let codes = binding_to_evdev(binding)?;
        if self.portal.is_none() {
            let had_token = self.restore_token.as_deref().is_some_and(|t| !t.is_empty());
            let started = std::time::Instant::now();
            self.authorize_portal();
            if self.portal.is_none() {
                return self.last_error.clone().map_or(Ok(()), Err);
            }
            // If an interactive desktop approval dialog popped up (no saved token or approval waited on the user),
            // never replay the triggering chord afterwards. A saved token restores silently in milliseconds, so
            // execute the first command immediately.
            if !had_token
                || started.elapsed() >= Duration::from_millis(750)
                || self.pending.lock().generation != generation
            {
                return Ok(());
            }
        }
        let Some(session) = self.portal.as_ref() else {
            return Err("RemoteDesktop portal session unavailable".into());
        };
        let Some(rt) = self.portal_rt.as_ref() else {
            self.portal = None;
            return Err("Portal async runtime unavailable".into());
        };
        if let Err(err) = session.send(rt, &codes) {
            self.portal = None;
            return Err(err);
        }
        Ok(())
    }

    fn trigger_xtest(&mut self, binding: &str, require_focus: bool) -> Result<(), String> {
        if x11_lost() {
            if let Some((conn, _)) = self.xtest.take() {
                std::mem::forget(conn);
            }
            self.caps.xtest = false;
            return Err("XWayland connection was lost.".into());
        }
        if self.xtest.is_none() {
            let survive_exit = !require_focus;
            let conn = Conn::open(survive_exit).ok_or_else(|| "Could not open X11 display ($DISPLAY).".to_string())?;
            let test = Xf86vmode::open().map_err(|_| "Could not load libXtst.".to_string())?;
            self.xtest = Some((conn, test));
        }
        let Some((conn, test)) = self.xtest.as_ref() else {
            return Err("XTest unavailable".into());
        };
        send_xtest(conn, test, binding, require_focus)?;
        if x11_lost() {
            if let Some((conn, _)) = self.xtest.take() {
                std::mem::forget(conn);
            }
            self.caps.xtest = false;
            return Err("XWayland connection was lost.".into());
        }
        Ok(())
    }
}

fn portal_runtime() -> Option<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("nexus-portal-dbus")
        .enable_all()
        .build()
        .ok()
}

fn run_worker(
    ctx: egui::Context,
    rx: crossbeam_channel::Receiver<()>,
    status: Arc<Mutex<HotkeyStatus>>,
    new_restore_token: Arc<Mutex<Option<String>>>,
    pending: Arc<Mutex<Pending>>,
) {
    let portal_rt = platform::is_wayland_session().then(portal_runtime).flatten();
    let caps = Capabilities::probe(portal_rt.as_ref());
    let mut state = WorkerState {
        pending: pending.clone(),
        ctx,
        status,
        new_restore_token,
        configured: WaylandHotkeyBackend::Auto,
        restore_token: None,
        caps,
        uinput: None,
        portal: None,
        portal_rt,
        xtest: None,
        last_error: None,
    };
    state.publish(None);

    loop {
        let next = pending.lock().next();
        let Some(cmd) = next else {
            if rx.recv().is_err() { break; }
            continue;
        };
        match cmd {
            HotkeyCmd::Trigger(binding, sleep, generation) => {
                if pending.lock().generation == generation && suspend_time().abs_diff(sleep) < Duration::from_millis(250) {
                    state.trigger(&binding, generation);
                }
            }
            HotkeyCmd::Configure(backend, token) => {
                state.configured = backend;
                if state.restore_token != token {
                    state.restore_token = token;
                }
                let effective = resolve_backend(backend, state.caps.uinput, state.caps.portal, state.caps.xtest);
                if effective != Some(WaylandHotkeyBackend::Uinput) {
                    state.uinput = None;
                }
                if effective != Some(WaylandHotkeyBackend::RemoteDesktopPortal) {
                    state.portal = None;
                }
                state.last_error = None;
                state.publish(None);
            }
            HotkeyCmd::Recheck => {
                state.caps = Capabilities::probe(state.portal_rt.as_ref());
                if !state.caps.uinput {
                    state.uinput = None;
                }
                if !state.caps.portal {
                    state.portal = None;
                }
                state.last_error = None;
                state.publish(None);
            }
            HotkeyCmd::AuthorizePortal => {
                state.portal = None;
                state.authorize_portal();
            }
        }
    }
}

// --- /dev/uinput backend ---

const UI_SET_EVBIT: libc::Ioctl = 0x4004_5564;
const UI_SET_KEYBIT: libc::Ioctl = 0x4004_5565;
const UI_DEV_SETUP: libc::Ioctl = 0x405c_5503;
const UI_DEV_CREATE: libc::Ioctl = 0x5501;
const UI_DEV_DESTROY: libc::Ioctl = 0x5502;
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const SYN_REPORT: u16 = 0x00;
const BUS_VIRTUAL: u16 = 0x06;

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

const _: () = assert!(std::mem::size_of::<UinputSetup>() == 92);

// Keep the first error but always attempt every release, including a press with a lost reply.
fn send_chord<T: Copy>(codes: &[T], mut event: impl FnMut(Option<T>, bool) -> Result<(), String>) -> Result<(), String> {
    let mut attempted = 0;
    let mut result = Ok(());
    for &code in codes {
        attempted += 1;
        result = event(Some(code), true);
        if result.is_err() { break; }
    }
    if result.is_ok() {
        result = event(None, true);
        if result.is_ok() { thread::sleep(HOLD_KEY); }
    }
    for &code in codes[..attempted].iter().rev() {
        result = result.and(event(Some(code), false));
    }
    result.and(event(None, false))
}

struct UinputKeyboard {
    file: File,
}

impl UinputKeyboard {
    fn open() -> Result<Self, String> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open("/dev/uinput")
            .map_err(|e| format!("Could not open /dev/uinput: {e}"))?;
        let fd = file.as_raw_fd();
        // SAFETY: `fd` is a valid open `/dev/uinput` descriptor and `setup` matches `struct uinput_setup`.
        unsafe {
            if libc::ioctl(fd, UI_SET_EVBIT, libc::c_int::from(EV_KEY)) < 0
                || libc::ioctl(fd, UI_SET_EVBIT, libc::c_int::from(EV_SYN)) < 0
            {
                return Err(format!("uinput UI_SET_EVBIT failed: {}", std::io::Error::last_os_error()));
            }
            for code in 1..=248 {
                if libc::ioctl(fd, UI_SET_KEYBIT, code as libc::c_int) < 0 {
                    return Err(format!("uinput UI_SET_KEYBIT failed: {}", std::io::Error::last_os_error()));
                }
            }
            let mut setup = UinputSetup {
                id: InputId {
                    bustype: BUS_VIRTUAL,
                    vendor: 0x1234,
                    product: 0x5678,
                    version: 1,
                },
                name: [0; 80],
                ff_effects_max: 0,
            };
            let label = b"Elite Nexus Virtual Keyboard";
            setup.name[..label.len()].copy_from_slice(label);
            if libc::ioctl(fd, UI_DEV_SETUP, &setup) < 0 {
                return Err(format!("uinput UI_DEV_SETUP failed: {}", std::io::Error::last_os_error()));
            }
            if libc::ioctl(fd, UI_DEV_CREATE) < 0 {
                return Err(format!("uinput UI_DEV_CREATE failed: {}", std::io::Error::last_os_error()));
            }
        }
        // Let udev/libinput register the new input node before the first key event.
        thread::sleep(Duration::from_millis(150));
        Ok(Self { file })
    }

    fn send(&mut self, codes: &[u16]) -> Result<(), String> {
        send_chord(codes, |code, down| match code {
            Some(code) => self.write_event(EV_KEY, code, i32::from(down)),
            None => self.write_event(EV_SYN, SYN_REPORT, 0),
        })
    }

    fn write_event(&mut self, kind: u16, code: u16, value: i32) -> Result<(), String> {
        // `struct input_event` on 64-bit Linux: 16-byte timeval (0 = kernel timestamps it), u16 type, u16 code, i32 value.
        let mut buf = [0u8; 24];
        buf[16..18].copy_from_slice(&kind.to_ne_bytes());
        buf[18..20].copy_from_slice(&code.to_ne_bytes());
        buf[20..24].copy_from_slice(&value.to_ne_bytes());
        self.file.write_all(&buf).map_err(|e| format!("uinput write failed: {e}"))
    }
}

impl Drop for UinputKeyboard {
    fn drop(&mut self) {
        // SAFETY: `self.file` owns a live `/dev/uinput` descriptor.
        unsafe {
            let _ = libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY);
        }
    }
}

fn probe_uinput() -> bool {
    OpenOptions::new().write(true).open("/dev/uinput").is_ok()
}

// --- XDG RemoteDesktop portal backend (zbus over session D-Bus) ---

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

enum PortalAuthError {
    Cancelled,
    Failed(String),
}

struct PortalSession {
    rt: tokio::runtime::Handle,
    conn: Connection,
    session_path: OwnedObjectPath,
}

impl Drop for PortalSession {
    fn drop(&mut self) {
        let conn = self.conn.clone();
        let path = self.session_path.clone();
        self.rt.spawn(async move {
            if let Ok(proxy) = portal_proxy(&conn, path.as_ref(), "org.freedesktop.portal.Session").await {
                let _ = proxy.call::<_, _, ()>("Close", &()).await;
            }
        });
    }
}

async fn portal_connection() -> zbus::Result<Connection> {
    zbus::connection::Builder::session()?.method_timeout(Duration::from_secs(5)).build().await
}

async fn portal_proxy<'a, P>(conn: &Connection, path: P, interface: &'static str) -> zbus::Result<Proxy<'a>>
where
    P: TryInto<zbus::zvariant::ObjectPath<'a>>,
    P::Error: Into<zbus::Error>,
{
    zbus::proxy::Builder::new(conn)
        .destination("org.freedesktop.portal.Desktop")?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

fn probe_portal(rt: Option<&tokio::runtime::Runtime>) -> bool {
    let Some(rt) = rt else {
        return false;
    };
    rt.block_on(async {
        let Ok(conn) = portal_connection().await else {
            return false;
        };
        let Ok(proxy) = portal_proxy(&conn, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.RemoteDesktop").await else {
            return false;
        };
        // Device type bit 1 == KEYBOARD.
        proxy
            .get_property::<u32>("AvailableDeviceTypes")
            .await
            .is_ok_and(|types| (types & 1) != 0)
    })
}

struct Approval<'a> {
    pending: &'a Mutex<Pending>,
    generation: u64,
    started: std::time::Instant,
}

impl Approval<'_> {
    async fn wait<T>(&self, response: impl std::future::Future<Output = Option<T>>) -> Result<T, PortalAuthError> {
        tokio::pin!(response);
        loop {
            if self.pending.lock().generation != self.generation {
                return Err(PortalAuthError::Cancelled);
            }
            if self.started.elapsed() >= Duration::from_secs(60) {
                return Err(PortalAuthError::Failed("Desktop approval timed out. Try again.".into()));
            }
            if let Ok(msg) = tokio::time::timeout(Duration::from_millis(100), &mut response).await {
                return msg.ok_or_else(|| PortalAuthError::Failed("Portal closed before replying".into()));
            }
        }
    }
}

async fn portal_request<F, Fut>(
    approval: &Approval<'_>,
    conn: &Connection,
    sender: &str,
    call: F,
) -> Result<(u32, HashMap<String, OwnedValue>), PortalAuthError>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = zbus::Result<OwnedObjectPath>>,
{
    use futures_lite::StreamExt;
    if approval.pending.lock().generation != approval.generation {
        return Err(PortalAuthError::Cancelled);
    }
    let token = format!("nexus_{}_{}", std::process::id(), NEXT_TOKEN.fetch_add(1, Ordering::Relaxed));
    let expected = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let proxy = portal_proxy(conn, expected.as_str(), "org.freedesktop.portal.Request")
        .await
        .map_err(|e| PortalAuthError::Failed(e.to_string()))?;
    let mut signals = proxy
        .receive_signal("Response")
        .await
        .map_err(|e| PortalAuthError::Failed(e.to_string()))?;
    let actual = call(token).await.map_err(|e| PortalAuthError::Failed(e.to_string()))?;
    if actual.as_str() != expected {
        let fallback = portal_proxy(conn, actual.as_ref(), "org.freedesktop.portal.Request")
            .await
            .map_err(|e| PortalAuthError::Failed(e.to_string()))?;
        signals = fallback
            .receive_signal("Response")
            .await
            .map_err(|e| PortalAuthError::Failed(e.to_string()))?;
    }
    let response = approval.wait(signals.next()).await;
    drop(signals);
    if response.is_err()
        && let Ok(request) = portal_proxy(conn, actual.as_ref(), "org.freedesktop.portal.Request").await
    {
        let _ = request.call::<_, _, ()>("Close", &()).await;
    }
    let msg = response?;
    msg.body()
        .deserialize::<(u32, HashMap<String, OwnedValue>)>()
        .map_err(|e| PortalAuthError::Failed(e.to_string()))
}

impl PortalSession {
    fn authorize(
        rt: &tokio::runtime::Runtime,
        restore_token: Option<&str>,
        pending: &Mutex<Pending>,
        generation: u64,
    ) -> Result<(Self, Option<String>), PortalAuthError> {
        let handle = rt.handle().clone();
        rt.block_on(async {
            let conn = portal_connection().await.map_err(|e| PortalAuthError::Failed(e.to_string()))?;
            let approval = Approval {
                pending,
                generation,
                started: std::time::Instant::now(),
            };
            let unique = conn
                .unique_name()
                .ok_or_else(|| PortalAuthError::Failed("Session D-Bus connection has no unique name".into()))?;
            let sender = unique.as_str().trim_start_matches(':').replace('.', "_");
            let rd = portal_proxy(&conn, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.RemoteDesktop")
                .await
                .map_err(|e| PortalAuthError::Failed(e.to_string()))?;

            let (code, created) = portal_request(&approval, &conn, &sender, |handle_token| {
                let rd = &rd;
                async move {
                    let sess_token = format!("nexus_sess_{}_{}", std::process::id(), NEXT_TOKEN.fetch_add(1, Ordering::Relaxed));
                    let mut opts = HashMap::<&str, Value<'_>>::new();
                    opts.insert("handle_token", Value::from(handle_token.as_str()));
                    opts.insert("session_handle_token", Value::from(sess_token.as_str()));
                    rd.call("CreateSession", &(opts,)).await
                }
            })
            .await?;
            if code != 0 {
                return Err(if code == 1 {
                    PortalAuthError::Cancelled
                } else {
                    PortalAuthError::Failed(format!("CreateSession failed (code {code})"))
                });
            }
            let session_str = created
                .get("session_handle")
                .and_then(|v| match &**v {
                    Value::Str(s) => Some(s.as_str().to_owned()),
                    Value::ObjectPath(p) => Some(p.as_str().to_owned()),
                    _ => None,
                })
                .ok_or_else(|| PortalAuthError::Failed("Portal returned no session_handle".into()))?;
            let session_path =
                OwnedObjectPath::try_from(session_str).map_err(|e| PortalAuthError::Failed(e.to_string()))?;

            let (code, _) = portal_request(&approval, &conn, &sender, |handle_token| {
                let rd = &rd;
                let session_ref = session_path.as_ref();
                async move {
                    let mut opts = HashMap::<&str, Value<'_>>::new();
                    opts.insert("handle_token", Value::from(handle_token.as_str()));
                    // Device type 1 = KEYBOARD, persist_mode 2 = persist until explicitly revoked.
                    opts.insert("types", Value::from(1u32));
                    opts.insert("persist_mode", Value::from(2u32));
                    if let Some(tok) = restore_token.filter(|t| !t.is_empty()) {
                        opts.insert("restore_token", Value::from(tok));
                    }
                    rd.call("SelectDevices", &(session_ref, opts)).await
                }
            })
            .await?;
            if code != 0 {
                return Err(if code == 1 {
                    PortalAuthError::Cancelled
                } else {
                    PortalAuthError::Failed(format!("SelectDevices failed (code {code})"))
                });
            }

            let (code, started) = portal_request(&approval, &conn, &sender, |handle_token| {
                let rd = &rd;
                let session_ref = session_path.as_ref();
                async move {
                    let mut opts = HashMap::<&str, Value<'_>>::new();
                    opts.insert("handle_token", Value::from(handle_token.as_str()));
                    rd.call("Start", &(session_ref, "", opts)).await
                }
            })
            .await?;
            if code != 0 {
                return Err(if code == 1 {
                    PortalAuthError::Cancelled
                } else {
                    PortalAuthError::Failed(format!("Start failed (code {code})"))
                });
            }
            let new_token = started
                .get("restore_token")
                .and_then(|v| <&str>::try_from(v).ok().map(str::to_owned))
                .filter(|t| !t.is_empty());
            Ok((Self { rt: handle, conn, session_path }, new_token))
        })
    }

    fn send(&self, rt: &tokio::runtime::Runtime, codes: &[u16]) -> Result<(), String> {
        let rd = rt
            .block_on(portal_proxy(&self.conn, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.RemoteDesktop"))
            .map_err(|e| e.to_string())?;
        let opts = HashMap::<&str, Value<'_>>::new();
        let res = send_chord(codes, |code, down| {
            let Some(code) = code else { return Ok(()); };
            rt.block_on(rd.call::<_, _, ()>("NotifyKeyboardKeycode", &(self.session_path.as_ref(), &opts, i32::from(code), u32::from(down))))
                .map_err(|e| format!("Portal keyboard event failed: {e}"))
        });
        rt.block_on(async move {
            drop(rd);
        });
        res
    }
}

// --- X11 / XWayland XTest backend ---

fn probe_xtest() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) && Xf86vmode::open().is_ok()
}

fn send_xtest(conn: &Conn, test: &Xf86vmode, binding: &str, require_focus: bool) -> Result<(), String> {
    if require_focus && !conn.game_has_focus() {
        return Ok(());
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
            let Ok(key) = CString::new(name) else { return Ok(()) };
            let symbol = (conn.lib.XStringToKeysym)(key.as_ptr());
            if symbol == 0 {
                return Ok(());
            }
            let code = (conn.lib.XKeysymToKeycode)(display, symbol);
            if code == 0 {
                return Ok(());
            }
            if held[usize::from(code / 8)] & (1 << (code % 8)) == 0 && !codes.contains(&code) {
                codes.push(code);
            }
        }
        if codes.is_empty() || (require_focus && !conn.game_has_focus()) {
            return Ok(());
        }
        send_chord(&codes, |code, down| {
            if let Some(code) = code {
                if (test.XTestFakeKeyEvent)(display, u32::from(code), i32::from(down), 0) == 0 {
                    return Err("XTest keyboard event failed".into());
                }
            } else {
                (conn.lib.XFlush)(display);
            }
            Ok(())
        })
    }
}

// --- Shared evdev key mapping (used by both /dev/uinput and XDG RemoteDesktop portal) ---

fn binding_to_evdev(binding: &str) -> Result<Vec<u16>, String> {
    let binding = binding.trim();
    if binding.is_empty() {
        return Err("Empty hotkey binding".into());
    }
    let parts: Vec<_> = if binding == "+" || binding.contains(" + ") {
        binding.split(" + ").collect()
    } else {
        binding.split('+').map(str::trim).collect()
    };
    let has_side = |left, right| parts.contains(&left) || parts.contains(&right);
    let mut modifiers = Vec::new();
    let mut keys = Vec::new();
    for part in parts.iter().copied() {
        let modifier = match part {
            "Ctrl" | "Control" if has_side("ControlLeft", "ControlRight") => continue,
            "Alt" if has_side("AltLeft", "AltRight") => continue,
            "Shift" if has_side("ShiftLeft", "ShiftRight") => continue,
            "Cmd" if has_side("SuperLeft", "SuperRight") => continue,
            "Ctrl" | "Control" | "ControlLeft" => Some(29),
            "ControlRight" => Some(97),
            "Alt" | "AltLeft" => Some(56),
            "AltRight" => Some(100),
            "Shift" | "ShiftLeft" => Some(42),
            "ShiftRight" => Some(54),
            "Cmd" | "Meta" | "Super" | "SuperLeft" => Some(125),
            "SuperRight" => Some(126),
            _ => None,
        };
        if let Some(code) = modifier {
            modifiers.push(code);
            continue;
        }
        let key = Key::from_name(part).ok_or_else(|| format!("Unknown key {part:?}"))?;
        let (shift, code) = egui_key_to_evdev(key)?;
        if shift {
            modifiers.push(42);
        }
        keys.push(code);
    }
    let mut chord = Vec::new();
    for code in modifiers.into_iter().chain(keys) {
        if !chord.contains(&code) {
            chord.push(code);
        }
    }
    if chord.is_empty() {
        return Err(format!("No usable keys in binding {binding:?}"));
    }
    Ok(chord)
}

fn egui_key_to_evdev(key: Key) -> Result<(bool, u16), String> {
    Ok(match key {
        Key::Escape => (false, 1),
        Key::Num1 => (false, 2),
        Key::Num2 => (false, 3),
        Key::Num3 => (false, 4),
        Key::Num4 => (false, 5),
        Key::Num5 => (false, 6),
        Key::Num6 => (false, 7),
        Key::Num7 => (false, 8),
        Key::Num8 => (false, 9),
        Key::Num9 => (false, 10),
        Key::Num0 => (false, 11),
        Key::Minus => (false, 12),
        Key::Equals => (false, 13),
        Key::Plus => (true, 13),
        Key::Backspace => (false, 14),
        Key::Tab => (false, 15),
        Key::Q => (false, 16),
        Key::W => (false, 17),
        Key::E => (false, 18),
        Key::R => (false, 19),
        Key::T => (false, 20),
        Key::Y => (false, 21),
        Key::U => (false, 22),
        Key::I => (false, 23),
        Key::O => (false, 24),
        Key::P => (false, 25),
        Key::OpenBracket => (false, 26),
        Key::OpenCurlyBracket => (true, 26),
        Key::CloseBracket => (false, 27),
        Key::CloseCurlyBracket => (true, 27),
        Key::Enter => (false, 28),
        Key::ControlLeft => (false, 29),
        Key::A => (false, 30),
        Key::S => (false, 31),
        Key::D => (false, 32),
        Key::F => (false, 33),
        Key::G => (false, 34),
        Key::H => (false, 35),
        Key::J => (false, 36),
        Key::K => (false, 37),
        Key::L => (false, 38),
        Key::Semicolon => (false, 39),
        Key::Colon => (true, 39),
        Key::Quote => (false, 40),
        Key::Backtick => (false, 41),
        Key::ShiftLeft => (false, 42),
        Key::Backslash => (false, 43),
        Key::Pipe => (true, 43),
        Key::Z => (false, 44),
        Key::X => (false, 45),
        Key::C => (false, 46),
        Key::V => (false, 47),
        Key::B => (false, 48),
        Key::N => (false, 49),
        Key::M => (false, 50),
        Key::Comma => (false, 51),
        Key::Period => (false, 52),
        Key::Slash => (false, 53),
        Key::Questionmark => (true, 53),
        Key::ShiftRight => (false, 54),
        Key::AltLeft => (false, 56),
        Key::Space => (false, 57),
        Key::F1 => (false, 59),
        Key::F2 => (false, 60),
        Key::F3 => (false, 61),
        Key::F4 => (false, 62),
        Key::F5 => (false, 63),
        Key::F6 => (false, 64),
        Key::F7 => (false, 65),
        Key::F8 => (false, 66),
        Key::F9 => (false, 67),
        Key::F10 => (false, 68),
        Key::IntlBackslash => (false, 86),
        Key::F11 => (false, 87),
        Key::F12 => (false, 88),
        Key::ControlRight => (false, 97),
        Key::AltRight => (false, 100),
        Key::Home => (false, 102),
        Key::ArrowUp => (false, 103),
        Key::PageUp => (false, 104),
        Key::ArrowLeft => (false, 105),
        Key::ArrowRight => (false, 106),
        Key::End => (false, 107),
        Key::ArrowDown => (false, 108),
        Key::PageDown => (false, 109),
        Key::Insert => (false, 110),
        Key::Delete => (false, 111),
        Key::SuperLeft => (false, 125),
        Key::SuperRight => (false, 126),
        Key::Copy => (false, 133),
        Key::Paste => (false, 135),
        Key::Cut => (false, 137),
        Key::BrowserBack => (false, 158),
        Key::Exclamationmark => (true, 2),
        Key::F13 => (false, 183),
        Key::F14 => (false, 184),
        Key::F15 => (false, 185),
        Key::F16 => (false, 186),
        Key::F17 => (false, 187),
        Key::F18 => (false, 188),
        Key::F19 => (false, 189),
        Key::F20 => (false, 190),
        Key::F21 => (false, 191),
        Key::F22 => (false, 192),
        Key::F23 => (false, 193),
        Key::F24 => (false, 194),
        other => return Err(format!("Unsupported hotkey key {:?}", other.name())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_wait_stops_on_timeout_or_context_change() {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().expect("test timer");
        let pending = Mutex::new(Pending::default());
        let mut approval = Approval {
            pending: &pending,
            generation: 0,
            started: std::time::Instant::now(),
        };
        assert!(matches!(runtime.block_on(approval.wait(std::future::ready(Some(42)))), Ok(42)));
        approval.started -= Duration::from_secs(61);
        assert!(matches!(runtime.block_on(approval.wait(std::future::pending::<Option<()>>())), Err(PortalAuthError::Failed(_))));
        approval.started = std::time::Instant::now();
        pending.lock().invalidate();
        assert!(matches!(runtime.block_on(approval.wait(std::future::pending::<Option<()>>())), Err(PortalAuthError::Cancelled)));
    }

    #[test]
    fn release_survives_failed_press_and_release() {
        let mut events = Vec::new();
        let err = send_chord(&[1, 2, 3, 4], |code, down| {
            events.push((code, down));
            match (code, down) {
                (Some(3), true) => Err("press".into()),
                (Some(2), false) => Err("release".into()),
                _ => Ok(()),
            }
        });
        assert_eq!(err, Err("press".into()));
        assert_eq!(&events[3..], &[(Some(3), false), (Some(2), false), (Some(1), false), (None, false)]);
    }

    #[test]
    fn approval_skips_chords_until_complete() {
        let mut queue = Pending { authorize: true, ..Default::default() };
        queue.enqueue("A");
        assert!(matches!(queue.next(), Some(HotkeyCmd::AuthorizePortal)));
        queue.approving = true;
        queue.enqueue("B");
        queue.invalidate();
        queue.approving = false;
        queue.enqueue("C");
        assert!(matches!(queue.next(), Some(HotkeyCmd::Trigger(key, _, 1)) if key == "C"));
        assert!(queue.next().is_none());
    }

    #[test]
    fn pending_controls_replace_stale_keys_even_at_capacity() {
        let mut queue = Pending::default();
        for _ in 0..20 { queue.enqueue("A"); }
        assert_eq!(queue.keys.len(), 16);
        queue.invalidate();
        queue.config = Some((WaylandHotkeyBackend::Auto, None));
        queue.enqueue("B");
        assert!(matches!(queue.next(), Some(HotkeyCmd::Configure(..))));
        assert!(matches!(queue.next(), Some(HotkeyCmd::Trigger(key, _, _)) if key == "B"));
        queue.approving = true;
        queue.enqueue("C");
        assert!(queue.next().is_none());
    }

    #[test]
    fn resolves_backend_in_priority_order_and_respects_override() {
        use WaylandHotkeyBackend as B;
        assert_eq!(resolve_backend(B::Auto, true, true, true), Some(B::Uinput));
        assert_eq!(resolve_backend(B::Auto, false, true, true), Some(B::RemoteDesktopPortal));
        assert_eq!(resolve_backend(B::Auto, false, false, true), Some(B::XWaylandXTest));
        assert_eq!(resolve_backend(B::Auto, false, false, false), None);

        assert_eq!(resolve_backend(B::Uinput, false, true, true), None);
        assert_eq!(resolve_backend(B::RemoteDesktopPortal, true, true, false), Some(B::RemoteDesktopPortal));
        assert_eq!(resolve_backend(B::XWaylandXTest, true, true, false), None);
    }

    #[test]
    fn converts_hotkey_chords_to_evdev_keycodes() {
        assert_eq!(binding_to_evdev("K").unwrap(), vec![37]);
        assert_eq!(binding_to_evdev("Ctrl + G").unwrap(), vec![29, 34]);
        assert_eq!(binding_to_evdev("Shift + ArrowUp").unwrap(), vec![42, 103]);
        assert_eq!(binding_to_evdev("ShiftRight + F12").unwrap(), vec![54, 88]);
        assert_eq!(binding_to_evdev("+").unwrap(), vec![42, 13]);
        assert!(binding_to_evdev("").is_err());
        assert!(binding_to_evdev("NoSuchKey").is_err());
    }
}
