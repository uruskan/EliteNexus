# winit 0.30.13 local patches

This copy is from winit 0.30.13 (release commit e9809ef), under its original
Apache-2.0 license.

## Windows 11 DPI backport

The Windows event loop and its utility module are patched. On Windows 11, trust
the window rectangle supplied by the OS. On earlier or unknown versions, retain
the original sizing path. The version probe passes the structure size to
RtlGetVersion.

Upstream fix: https://github.com/rust-windowing/winit/pull/4341
Adaptation for 0.30: https://github.com/rust-windowing/winit/pull/4637
Remove the Cargo patch when a compatible upstream release includes the fix.

## Wayland window icon (`xdg-toplevel-icon-v1`)

The Linux Wayland backend binds `xdg_toplevel_icon_manager_v1` (optional,
falling back cleanly when unsupported) and implements `set_window_icon` so
windows display their icon on Wayland taskbars without requiring a `.desktop`
entry first.
