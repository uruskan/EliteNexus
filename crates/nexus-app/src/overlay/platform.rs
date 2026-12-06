//! What the overlay asks the desktop: whether the game (or Elite Nexus) is the window in front, which monitor the game
//! is on, whether a see-through window can work here, and, on Windows, for a window that never takes the focus from the
//! game, has the island's shape, or (see-through) shows nothing of its own.
//!
//! Windows reads the foreground window's class; X11 reads `_NET_ACTIVE_WINDOW` through libX11, loaded at run time
//! (winit loads the same library), so the binary links nothing new. Inside a Wayland session, Elite Nexus checks
//! its own window focus and XWayland's active window (plus `_NET_CLIENT_LIST` to tell a native-Wayland game apart
//! from a native-Wayland browser); macOS can't tell, so the overlay stays visible there.

/// The game's window class on Windows.
#[cfg(windows)]
pub(crate) const GAME_CLASS: &str = "FrontierDevelopmentsAppWinClass";

/// Asks the desktop about windows, keeping what it found between calls.
#[derive(Default)]
pub struct Desktop {
    /// The overlay's own window, once found.
    #[cfg(windows)]
    overlay: Option<isize>,
    /// The window [`Desktop::see_through`] last cleared.
    #[cfg(windows)]
    cleared: Option<isize>,
    /// The X connection: None until first tried, then whether it opened.
    #[cfg(target_os = "linux")]
    x11: Option<Option<x11::Conn>>,
}

impl Desktop {
    /// Is the game, or a window of Elite Nexus, the one in front? None when the desktop can't say (macOS,
    /// between two X11 windows, or a native Wayland window while the game runs natively on Wayland).
    pub fn game_in_front(&mut self, own_focused: bool, game_running: bool) -> Option<bool> {
        #[cfg(windows)]
        {
            let _ = (own_focused, game_running);
            win::game_in_front()
        }
        #[cfg(target_os = "linux")]
        {
            let native_wayland = is_native_wayland();
            if native_wayland && own_focused {
                return Some(true);
            }
            // Natively on Wayland the connection is to XWayland, which can exit while Elite Nexus runs: `open` then
            // needs a libX11 that can survive that (see `x11::Conn::open`).
            let answer = self.x11.get_or_insert_with(|| x11::Conn::open(native_wayland)).as_ref()?.game_in_front(is_wayland_session(), game_running, own_focused);
            if x11::lost() {
                // XWayland went away: the connection is let go without XCloseDisplay (nothing more goes to a dead
                // server) and never reopened, since opening one can start XWayland again on demand. From here on the
                // overlay can't tell which window is in front, and stays visible.
                if let Some(Some(conn)) = self.x11.take() {
                    std::mem::forget(conn);
                }
                self.x11 = Some(None);
                return None;
            }
            answer
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (own_focused, game_running);
            None
        }
    }

    /// The game's monitor, or the primary one without the game: left, top, width and height in physical pixels.
    /// Windows only; elsewhere the overlay goes on the monitor it opened on.
    pub fn game_monitor(&self) -> Option<[i32; 4]> {
        #[cfg(windows)]
        {
            win::game_monitor()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    /// Windows: the overlay window (found by `title` among this thread's windows) never becomes the active window while
    /// `locked`, so the game keeps the focus and joystick input; unlocked it may, to be dragged. winit rewrites the
    /// window's extended styles whenever it changes it, so this is applied again whenever they've been reset.
    pub fn keep_from_focus(&mut self, title: &str, locked: bool) {
        #[cfg(windows)]
        {
            let hwnd = match self.overlay {
                Some(h) => h,
                None => match win::find(title) {
                    Some(h) => *self.overlay.insert(h),
                    None => return,
                },
            };
            if !win::set_no_activate(hwnd, locked) {
                self.overlay = None;
            }
        }
        #[cfg(not(windows))]
        let _ = (title, locked);
    }

    /// Windows: the overlay window (found by `title` among this thread's windows), for [`set_shape`]. None elsewhere.
    pub fn window(&mut self, title: &str) -> Option<isize> {
        #[cfg(windows)]
        {
            if self.overlay.is_none() {
                self.overlay = win::find(title);
            }
            self.overlay
        }
        #[cfg(not(windows))]
        {
            let _ = title;
            None
        }
    }

    /// Windows, see-through: `window` (from [`Desktop::window`]) shows nothing of its own, no background, frame or
    /// shadow, so only what the island draws is there (see [`win::see_through`]). Once per window; it lasts as long as
    /// the window does.
    pub fn see_through(&mut self, window: isize) {
        #[cfg(windows)]
        if self.cleared != Some(window) && win::see_through(window) {
            self.cleared = Some(window);
        }
        #[cfg(not(windows))]
        let _ = window;
    }

    /// Monitors currently detected on this desktop, deduplicated by id.
    pub fn monitors(&mut self) -> Vec<MonitorInfo> {
        let mut list = {
            #[cfg(windows)]
            {
                win::monitors()
            }
            #[cfg(target_os = "linux")]
            {
                if is_native_wayland() {
                    wayland::monitors()
                } else {
                    self.x11.get_or_insert_with(|| x11::Conn::open(false)).as_ref().map_or_else(Vec::new, x11::Conn::monitors)
                }
            }
            #[cfg(target_os = "macos")]
            {
                mac::monitors()
            }
            #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
            {
                Vec::new()
            }
        };
        let mut seen = Vec::with_capacity(list.len());
        list.retain(|m| {
            if seen.iter().any(|id| id == &m.id) {
                false
            } else {
                seen.push(m.id.clone());
                true
            }
        });
        list
    }

    /// The overlay window was closed.
    pub fn forget_window(&mut self) {
        #[cfg(windows)]
        {
            self.overlay = None;
            self.cleared = None;
        }
    }
}

/// Active display reported by the OS or compositor.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub logical_x: i32,
    pub logical_y: i32,
    pub logical_width: u32,
    pub logical_height: u32,
    pub scale: f64,
    pub primary: bool,
}

/// Human-readable label for a monitor in Settings › Overlay.
pub fn monitor_label(m: &MonitorInfo, index: usize) -> String {
    let res = format!("{}×{}", m.width, m.height);
    let base = if let Some(desc) = m.description.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !m.name.is_empty() && !desc.contains(&m.name) {
            format!("{} — {desc}", m.name)
        } else {
            desc.to_string()
        }
    } else if m.name.starts_with(r"\\.\DISPLAY") {
        format!("Display {}", m.name.trim_start_matches(r"\\.\DISPLAY"))
    } else if !m.name.is_empty() {
        m.name.clone()
    } else {
        format!("Display {}", index + 1)
    };
    if m.primary { format!("{base} ({res}, primary)") } else { format!("{base} ({res})") }
}

