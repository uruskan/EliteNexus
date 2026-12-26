# winit 0.30.13 Windows DPI backport

This copy is from winit 0.30.13 (release commit e9809ef), under its original
Apache-2.0 license. Two things are patched: the Windows event loop and its
utility module (below), and the Wayland backend (at the end). On Windows 11, trust the window rectangle supplied by the OS. On
earlier or unknown versions, retain the original sizing path. The version
probe passes the structure size to RtlGetVersion.

Upstream fix: https://github.com/rust-windowing/winit/pull/4341
Adaptation for 0.30: https://github.com/rust-windowing/winit/pull/4637
Remove the Cargo patch when a compatible upstream release includes the fix.

Local Wayland patches in `src/platform_impl/linux/wayland/`:
- `wlr-layer-shell` (`zwlr_layer_shell_v1`) support for undecorated `AlwaysOnTop` overlay windows (`state.rs`, `window/`, `seat/pointer/`, `output.rs`), falling back to standard `xdg_toplevel` when the compositor does not advertise the protocol or when the app requests a normal window level; an optional `:<monitor_id>` suffix in `app_id` binds the layer surface to that `wl_output` while keeping stock `winit` API compatibility.
- Deduplicates initial `wl_output` additions in `WinitState::new_output` (`state.rs`).
- A layer surface the compositor closes before its first configure (no output to put it on) counts as configured for `Window::new`'s initial wait (`layer_closed` in `window/state.rs`, set in `state.rs`'s `LayerShellHandler::closed`), so creating the window can't block for good; the close still reaches the app as `CloseRequested`.

Local X11 patch in `src/platform_impl/linux/x11/`:
- Pointer-delta dragging (`has_focus()`, `drag_window()`, pointer motion handling) and root-coordinate `ConfigureNotify` handling for `override_redirect` windows requested via `with_override_redirect(true)` (`window.rs`, `event_processor.rs`), so X11 and XWayland overlays stay above fullscreen/borderless games and can still be dragged when unlocked.
