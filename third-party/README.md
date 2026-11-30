# winit 0.30.13 Windows DPI backport

This copy is from winit 0.30.13 (release commit e9809ef), under its original
Apache-2.0 license. Only the Windows event loop and its utility module are
patched. On Windows 11, trust the window rectangle supplied by the OS. On
earlier or unknown versions, retain the original sizing path. The version
probe passes the structure size to RtlGetVersion.

Upstream fix: https://github.com/rust-windowing/winit/pull/4341
Adaptation for 0.30: https://github.com/rust-windowing/winit/pull/4637
Remove the Cargo patch when a compatible upstream release includes the fix.

Local Wayland patches in `src/platform_impl/linux/wayland/`:
- `xdg-toplevel-icon-v1` window icon support (`types/xdg_toplevel_icon.rs`, `window/`) so Wayland taskbars supporting it show the app icon without requiring a `.desktop` entry first.
- `wlr-layer-shell` (`zwlr_layer_shell_v1`) support for always-on-top undecorated overlay windows (`state.rs`, `window/`, `seat/pointer/`, `output.rs`), falling back to standard `xdg_toplevel` when the compositor does not advertise the protocol.

Local X11 patch in `src/platform_impl/linux/x11/`:
- `override_redirect` with pointer-delta dragging for undecorated always-on-top notification overlay windows (`window.rs`, `event_processor.rs`), so they stay above fullscreen/borderless windows on X11 and XWayland without window-manager interference.
