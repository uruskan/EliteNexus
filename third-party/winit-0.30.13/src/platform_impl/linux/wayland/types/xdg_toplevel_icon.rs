//! Handling of `xdg-toplevel-icon-v1` window icons.

use sctk::globals::GlobalData;
use sctk::reexports::client::globals::{BindError, GlobalList};
use sctk::reexports::client::protocol::wl_shm::Format;
use sctk::reexports::client::{delegate_dispatch, Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use sctk::shm::slot::{Buffer, SlotPool};
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1;
use wayland_protocols::xdg::toplevel_icon::v1::client::xdg_toplevel_icon_v1::XdgToplevelIconV1;

use crate::platform_impl::wayland::state::WinitState;
use crate::platform_impl::PlatformIcon;

#[derive(Debug, Clone)]
pub struct XdgToplevelIconManager {
    manager: XdgToplevelIconManagerV1,
}

impl XdgToplevelIconManager {
    pub fn new(
        globals: &GlobalList,
        queue_handle: &QueueHandle<WinitState>,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(queue_handle, 1..=1, GlobalData)?;
        Ok(Self { manager })
    }

    pub(crate) fn set_icon(
        &self,
        toplevel: &XdgToplevel,
        queue_handle: &QueueHandle<WinitState>,
        pool: &mut SlotPool,
        icon: Option<&PlatformIcon>,
    ) -> Option<Buffer> {
        let Some(icon) = icon.filter(|i| i.width > 0 && i.width == i.height) else {
            self.manager.set_icon(toplevel, None);
            return None;
        };
        let side = icon.width as i32;
        let (buffer, canvas) = pool
            .create_buffer(side, side, 4 * side, Format::Argb8888)
            .ok()?;

        for (canvas_chunk, rgba) in canvas.chunks_exact_mut(4).zip(icon.rgba.chunks_exact(4)) {
            // Wayland Argb8888 uses premultiplied alpha.
            let alpha = rgba[3] as f32 / 255.;
            let r = (rgba[0] as f32 * alpha) as u32;
            let g = (rgba[1] as f32 * alpha) as u32;
            let b = (rgba[2] as f32 * alpha) as u32;
            let color = ((rgba[3] as u32) << 24) + (r << 16) + (g << 8) + b;
            let array: &mut [u8; 4] = canvas_chunk.try_into().unwrap();
            *array = color.to_le_bytes();
        }

        let wl_icon = self.manager.create_icon(queue_handle, ());
        wl_icon.add_buffer(buffer.wl_buffer(), 1);
        self.manager.set_icon(toplevel, Some(&wl_icon));
        wl_icon.destroy();
        Some(buffer)
    }
}

impl Dispatch<XdgToplevelIconManagerV1, GlobalData, WinitState> for XdgToplevelIconManager {
    fn event(
        _: &mut WinitState,
        _: &XdgToplevelIconManagerV1,
        _: <XdgToplevelIconManagerV1 as Proxy>::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

impl Dispatch<XdgToplevelIconV1, (), WinitState> for XdgToplevelIconManager {
    fn event(
        _: &mut WinitState,
        _: &XdgToplevelIconV1,
        _: <XdgToplevelIconV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

delegate_dispatch!(WinitState: [XdgToplevelIconManagerV1: GlobalData] => XdgToplevelIconManager);
delegate_dispatch!(WinitState: [XdgToplevelIconV1: ()] => XdgToplevelIconManager);
