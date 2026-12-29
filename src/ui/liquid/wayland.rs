//! Native Wayland. Keep the host event loop in control of the display;
//! this private queue only handles the player's background-effect objects.
use super::{Background, Region};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::{
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry, wl_surface::WlSurface,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::{self as ext, ExtBackgroundEffectManagerV1 as Manager},
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1 as Effect,
};
use wayland_protocols_plasma::blur::client::{
    org_kde_kwin_blur::OrgKdeKwinBlur as KdeEffect,
    org_kde_kwin_blur_manager::OrgKdeKwinBlurManager as KdeManager,
};

#[derive(Default)]
struct Capabilities {
    blur: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Capabilities {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<Manager, ()> for Capabilities {
    fn event(
        state: &mut Self,
        _: &Manager,
        event: ext::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext::Event::Capabilities { flags } = event {
            let bits = match flags {
                WEnum::Value(value) => value.bits(),
                WEnum::Unknown(value) => value,
            };
            state.blur = bits & ext::Capability::Blur.bits() != 0;
        }
    }
}
delegate_noop!(Capabilities: WlCompositor);
delegate_noop!(Capabilities: WlRegion);
delegate_noop!(Capabilities: Effect);
delegate_noop!(Capabilities: KdeManager);
delegate_noop!(Capabilities: KdeEffect);

enum Protocol {
    Standard(Manager, Option<Effect>),
    Kde(KdeManager, Option<KdeEffect>),
}

pub(super) struct Blur {
    protocol: Protocol,
    compositor: WlCompositor,
    surface: WlSurface,
    caps: Capabilities,
    queue: EventQueue<Capabilities>,
}

impl Blur {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = cc.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(window) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: both handles are borrowed from the same eframe root window.
        // The guest backend never takes ownership of winit's display or surface.
        // Desktop::on_exit drops it before eframe tears down that window.
        let (backend, id) = unsafe {
            (
                Backend::from_foreign_display(display.display.as_ptr().cast()),
                ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()).ok()?,
            )
        };
        let conn = Connection::from_backend(backend);
        let surface = WlSurface::from_id(&conn, id).ok()?;
        let (globals, queue) = registry_queue_init::<Capabilities>(&conn).ok()?;
        let qh = queue.handle();
        // Bind at most one protocol, even if the compositor advertises both.
        let protocol = if let Ok(manager) = globals.bind::<Manager, _, _>(&qh, 1..=1, ()) {
            Protocol::Standard(manager, None)
        } else {
            Protocol::Kde(globals.bind(&qh, 1..=1, ()).ok()?, None)
        };
        let compositor = globals.bind(&qh, 1..=1, ()).ok()?;
        Some(Self {
            protocol,
            compositor,
            surface,
            queue,
            caps: Capabilities::default(),
        })
    }

    pub(super) fn update(&mut self, area: Option<Region>) {
        let qh = self.queue.handle();
        if let Some(area) = area {
            let region = self.compositor.create_region(&qh, ());
            for &[x, y, w, h] in area.spans().as_chunks::<4>().0 {
                region.add(x as i32, y as i32, w as i32, h as i32);
            }
            match &mut self.protocol {
                Protocol::Standard(manager, effect) => {
                    let blur = effect.get_or_insert_with(|| {
                        manager.get_background_effect(&self.surface, &qh, ())
                    });
                    blur.set_blur_region(Some(&region));
                }
                Protocol::Kde(manager, effect) => {
                    let blur = effect.get_or_insert_with(|| manager.create(&self.surface, &qh, ()));
                    blur.set_region(Some(&region));
                    blur.commit();
                }
            }
            region.destroy();
        } else {
            match &mut self.protocol {
                Protocol::Standard(_, effect) => {
                    if let Some(blur) = effect.take() {
                        blur.destroy();
                    }
                }
                Protocol::Kde(manager, effect) => {
                    if let Some(blur) = effect.take() {
                        manager.unset(&self.surface);
                        blur.release();
                    }
                }
            }
        }
        // winit will commit the surface together with this frame's GL buffer.
    }

    pub(super) fn background(&mut self) -> Background {
        let _ = self.queue.dispatch_pending(&mut self.caps);
        match self.protocol {
            Protocol::Standard(..) if self.caps.blur => Background::Desktop,
            Protocol::Kde(..) => Background::LegacyBlur,
            _ => Background::Translucent,
        }
    }
}

impl Drop for Blur {
    fn drop(&mut self) {
        self.update(None);
        if let Protocol::Standard(manager, _) = &self.protocol {
            manager.destroy();
        }
    }
}
