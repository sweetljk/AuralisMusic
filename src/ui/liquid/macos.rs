use super::Background;
use crate::macos::{reduce_transparency, FrostedView};
use crate::model::Settings;
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{NSColor, NSView};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Default)]
pub(in crate::ui) struct PlayerWindow {
    backdrop: Option<FrostedView>,
    view: Option<Retained<NSView>>,
    opaque: bool,
}

pub(in crate::ui) fn window_handle(cc: &eframe::CreationContext<'_>) -> PlayerWindow {
    let mode = std::env::var("AURALIS_BACKDROP").unwrap_or_default();
    let view = (|| {
        crate::macos::install_dock_icon(MainThreadMarker::new()?);
        let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: The live winit window supplies its NSView on the AppKit
        // thread. Retain it for the UI lifetime and release it in on_exit.
        unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }
    })();
    // Keep the OpenGL surface's per-pixel alpha all the way to WindowServer.
    // Lowering the whole window's alpha would fade the artwork and text too.
    if let Some(window) = view.as_ref().and_then(|v| v.window()) {
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
    }
    PlayerWindow {
        view: if mode == "transparent" { None } else { view },
        opaque: mode == "opaque",
        backdrop: None,
    }
}

impl PlayerWindow {
    pub(in crate::ui) fn can_blend(&self) -> bool {
        !self.opaque && !reduce_transparency()
    }

    #[cfg(debug_assertions)]
    pub(in crate::ui) fn blur_matches(&self, requested: bool) -> bool {
        self.backdrop.is_some() == (requested && self.view.is_some() && self.can_blend())
    }

    pub(in crate::ui) fn transmission(&self, prefs: &Settings) -> f32 {
        if crate::macos::increase_contrast() {
            prefs.player_transparency.min(0.35)
        } else {
            prefs.player_transparency
        }
    }

    pub(in crate::ui) fn apply(
        &mut self,
        size: [u32; 2],
        radius: f32,
        scale: f32,
        prefs: &Settings,
    ) -> Background {
        if !self.can_blend() {
            self.backdrop = None;
            return Background::Opaque;
        }
        // HUDWindow adds its own milky fill even behind fully transparent
        // pixels. Remove the native view entirely for clear glass.
        if size.contains(&0) || !prefs.system_blur {
            self.backdrop = None;
        } else if self.backdrop.is_none() {
            self.backdrop = self.view.as_deref().and_then(FrostedView::behind);
        }
        if let Some(view) = &self.backdrop {
            view.round(f64::from(radius / scale.max(1.)));
        }
        Background::ClearGlass((self.transmission(prefs) * 255.).round() as u8)
    }
}