/// Whether Elite Nexus runs inside a Wayland desktop session (natively or through XWayland).
pub fn is_wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        is_native_wayland() || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether Elite Nexus is running as a native Wayland client (`$WAYLAND_DISPLAY` set).
pub fn is_native_wayland() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the native Wayland compositor advertises `zwlr_layer_shell_v1`.
pub fn wayland_layer_shell_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        is_native_wayland() && probe_wayland_layer_shell() == Some(true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the running Wayland desktop lacks `zwlr_layer_shell_v1` (e.g. GNOME) and XWayland (`$DISPLAY`) is
/// available, so the overlay should run in an isolated XWayland child process (`--overlay-x11`) to stay on top.
pub fn wayland_needs_xwayland() -> bool {
    #[cfg(target_os = "linux")]
    {
        is_native_wayland()
            && std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            && probe_wayland_layer_shell() == Some(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Probes the Wayland compositor directly via the Wayland wire protocol to see whether `zwlr_layer_shell_v1` is
/// advertised. Keeping this independent of `winit` lets `nexus-app` build against stock upstream `winit`.
#[cfg(target_os = "linux")]
fn probe_wayland_layer_shell() -> Option<bool> {
    use std::sync::OnceLock;

    static LAYER_SHELL: OnceLock<Option<bool>> = OnceLock::new();
    *LAYER_SHELL.get_or_init(|| wayland::probe_globals().map(|g| g.has_layer_shell))
}

#[cfg(target_os = "linux")]
mod wayland {
    use super::MonitorInfo;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    pub struct Globals {
        pub has_layer_shell: bool,
        pub outputs: Vec<(u32, u32)>,
        pub xdg_output_manager: Option<(u32, u32)>,
    }

    fn connect() -> Option<UnixStream> {
        let display = std::env::var_os("WAYLAND_DISPLAY").filter(|v| !v.is_empty())?;
        let display_path = std::path::Path::new(&display);
        let socket_path = if display_path.is_absolute() {
            display_path.to_path_buf()
        } else {
            std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(display_path)
        };
        let stream = UnixStream::connect(socket_path).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
        Some(stream)
    }

    fn write_msg(out: &mut Vec<u8>, object_id: u32, opcode: u16, payload: &[u8]) {
        let size = (8 + payload.len()) as u32;
        out.extend_from_slice(&object_id.to_ne_bytes());
        out.extend_from_slice(&((size << 16) | u32::from(opcode)).to_ne_bytes());
        out.extend_from_slice(payload);
    }

    fn push_wl_string(buf: &mut Vec<u8>, s: &str) {
        let len = (s.len() + 1) as u32;
        buf.extend_from_slice(&len.to_ne_bytes());
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    }

    fn read_event(r: &mut impl Read, payload: &mut Vec<u8>) -> Option<(u32, u16)> {
        let mut header = [0u8; 8];
        r.read_exact(&mut header).ok()?;
        let object_id = u32::from_ne_bytes(header[0..4].try_into().ok()?);
        let size_op = u32::from_ne_bytes(header[4..8].try_into().ok()?);
        let size = (size_op >> 16) as usize;
        let opcode = (size_op & 0xffff) as u16;
        if size < 8 || !size.is_multiple_of(4) || size > 4096 {
            return None;
        }
        payload.resize(size - 8, 0);
        r.read_exact(payload).ok()?;
        Some((object_id, opcode))
    }

    fn read_u32(buf: &[u8], off: &mut usize) -> Option<u32> {
        let end = off.checked_add(4)?;
        let v = u32::from_ne_bytes(buf.get(*off..end)?.try_into().ok()?);
        *off = end;
        Some(v)
    }

    fn read_i32(buf: &[u8], off: &mut usize) -> Option<i32> {
        read_u32(buf, off).map(|v| v as i32)
    }

    fn read_wl_string(buf: &[u8], off: &mut usize) -> Option<String> {
        let len = read_u32(buf, off)? as usize;
        let padded = len.checked_add(3)? & !3;
        if padded > buf.len().saturating_sub(*off) {
            return None;
        }
        let s = if len == 0 {
            String::new()
        } else {
            String::from_utf8_lossy(&buf[*off..*off + len - 1]).into_owned()
        };
        *off += padded;
        Some(s)
    }

    /// Connects to the compositor, fetches the initial registry globals, and closes cleanly.
    pub fn probe_globals() -> Option<Globals> {
        let mut stream = connect()?;
        let mut req = Vec::with_capacity(24);
        // wl_display(1).get_registry(2) + wl_display(1).sync(3).
        write_msg(&mut req, 1, 1, &2u32.to_ne_bytes());
        write_msg(&mut req, 1, 0, &3u32.to_ne_bytes());
        stream.write_all(&req).ok()?;
        parse_globals(&mut stream, 3)
    }

    pub fn parse_globals(r: &mut impl Read, sync_id: u32) -> Option<Globals> {
        let mut has_layer_shell = false;
        let mut outputs = Vec::new();
        let mut xdg_output_manager = None;
        let mut payload = Vec::new();
        loop {
            let (object_id, opcode) = read_event(r, &mut payload)?;
            match (object_id, opcode) {
                (id, 0) if id == sync_id => return Some(Globals { has_layer_shell, outputs, xdg_output_manager }),
                (1, 0) => return None,
                // wl_registry.global on object 2: (name: u32, interface: string, version: u32).
                (2, 0) => {
                    let mut off = 0;
                    if let (Some(name), Some(iface), Some(version)) = (read_u32(&payload, &mut off), read_wl_string(&payload, &mut off), read_u32(&payload, &mut off)) {
                        match iface.as_str() {
                            "zwlr_layer_shell_v1" => has_layer_shell = true,
                            "wl_output" => outputs.push((name, version.min(4))),
                            "zxdg_output_manager_v1" => xdg_output_manager = Some((name, version.min(3))),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    #[derive(Default)]
    struct OutputAccum {
        global_name: u32,
        geom_x: i32,
        geom_y: i32,
        make: String,
        model: String,
        width: u32,
        height: u32,
        scale: i32,
        wl_name: Option<String>,
        wl_desc: Option<String>,
        logical_pos: Option<(i32, i32)>,
        logical_size: Option<(u32, u32)>,
        xdg_name: Option<String>,
        xdg_desc: Option<String>,
    }

    /// Queries all active Wayland outputs (`wl_output` + `zxdg_output_v1`) directly from the compositor.
    pub fn monitors() -> Vec<MonitorInfo> {
        monitors_inner().unwrap_or_default()
    }

    fn monitors_inner() -> Option<Vec<MonitorInfo>> {
        let mut stream = connect()?;
        let mut req = Vec::with_capacity(128);
        // wl_display(1).get_registry(2) + wl_display(1).sync(3).
        write_msg(&mut req, 1, 1, &2u32.to_ne_bytes());
        write_msg(&mut req, 1, 0, &3u32.to_ne_bytes());
        stream.write_all(&req).ok()?;
        let globals = parse_globals(&mut stream, 3)?;
        if globals.outputs.is_empty() {
            return Some(Vec::new());
        }

        req.clear();
        let mut next_id = 4u32;
        let xdg_mgr_id = globals.xdg_output_manager.map(|(name, ver)| {
            let id = next_id;
            next_id += 1;
            let mut bind = Vec::new();
            bind.extend_from_slice(&name.to_ne_bytes());
            push_wl_string(&mut bind, "zxdg_output_manager_v1");
            bind.extend_from_slice(&ver.to_ne_bytes());
            bind.extend_from_slice(&id.to_ne_bytes());
            write_msg(&mut req, 2, 0, &bind);
            id
        });

        let mut output_order = Vec::with_capacity(globals.outputs.len());
        let mut output_map = HashMap::new();
        let mut xdg_to_wl = HashMap::new();
        for &(global_name, ver) in &globals.outputs {
            let wl_id = next_id;
            next_id += 1;
            let mut bind = Vec::new();
            bind.extend_from_slice(&global_name.to_ne_bytes());
            push_wl_string(&mut bind, "wl_output");
            bind.extend_from_slice(&ver.to_ne_bytes());
            bind.extend_from_slice(&wl_id.to_ne_bytes());
            write_msg(&mut req, 2, 0, &bind);
            output_order.push(wl_id);
            output_map.insert(wl_id, OutputAccum { global_name, scale: 1, ..Default::default() });
            if let Some(mgr) = xdg_mgr_id {
                let xdg_id = next_id;
                next_id += 1;
                let mut get = Vec::with_capacity(8);
                get.extend_from_slice(&xdg_id.to_ne_bytes());
                get.extend_from_slice(&wl_id.to_ne_bytes());
                write_msg(&mut req, mgr, 1, &get);
                xdg_to_wl.insert(xdg_id, wl_id);
            }
        }
        let sync2_id = next_id;
        write_msg(&mut req, 1, 0, &sync2_id.to_ne_bytes());
        stream.write_all(&req).ok()?;
        parse_outputs(&mut stream, sync2_id, &output_order, &mut output_map, &xdg_to_wl)
    }

    fn parse_outputs(
        r: &mut impl Read,
        sync_id: u32,
        order: &[u32],
        outputs: &mut HashMap<u32, OutputAccum>,
        xdg_to_wl: &HashMap<u32, u32>,
    ) -> Option<Vec<MonitorInfo>> {
        let mut payload = Vec::new();
        loop {
            let (object_id, opcode) = read_event(r, &mut payload)?;
            if object_id == sync_id && opcode == 0 {
                break;
            }
            if object_id == 1 && opcode == 0 {
                return None;
            }
            if let Some(acc) = outputs.get_mut(&object_id) {
                let mut off = 0;
                match opcode {
                    // wl_output.geometry
                    0 => {
                        if let (Some(x), Some(y), Some(_), Some(_), Some(_), Some(make), Some(model)) = (
                            read_i32(&payload, &mut off),
                            read_i32(&payload, &mut off),
                            read_i32(&payload, &mut off),
                            read_i32(&payload, &mut off),
                            read_i32(&payload, &mut off),
                            read_wl_string(&payload, &mut off),
                            read_wl_string(&payload, &mut off),
                        ) {
                            acc.geom_x = x;
                            acc.geom_y = y;
                            acc.make = make;
                            acc.model = model;
                        }
                    }
                    // wl_output.mode (flags & 1 == CURRENT)
                    1 => {
                        if let (Some(flags), Some(w), Some(h)) = (read_u32(&payload, &mut off), read_i32(&payload, &mut off), read_i32(&payload, &mut off))
                            && (flags & 1) != 0
                        {
                            acc.width = w.max(0) as u32;
                            acc.height = h.max(0) as u32;
                        }
                    }
                    // wl_output.scale
                    3 => {
                        if let Some(factor) = read_i32(&payload, &mut off) {
                            acc.scale = factor.max(1);
                        }
                    }
                    // wl_output.name
                    4 => {
                        if let Some(name) = read_wl_string(&payload, &mut off) {
                            acc.wl_name = Some(name);
                        }
                    }
                    // wl_output.description
                    5 => {
                        if let Some(desc) = read_wl_string(&payload, &mut off) {
                            acc.wl_desc = Some(desc);
                        }
                    }
                    _ => {}
                }
            } else if let Some(&wl_id) = xdg_to_wl.get(&object_id)
                && let Some(acc) = outputs.get_mut(&wl_id)
            {
                let mut off = 0;
                match opcode {
                    // zxdg_output_v1.logical_position
                    0 => {
                        if let (Some(x), Some(y)) = (read_i32(&payload, &mut off), read_i32(&payload, &mut off)) {
                            acc.logical_pos = Some((x, y));
                        }
                    }
                    // zxdg_output_v1.logical_size
                    1 => {
                        if let (Some(w), Some(h)) = (read_i32(&payload, &mut off), read_i32(&payload, &mut off)) {
                            acc.logical_size = Some((w.max(0) as u32, h.max(0) as u32));
                        }
                    }
                    // zxdg_output_v1.name
                    3 => {
                        if let Some(name) = read_wl_string(&payload, &mut off) {
                            acc.xdg_name = Some(name);
                        }
                    }
                    // zxdg_output_v1.description
                    4 => {
                        if let Some(desc) = read_wl_string(&payload, &mut off) {
                            acc.xdg_desc = Some(desc);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::with_capacity(order.len());
        for (idx, wl_id) in order.iter().enumerate() {
            let Some(acc) = outputs.get(wl_id) else { continue };
            let name = acc.wl_name.clone().or_else(|| acc.xdg_name.clone()).unwrap_or_default();
            let id = if !name.is_empty() { name.clone() } else { format!("wayland-{}", acc.global_name) };
            let fallback_desc = match (acc.make.trim(), acc.model.trim()) {
                ("", "") => None,
                ("", m) => Some(m.to_string()),
                (mk, "") => Some(mk.to_string()),
                (mk, m) => Some(format!("{mk} {m}")),
            };
            let description = acc.wl_desc.clone().or_else(|| acc.xdg_desc.clone()).or(fallback_desc);
            let wl_scale = f64::from(acc.scale.max(1));
            let (logical_width, logical_height) = acc.logical_size.filter(|&(w, h)| w > 0 && h > 0).unwrap_or_else(|| {
                ((f64::from(acc.width) / wl_scale).round() as u32, (f64::from(acc.height) / wl_scale).round() as u32)
            });
            let (logical_x, logical_y) = acc.logical_pos.unwrap_or((acc.geom_x, acc.geom_y));
            let width = if acc.width > 0 { acc.width } else { logical_width };
            let height = if acc.height > 0 { acc.height } else { logical_height };
            if width == 0 && logical_width == 0 {
                continue;
            }
            let scale = if logical_width > 0 && width > 0 { f64::from(width) / f64::from(logical_width) } else { wl_scale };
            out.push(MonitorInfo {
                id,
                name,
                description,
                x: (f64::from(logical_x) * scale).round() as i32,
                y: (f64::from(logical_y) * scale).round() as i32,
                width,
                height,
                logical_x,
                logical_y,
                logical_width,
                logical_height,
                scale,
                primary: idx == 0,
            });
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn ev(obj: u32, op: u16, build: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
            let mut body = Vec::new();
            build(&mut body);
            let mut msg = Vec::with_capacity(8 + body.len());
            write_msg(&mut msg, obj, op, &body);
            msg
        }

        #[test]
        fn wayland_output_wire_parser_reads_physical_and_xdg_logical_geometry() {
            let mut stream = Vec::new();
            // wl_output(4): geometry, current mode 3840x2160, scale 2, name DP-2, desc.
            stream.extend_from_slice(&ev(4, 0, |b| {
                b.extend_from_slice(&0i32.to_ne_bytes());
                b.extend_from_slice(&0i32.to_ne_bytes());
                b.extend_from_slice(&600i32.to_ne_bytes());
                b.extend_from_slice(&340i32.to_ne_bytes());
                b.extend_from_slice(&0i32.to_ne_bytes());
                push_wl_string(b, "Dell");
                push_wl_string(b, "U2723QE");
                b.extend_from_slice(&0i32.to_ne_bytes());
            }));
            stream.extend_from_slice(&ev(4, 1, |b| {
                b.extend_from_slice(&1u32.to_ne_bytes());
                b.extend_from_slice(&3840i32.to_ne_bytes());
                b.extend_from_slice(&2160i32.to_ne_bytes());
                b.extend_from_slice(&60000i32.to_ne_bytes());
            }));
            stream.extend_from_slice(&ev(4, 3, |b| b.extend_from_slice(&2i32.to_ne_bytes())));
            stream.extend_from_slice(&ev(4, 4, |b| push_wl_string(b, "DP-2")));
            stream.extend_from_slice(&ev(4, 5, |b| push_wl_string(b, "Dell Inc. U2723QE (DP-2)")));
            // zxdg_output_v1(5): fractional 1.5x -> logical_pos (1920, 0), logical_size (2560, 1440).
            stream.extend_from_slice(&ev(5, 0, |b| {
                b.extend_from_slice(&1920i32.to_ne_bytes());
                b.extend_from_slice(&0i32.to_ne_bytes());
            }));
            stream.extend_from_slice(&ev(5, 1, |b| {
                b.extend_from_slice(&2560i32.to_ne_bytes());
                b.extend_from_slice(&1440i32.to_ne_bytes());
            }));
            // wl_callback(6).done
            stream.extend_from_slice(&ev(6, 0, |b| b.extend_from_slice(&1u32.to_ne_bytes())));

            let mut outputs = HashMap::from([(4, OutputAccum { global_name: 17, scale: 1, ..Default::default() })]);
            let xdg = HashMap::from([(5, 4)]);
            let parsed = parse_outputs(&mut &stream[..], 6, &[4], &mut outputs, &xdg).expect("parsed");
            assert_eq!(parsed.len(), 1);
            let m = &parsed[0];
            assert_eq!((m.id.as_str(), m.width, m.height, m.logical_x, m.logical_y, m.logical_width, m.logical_height), ("DP-2", 3840, 2160, 1920, 0, 2560, 1440));
            assert!((m.scale - 1.5).abs() < 0.01);
            assert_eq!(m.x, 2880);
            assert!(m.primary);
        }

        #[test]
        fn layer_shell_probe_parses_wayland_globals() {
            let with_layer_bytes = [
                ev(2, 0, |b| {
                    b.extend_from_slice(&1u32.to_ne_bytes());
                    push_wl_string(b, "wl_compositor");
                    b.extend_from_slice(&4u32.to_ne_bytes());
                }),
                ev(2, 0, |b| {
                    b.extend_from_slice(&2u32.to_ne_bytes());
                    push_wl_string(b, "zwlr_layer_shell_v1");
                    b.extend_from_slice(&4u32.to_ne_bytes());
                }),
                ev(2, 0, |b| {
                    b.extend_from_slice(&3u32.to_ne_bytes());
                    push_wl_string(b, "wl_output");
                    b.extend_from_slice(&4u32.to_ne_bytes());
                }),
                ev(3, 0, |b| b.extend_from_slice(&1u32.to_ne_bytes())),
            ]
            .concat();
            let g = parse_globals(&mut &with_layer_bytes[..], 3).expect("globals");
            assert!(g.has_layer_shell);
            assert_eq!(g.outputs, vec![(3, 4)]);

            let without_layer_bytes = [
                ev(2, 0, |b| {
                    b.extend_from_slice(&1u32.to_ne_bytes());
                    push_wl_string(b, "xdg_wm_base");
                    b.extend_from_slice(&4u32.to_ne_bytes());
                }),
                ev(3, 0, |b| b.extend_from_slice(&1u32.to_ne_bytes())),
            ]
            .concat();
            assert!(!parse_globals(&mut &without_layer_bytes[..], 3).expect("globals").has_layer_shell);
            assert!(parse_globals(&mut &[0u8; 4][..], 3).is_none());
        }
    }
}

/// Linux: whether something composes windows, so one can be see-through. A Wayland session always does, also for
/// Elite Nexus run through XWayland; X11 only while a compositing manager runs (it owns the `_NET_WM_CM_S<screen>`
/// selection). True when it can't be told (no X display, no libX11): only a desktop known not to compose rules
/// see-through out.
#[cfg(target_os = "linux")]
pub fn composited() -> bool {
    is_wayland_session() || x11::Conn::open(false).is_none_or(|c| c.composited())
}

/// Windows: cuts `window` (from [`Desktop::window`]) to `parts`, rounded rectangles in its client area's physical
/// pixels (left, top, right, bottom, corner radius), so with see-through off it has the island's shape; no parts give
/// it back its whole rectangle. True once Windows has taken it. Elsewhere the window stays a rectangle (false).
pub fn set_shape(window: isize, parts: &[[i32; 5]]) -> bool {
    #[cfg(windows)]
    {
        win::set_shape(window, parts)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, parts);
        false
    }
}

#[cfg(windows)]
mod win {
    use super::MonitorInfo;
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY};
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, CombineRgn, CreateRoundRectRgn, DeleteObject, EnumDisplayMonitors, FillRect, GetMonitorInfoW, GetStockObject, GetUpdateRect, GetWindowDC, MonitorFromPoint,
        MonitorFromWindow, ReleaseDC, SetWindowRgn, BLACK_BRUSH, HDC, HMONITOR, HRGN, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, RGN_OR,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, EnumThreadWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetPropW, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
        IsWindow, RemovePropW, SetPropW, SetWindowLongW, SetWindowPos, GWLP_WNDPROC, GWL_EXSTYLE, MONITORINFOF_PRIMARY, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        WM_ERASEBKGND, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT, WM_PAINT, WNDPROC, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn game_in_front() -> Option<bool> {
        // SAFETY: queries about the foreground window; the buffers outlive the calls.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                // Between two windows (Alt+Tab): no answer.
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            if pid == GetCurrentProcessId() {
                return Some(true);
            }
            let mut buf = [0u16; 64];
            let n = GetClassNameW(fg, buf.as_mut_ptr(), buf.len() as i32);
            Some(n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == super::GAME_CLASS)
        }
    }

    pub fn game_monitor() -> Option<[i32; 4]> {
        let class = wide(super::GAME_CLASS);
        let empty = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: empty, rcWork: empty, dwFlags: 0 };
        // SAFETY: the class name is NUL-terminated and outlives the call; MONITORINFO says its own size.
        unsafe {
            let game = FindWindowW(class.as_ptr(), std::ptr::null());
            let monitor = if game.is_null() { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) } else { MonitorFromWindow(game, MONITOR_DEFAULTTONEAREST) };
            if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
        }
        let r = info.rcMonitor;
        Some([r.left, r.top, r.right - r.left, r.bottom - r.top])
    }

    unsafe extern "system" fn collect_monitor(hmonitor: HMONITOR, _hdc: HDC, _clip: *mut RECT, lparam: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `lparam` points to the local `Vec<MonitorInfo>` alive for `EnumDisplayMonitors`.
        let list = unsafe { &mut *(lparam as *mut Vec<MonitorInfo>) };
        let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hmonitor, (&raw mut info.monitorInfo).cast()) } == 0 {
            return 1;
        }
        let r = info.monitorInfo.rcMonitor;
        let width = (r.right - r.left).max(0) as u32;
        let height = (r.bottom - r.top).max(0) as u32;
        if width == 0 || height == 0 {
            return 1;
        }
        let dev_len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..dev_len]);
        let id = if name.is_empty() { format!("win-{}", list.len()) } else { name.clone() };
        list.push(MonitorInfo {
            id,
            name,
            description: None,
            x: r.left,
            y: r.top,
            width,
            height,
            logical_x: r.left,
            logical_y: r.top,
            logical_width: width,
            logical_height: height,
            scale: 1.0,
            primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
        });
        1
    }

    pub fn monitors() -> Vec<MonitorInfo> {
        let mut list = Vec::new();
        // SAFETY: `list` outlives `EnumDisplayMonitors`; null HDC/clip enumerates all display monitors.
        unsafe {
            EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect_monitor), (&raw mut list) as LPARAM);
        }
        list
    }

    struct Search {
        title: Vec<u16>,
        found: HWND,
    }

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: `lparam` is the `Search` that `find` passes, alive for the whole enumeration.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut buf = [0u16; 128];
        // SAFETY: the buffer outlives the call and its length is passed.
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if n > 0 && buf[..n as usize] == search.title[..search.title.len() - 1] {
            search.found = hwnd;
            return 0;
        }
        1
    }

    /// The overlay window: winit creates every window on this (the event loop's) thread.
    pub fn find(title: &str) -> Option<isize> {
        let mut search = Search { title: wide(title), found: std::ptr::null_mut() };
        // SAFETY: `visit` uses `search` only during the call.
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(visit), &mut search as *mut Search as LPARAM) };
        (!search.found.is_null()).then_some(search.found as isize)
    }

    /// Gives the window the shape of `parts` (rounded rectangles: left, top, right, bottom, corner radius, in its client
    /// area's pixels), or its whole rectangle back for none. False when the window is gone or Windows refused the shape.
    pub fn set_shape(hwnd: isize, parts: &[[i32; 5]]) -> bool {
        let hwnd = hwnd as HWND;
        // SAFETY: the handle is checked first; the rectangle and point are locals. Each region made here is either
        // combined into the first and deleted, or handed to SetWindowRgn, after which the system owns it (deleted here
        // only if that call fails).
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            // A window's shape is in window coordinates, and a borderless window keeps a pixel of frame at its top
            // (winit): the parts move by where the client area starts, so that frame stays outside the shape.
            let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let mut client = POINT { x: 0, y: 0 };
            let (dx, dy) = if GetWindowRect(hwnd, &mut frame) != 0 && ClientToScreen(hwnd, &mut client) != 0 { (client.x - frame.left, client.y - frame.top) } else { (0, 0) };
            let mut region: HRGN = std::ptr::null_mut();
            for &[left, top, right, bottom, radius] in parts {
                // Right and bottom are exclusive; the ellipse is the corner's diameter.
                let part = CreateRoundRectRgn(left + dx, top + dy, right + dx + 1, bottom + dy + 1, 2 * radius, 2 * radius);
                if part.is_null() {
                    continue;
                }
                if region.is_null() {
                    region = part;
                } else {
                    CombineRgn(region, region, part, RGN_OR);
                    DeleteObject(part);
                }
            }
            // No redraw: the overlay presents its frame for this shape right after.
            if SetWindowRgn(hwnd, region, 0) == 0 {
                if !region.is_null() {
                    DeleteObject(region);
                }
                return false;
            }
        }
        true
    }

    /// Sets or clears WS_EX_NOACTIVATE (and keeps WS_EX_TOOLWINDOW, which leaves it out of Alt+Tab). False when the
    /// window is gone.
    pub fn set_no_activate(hwnd: isize, on: bool) -> bool {
        let hwnd = hwnd as HWND;
        // SAFETY: the handle is checked first; only extended style bits change, and SetWindowPos neither moves,
        // sizes, reorders nor activates the window.
        unsafe {
            if IsWindow(hwnd) == 0 {
                return false;
            }
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let want = (if on { style | WS_EX_NOACTIVATE } else { style & !WS_EX_NOACTIVATE }) | WS_EX_TOOLWINDOW;
            if want != style {
                SetWindowLongW(hwnd, GWL_EXSTYLE, want as i32);
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
        }
        true
    }

    /// Where a see-through window keeps the window procedure it had (winit's) while [`clear_proc`] stands in front.
    const PREVIOUS: windows_sys::core::PCWSTR = windows_sys::w!("EliteNexus.SeeThrough");

    /// See-through: the window shows nothing of its own, so only what the overlay draws is there.
    ///
    /// The island is drawn through DirectComposition, over a surface Windows keeps for every window not made without
    /// one (winit can, but eframe doesn't ask it to). Nothing paints that surface, and Windows shows it white, so the
    /// island sat on a white rectangle. GDI leaves what it paints with no opacity, and a transparent window's surface is
    /// composed by its opacity: painted black, it shows nothing. [`clear_proc`] paints it again whenever Windows remakes
    /// or redraws it (a new size, click-through on or off, shown again). Under it Windows draws the frame winit keeps on
    /// a borderless window, for its shadow: once nothing covers it, its shadow, border and close button show. That frame
    /// is switched off here, and its border too on Windows 11. False when the window is gone.
    pub fn see_through(hwnd: isize) -> bool {
        let hwnd = hwnd as HWND;
        // SAFETY: the handle is checked first: a window of this thread (winit makes every window on it), not another
        // that got a gone window's handle. The procedure set is a plain function that lives as long as the program;
        // the one it replaces is kept with the window and put back as the window is destroyed. The attribute values are
        // locals that outlive the calls.
        unsafe {
            if IsWindow(hwnd) == 0 || GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) != GetCurrentThreadId() {
                return false;
            }
            if GetPropW(hwnd, PREVIOUS).is_null() {
                let previous = window_proc(hwnd);
                if previous == 0 || SetPropW(hwnd, PREVIOUS, previous as HANDLE) == 0 {
                    return false;
                }
                set_window_proc(hwnd, clear_proc as *const () as isize);
            }
            // Turning the frame off repaints it, which `clear_proc` turns into nothing. Windows 10 has no border to
            // turn off and refuses the second attribute.
            let disabled = DWMNCRP_DISABLED;
            DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY as u32, (&raw const disabled).cast(), size_of_val(&disabled) as u32);
            let none = DWMWA_COLOR_NONE;
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const none).cast(), size_of_val(&none) as u32);
            clear(hwnd);
        }
        true
    }

    /// Paints the whole window, its frame included, black: nothing, for a see-through window ([`see_through`]).
    unsafe fn clear(hwnd: HWND) {
        // SAFETY: the caller's window; the DC is released here, and a stock brush is never freed.
        unsafe {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(hwnd, &mut r) == 0 {
                return;
            }
            let dc = GetWindowDC(hwnd);
            if dc.is_null() {
                return;
            }
            FillRect(dc, &RECT { left: 0, top: 0, right: r.right - r.left, bottom: r.bottom - r.top }, GetStockObject(BLACK_BRUSH));
            ReleaseDC(hwnd, dc);
        }
    }

    /// A see-through window's procedure, in front of winit's: whatever Windows would paint of the window itself is
    /// painted nothing instead ([`clear`]); every message still goes on to winit except those paints.
    unsafe extern "system" fn clear_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows calls this on the window's thread with its own handle. `see_through` kept the previous
        // procedure with the window (a window procedure or nothing, both pointer-sized), and it's put back before the
        // window's last message goes on to it.
        unsafe {
            let previous = std::mem::transmute::<HANDLE, WNDPROC>(GetPropW(hwnd, PREVIOUS));
            if previous.is_none() {
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            match msg {
                WM_ERASEBKGND => {
                    clear(hwnd);
                    return 1;
                }
                WM_NCPAINT => {
                    clear(hwnd);
                    return 0;
                }
                // Activated or not, the frame isn't drawn (-1 says so, unless a visual style draws it anyway: then it's
                // painted over); winit still hears of it.
                WM_NCACTIVATE => {
                    let result = CallWindowProcW(previous, hwnd, msg, wparam, -1);
                    clear(hwnd);
                    return result;
                }
                // Part of the window needs painting (not just a frame of the island's): in case Windows remade the
                // surface without asking for it to be erased.
                WM_PAINT if GetUpdateRect(hwnd, std::ptr::null_mut(), 0) != 0 => clear(hwnd),
                WM_NCDESTROY => {
                    set_window_proc(hwnd, GetPropW(hwnd, PREVIOUS) as isize);
                    RemovePropW(hwnd, PREVIOUS);
                }
                _ => {}
            }
            CallWindowProcW(previous, hwnd, msg, wparam, lparam)
        }
    }

    /// A window's procedure. Pointer-sized: the functions for that exist on 64-bit Windows only.
    unsafe fn window_proc(hwnd: HWND) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            // SAFETY: as the caller's.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_WNDPROC) }
        }
        #[cfg(not(target_pointer_width = "64"))]
        {
            // SAFETY: as the caller's.
            unsafe { GetWindowLongW(hwnd, GWLP_WNDPROC) as isize }
        }
    }

    /// Gives a window another procedure.
    unsafe fn set_window_proc(hwnd: HWND, proc: isize) {
        #[cfg(target_pointer_width = "64")]
        // SAFETY: as the caller's.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc);
        }
        #[cfg(not(target_pointer_width = "64"))]
        // SAFETY: as the caller's.
        unsafe {
            SetWindowLongW(hwnd, GWLP_WNDPROC, proc as i32);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::MonitorInfo;
    use std::ffi::c_void;

    type CGDirectDisplayID = u32;
    type CGError = i32;
    type CGDisplayModeRef = *const c_void;
    type CFUUIDRef = *const c_void;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[repr(C)]
    struct CFUUIDBytes {
        byte0: u8,
        byte1: u8,
        byte2: u8,
        byte3: u8,
        byte4: u8,
        byte5: u8,
        byte6: u8,
        byte7: u8,
        byte8: u8,
        byte9: u8,
        byte10: u8,
        byte11: u8,
        byte12: u8,
        byte13: u8,
        byte14: u8,
        byte15: u8,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(max_displays: u32, active_displays: *mut CGDirectDisplayID, display_count: *mut u32) -> CGError;
        fn CGMainDisplayID() -> CGDirectDisplayID;
        fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
        fn CGDisplayCopyDisplayMode(display: CGDirectDisplayID) -> CGDisplayModeRef;
        fn CGDisplayModeGetPixelWidth(mode: CGDisplayModeRef) -> usize;
        fn CGDisplayModeGetPixelHeight(mode: CGDisplayModeRef) -> usize;
        fn CGDisplayModeRelease(mode: CGDisplayModeRef);
        fn CGDisplayPixelsWide(display: CGDirectDisplayID) -> usize;
        fn CGDisplayPixelsHigh(display: CGDirectDisplayID) -> usize;
        fn CGDisplayCreateUUIDFromDisplayID(display: CGDirectDisplayID) -> CFUUIDRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFUUIDGetUUIDBytes(uuid: CFUUIDRef) -> CFUUIDBytes;
        fn CFRelease(cf: *const c_void);
    }

    fn display_id_uuid(did: CGDirectDisplayID) -> String {
        // SAFETY: `CGDisplayCreateUUIDFromDisplayID` returns null or an owned `CFUUIDRef` released below.
        unsafe {
            let uuid = CGDisplayCreateUUIDFromDisplayID(did);
            if uuid.is_null() {
                return format!("macos-{did}");
            }
            let b = CFUUIDGetUUIDBytes(uuid);
            CFRelease(uuid);
            format!(
                "macos-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
                b.byte0, b.byte1, b.byte2, b.byte3, b.byte4, b.byte5, b.byte6, b.byte7, b.byte8, b.byte9, b.byte10, b.byte11, b.byte12, b.byte13, b.byte14, b.byte15
            )
        }
    }

    pub fn monitors() -> Vec<MonitorInfo> {
        // SAFETY: CoreGraphics/CoreFoundation display queries; any owned CF/CGDisplayMode objects are released.
        unsafe {
            let mut count = 0u32;
            if CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) != 0 || count == 0 {
                return Vec::new();
            }
            let mut ids = vec![0 as CGDirectDisplayID; count as usize];
            if CGGetActiveDisplayList(count, ids.as_mut_ptr(), &mut count) != 0 {
                return Vec::new();
            }
            ids.truncate(count as usize);
            let main = CGMainDisplayID();
            let mut out = Vec::with_capacity(ids.len());
            for (i, &did) in ids.iter().enumerate() {
                let bounds = CGDisplayBounds(did);
                let logical_x = bounds.origin.x.round() as i32;
                let logical_y = bounds.origin.y.round() as i32;
                let logical_width = bounds.size.width.round().max(0.0) as u32;
                let logical_height = bounds.size.height.round().max(0.0) as u32;
                let mode = CGDisplayCopyDisplayMode(did);
                let (width, height) = if !mode.is_null() {
                    let w = CGDisplayModeGetPixelWidth(mode) as u32;
                    let h = CGDisplayModeGetPixelHeight(mode) as u32;
                    CGDisplayModeRelease(mode);
                    (w, h)
                } else {
                    (CGDisplayPixelsWide(did) as u32, CGDisplayPixelsHigh(did) as u32)
                };
                if width == 0 && logical_width == 0 {
                    continue;
                }
                let scale = if logical_width > 0 && width > 0 { f64::from(width) / f64::from(logical_width) } else { 1.0 };
                out.push(MonitorInfo {
                    id: display_id_uuid(did),
                    name: format!("Display {}", i + 1),
                    description: None,
                    x: (f64::from(logical_x) * scale).round() as i32,
                    y: (f64::from(logical_y) * scale).round() as i32,
                    width: width.max(logical_width),
                    height: height.max(logical_height),
                    logical_x,
                    logical_y,
                    logical_width,
                    logical_height,
                    scale,
                    primary: did == main,
                });
            }
            out
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod x11 {
    use super::MonitorInfo;
    use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
    use std::sync::atomic::{AtomicBool, Ordering};
    use x11_dl::{xlib, xrandr};

    unsafe extern "C" fn ignore_error(_: *mut xlib::Display, _: *mut xlib::XErrorEvent) -> c_int {
        0
    }

    /// Set when the X server went away under a connection opened with `survive_exit`.
    static LOST: AtomicBool = AtomicBool::new(false);

    /// The X server (XWayland) closed the connection: make no more calls on it.
    pub fn lost() -> bool {
        LOST.load(Ordering::Relaxed)
    }

    unsafe extern "C" fn ignore_io_error(_: *mut xlib::Display) -> c_int {
        0
    }

    /// Called by Xlib in place of `exit()` when the connection breaks.
    unsafe extern "C" fn connection_lost(_: *mut xlib::Display, _: *mut c_void) {
        LOST.store(true, Ordering::Relaxed);
    }

    /// `void XSetIOErrorExitHandler(Display*, XIOErrorExitHandler, void*)`, libX11 1.7 (2020) and later.
    type SetIoErrorExitHandler = unsafe extern "C" fn(*mut xlib::Display, Option<unsafe extern "C" fn(*mut xlib::Display, *mut c_void)>, *mut c_void);

    /// `XSetIOErrorExitHandler` from the libX11 x11-dl loaded (it asks for the same names), or None on an older one.
    fn io_error_exit_setter() -> Option<SetIoErrorExitHandler> {
        for name in [c"libX11.so.6", c"libX11.so"] {
            // SAFETY: NUL-terminated literals; RTLD_NOLOAD only finds a library already loaded and never runs new
            // code. The handle is kept open, like x11-dl's own, so the function stays valid.
            unsafe {
                let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
                if handle.is_null() {
                    continue;
                }
                let sym = libc::dlsym(handle, c"XSetIOErrorExitHandler".as_ptr());
                if !sym.is_null() {
                    return Some(std::mem::transmute::<*mut c_void, SetIoErrorExitHandler>(sym));
                }
            }
        }
        None
    }

    /// A connection to the X server (libX11 and libXrandr loaded at run time).
    pub struct Conn {
        pub(crate) lib: xlib::Xlib,
        pub(crate) xrandr: Option<xrandr::Xrandr>,
        pub(crate) display: *mut xlib::Display,
        active: xlib::Atom,
        pid: xlib::Atom,
        clients: xlib::Atom,
    }

    impl Conn {
        /// Opens `$DISPLAY`. With `survive_exit` (Elite Nexus itself on Wayland, the display XWayland's), a broken
        /// connection must not end the program: Xlib's default on a lost server is `exit()`, which libX11 1.7 and later
        /// let a program replace. Without that function, None: the overlay then can't tell, as before XWayland was asked.
        pub fn open(survive_exit: bool) -> Option<Conn> {
            let lib = xlib::Xlib::open().ok()?;
            let xrandr = xrandr::Xrandr::open().ok();
            let set_exit = if survive_exit { Some(io_error_exit_setter()?) } else { None };
            // SAFETY: a NULL name opens $DISPLAY; the atom names are NUL-terminated literals; the exit handler matches
            // XIOErrorExitHandler and only stores a flag.
            unsafe {
                let display = (lib.XOpenDisplay)(std::ptr::null());
                if display.is_null() {
                    return None;
                }
                if let Some(set_exit) = set_exit {
                    set_exit(display, Some(connection_lost), std::ptr::null_mut());
                    // Xlib calls the I/O error handler, then the exit handler: one that returns leaves the choice to
                    // the exit handler. Only this connection has one; any other still exits, as by default.
                    (lib.XSetIOErrorHandler)(Some(ignore_io_error));
                }
                let active = (lib.XInternAtom)(display, c"_NET_ACTIVE_WINDOW".as_ptr(), xlib::False);
                let pid = (lib.XInternAtom)(display, c"_NET_WM_PID".as_ptr(), xlib::False);
                let clients = (lib.XInternAtom)(display, c"_NET_CLIENT_LIST".as_ptr(), xlib::False);
                Some(Conn { lib, xrandr, display, active, pid, clients })
            }
        }

        /// Connected monitors with active CRTCs via XRandR.
        pub fn monitors(&self) -> Vec<MonitorInfo> {
            let Some(xr) = &self.xrandr else { return Vec::new() };
            // SAFETY: `self.display` is open while `self` lives; `catch` absorbs X11 protocol errors and all XRandR
            // structs returned non-null are freed via their `XRRFree*` functions.
            unsafe {
                self.catch(|| {
                    let root = (self.lib.XDefaultRootWindow)(self.display);
                    let primary = (xr.XRRGetOutputPrimary)(self.display, root);
                    let res = (xr.XRRGetScreenResourcesCurrent)(self.display, root);
                    if res.is_null() {
                        return Vec::new();
                    }
                    let noutput = (*res).noutput.max(0) as usize;
                    let outputs = if noutput > 0 && !(*res).outputs.is_null() { std::slice::from_raw_parts((*res).outputs, noutput) } else { &[] };
                    let mut list = Vec::with_capacity(outputs.len());
                    for &out_id in outputs {
                        let info = (xr.XRRGetOutputInfo)(self.display, res, out_id);
                        if info.is_null() {
                            continue;
                        }
                        if (*info).connection == xrandr::RR_Connected as xrandr::Connection && (*info).crtc != 0 {
                            let crtc = (xr.XRRGetCrtcInfo)(self.display, res, (*info).crtc);
                            if !crtc.is_null() {
                                let (x, y, width, height) = ((*crtc).x, (*crtc).y, (*crtc).width, (*crtc).height);
                                if width > 0 && height > 0 {
                                    let name = if !(*info).name.is_null() && (*info).nameLen > 0 {
                                        let bytes = std::slice::from_raw_parts((*info).name.cast::<u8>(), (*info).nameLen as usize);
                                        String::from_utf8_lossy(bytes).into_owned()
                                    } else {
                                        String::new()
                                    };
                                    let id = if !name.is_empty() { name.clone() } else { format!("x11-{out_id}") };
                                    list.push(MonitorInfo {
                                        id,
                                        name,
                                        description: None,
                                        x,
                                        y,
                                        width,
                                        height,
                                        logical_x: x,
                                        logical_y: y,
                                        logical_width: width,
                                        logical_height: height,
                                        scale: 1.0,
                                        primary: out_id == primary,
                                    });
                                }
                                (xr.XRRFreeCrtcInfo)(crtc);
                            }
                        }
                        (xr.XRRFreeOutputInfo)(info);
                    }
                    (xr.XRRFreeScreenResources)(res);
                    list
                })
            }
        }

        /// Runs `f` with a no-op X error handler so a window closing mid-query never triggers Xlib's fatal default
        /// handler when Elite Nexus runs natively on Wayland (where winit's X11 backend isn't active).
        unsafe fn catch<T>(&self, f: impl FnOnce() -> T) -> T {
            // SAFETY: swaps the Xlib error handler on the UI thread around `f`, flushes errors with XSync, and
            // restores the previous handler before returning.
            unsafe {
                let prev = (self.lib.XSetErrorHandler)(Some(ignore_error));
                let out = f();
                (self.lib.XSync)(self.display, xlib::False);
                (self.lib.XSetErrorHandler)(prev);
                out
            }
        }

        /// The window in front is the game's (by WM_CLASS) or Elite Nexus's (by its process or Wayland focus).
        pub fn game_in_front(&self, wayland: bool, game_running: bool, own_focused: bool) -> Option<bool> {
            // SAFETY: the display is open while `self` lives; `catch` absorbs errors from windows closing mid-query.
            unsafe {
                self.catch(|| {
                    let root = (self.lib.XDefaultRootWindow)(self.display);
                    let win = self.property(root, self.active, xlib::XA_WINDOW)?;
                    if win == 0 {
                        let game_on_x11 = wayland && game_running && self.has_game_window(root);
                        return active_verdict(true, false, wayland, game_running, game_on_x11, own_focused);
                    }
                    let is_us = self.property(win, self.pid, xlib::XA_CARDINAL) == Some(std::process::id() as c_ulong);
                    let is_them = is_us || self.is_game_window(win);
                    active_verdict(false, is_them, wayland, game_running, false, own_focused)
                })
            }
        }

        /// Hotkeys require the game's own X11 window. Overlay focus is intentionally broader.
        #[cfg(voice_commands)]
        pub(crate) fn game_has_focus(&self) -> bool {
            // SAFETY: this connection belongs to the hotkey thread on a native X11 desktop.
            unsafe {
                let root = (self.lib.XDefaultRootWindow)(self.display);
                self.property(root, self.active, xlib::XA_WINDOW)
                    .is_some_and(|win| win != 0 && self.is_game_window(win))
            }
        }

        /// Whether `win`'s `WM_CLASS` identifies Elite Dangerous.
        unsafe fn is_game_window(&self, win: c_ulong) -> bool {
            let mut hint = xlib::XClassHint { res_name: std::ptr::null_mut(), res_class: std::ptr::null_mut() };
            // SAFETY: `win` is an X11 window ID and `hint` is a local; returned strings are freed with XFree.
            unsafe {
                if (self.lib.XGetClassHint)(self.display, win, &mut hint) == 0 {
                    return false;
                }
                let text = |p: *mut c_char| if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().to_ascii_lowercase() };
                let (name, class) = (text(hint.res_name), text(hint.res_class));
                for p in [hint.res_name, hint.res_class] {
                    if !p.is_null() {
                        (self.lib.XFree)(p.cast());
                    }
                }
                is_game(&name) || is_game(&class)
            }
        }

        /// Whether any top-level X11/XWayland window belongs to the game.
        unsafe fn has_game_window(&self, root: c_ulong) -> bool {
            let (mut actual, mut format, mut items, mut after, mut data) = (0, 0, 0, 0, std::ptr::null_mut());
            // SAFETY: every out-pointer points at a local; `data` holds `items` `c_ulong` window IDs when `format == 32`
            // and is freed with XFree.
            unsafe {
                let status = (self.lib.XGetWindowProperty)(self.display, root, self.clients, 0, 1024, xlib::False, xlib::XA_WINDOW, &mut actual, &mut format, &mut items, &mut after, &mut data);
                let found = if status == 0 && !data.is_null() && items > 0 && format == 32 {
                    let list = std::slice::from_raw_parts(data as *const c_ulong, items as usize);
                    list.iter().copied().any(|w| w != 0 && self.is_game_window(w))
                } else {
                    false
                };
                if !data.is_null() {
                    (self.lib.XFree)(data.cast());
                }
                found
            }
        }

        /// A compositing manager runs on the default screen: it owns the `_NET_WM_CM_S<screen>` selection. True when
        /// that can't be asked.
        pub fn composited(&self) -> bool {
            // SAFETY: the display is open while `self` lives; the atom's name is a NUL-terminated local that outlives
            // the call.
            unsafe {
                let screen = (self.lib.XDefaultScreen)(self.display);
                let Ok(name) = std::ffi::CString::new(format!("_NET_WM_CM_S{screen}")) else { return true };
                let atom = (self.lib.XInternAtom)(self.display, name.as_ptr(), xlib::False);
                atom == 0 || (self.lib.XGetSelectionOwner)(self.display, atom) != 0
            }
        }

        /// The first item of a 32-bit window property (a window id, a number).
        unsafe fn property(&self, win: c_ulong, prop: xlib::Atom, kind: xlib::Atom) -> Option<c_ulong> {
            let (mut actual, mut format, mut items, mut after, mut data) = (0, 0, 0, 0, std::ptr::null_mut());
            // SAFETY: every out-pointer points at a local; the data is freed below.
            unsafe {
                let status = (self.lib.XGetWindowProperty)(self.display, win, prop, 0, 1, xlib::False, kind, &mut actual, &mut format, &mut items, &mut after, &mut data);
                let value = (status == 0 && !data.is_null() && items > 0 && format == 32).then(|| *(data as *const c_ulong));
                if !data.is_null() {
                    (self.lib.XFree)(data.cast());
                }
                value
            }
        }
    }

    impl Drop for Conn {
        fn drop(&mut self) {
            // SAFETY: opened in `open`, closed once.
            unsafe { (self.lib.XCloseDisplay)(self.display) };
        }
    }

    /// Decides whether Elite Nexus or the game is in front from X11's `_NET_ACTIVE_WINDOW` plus Wayland context.
    fn active_verdict(active_is_zero: bool, active_is_us_or_game: bool, wayland: bool, game_running: bool, game_on_x11: bool, own_focused: bool) -> Option<bool> {
        if !active_is_zero {
            return Some(active_is_us_or_game);
        }
        if !wayland {
            // Pure X11: transient gap between two windows during Alt+Tab.
            return None;
        }
        if own_focused {
            return Some(true);
        }
        if !game_running || game_on_x11 {
            // A native Wayland window other than Elite Nexus has focus, and the game isn't running or lives in XWayland.
            Some(false)
        } else {
            // The game is running without an XWayland window (e.g. Proton's native Wayland driver), so the focused
            // native Wayland window may be the game.
            None
        }
    }

    /// Elite Dangerous under Proton (`steam_app_359320`) or Wine (`elitedangerous64.exe`).
    fn is_game(s: &str) -> bool {
        s.contains("elitedangerous") || s == "steam_app_359320"
    }

    #[cfg(test)]
    mod tests {
        use super::{active_verdict, is_game};

        #[test]
        fn the_game_by_its_window_class() {
            assert!(is_game("steam_app_359320"));
            assert!(is_game("elitedangerous64.exe"));
            assert!(!is_game("steam"));
        }

        #[test]
        fn active_window_verdict_handles_wayland_and_xwayland() {
            // Pure X11: zero active window is a transient Alt+Tab gap.
            assert_eq!(active_verdict(true, false, false, true, false, false), None);
            // Non-zero active window settles the answer directly.
            assert_eq!(active_verdict(false, true, true, true, true, false), Some(true));
            assert_eq!(active_verdict(false, false, true, true, false, false), Some(false));
            // Wayland with XWayland game while user switches to a native Wayland browser.
            assert_eq!(active_verdict(true, false, true, true, true, false), Some(false));
            // Wayland with game not running and a native Wayland window focused.
            assert_eq!(active_verdict(true, false, true, false, false, false), Some(false));
            // Wayland with native Wayland Proton game and a native Wayland window focused.
            assert_eq!(active_verdict(true, false, true, true, false, false), None);
            // Elite Nexus itself is focused natively on Wayland.
            assert_eq!(active_verdict(true, false, true, true, true, true), Some(true));
        }
    }
}
