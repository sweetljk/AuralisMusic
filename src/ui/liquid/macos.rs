use super::Background;
use crate::macos::{reduce_transparency, FrostedView};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::NSView;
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
        MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(handle) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: The live winit window supplies its NSView on the AppKit
        // thread. Retain it for the UI lifetime and release it in on_exit.
        unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) }
    })();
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

    pub(in crate::ui) fn apply(&mut self, size: [u32; 2], radius: f32, scale: f32) -> Background {
        let blend = self.can_blend();
        if size.contains(&0) || !blend {
            self.backdrop = None;
            return if blend {
                Background::Translucent
            } else {
                Background::Opaque
            };
        }
        if self.backdrop.is_none() {
            self.backdrop = self.view.as_deref().and_then(FrostedView::behind);
        }
        if let Some(view) = &self.backdrop {
            view.round(f64::from(radius / scale.max(1.)));
            if objc2_app_kit::NSWorkspace::sharedWorkspace()
                .accessibilityDisplayShouldIncreaseContrast()
            {
                Background::LegacyBlur
            } else {
                Background::Desktop
            }
        } else {
            Background::Translucent
        }
    }
}
