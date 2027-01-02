use super::{Context, OVERLAY_COUNT};
use crate::macos::{reduce_transparency, FrostedView};
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSColor, NSFloatingWindowLevel, NSWindow, NSWindowCollectionBehavior as Behavior,
};
use std::cell::RefCell;

fn window(title: &str) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
    app.windows()
        .iter()
        .find(|w| w.title().to_string() == title)
}

#[derive(Default)]
pub(super) struct Backdrop {
    views: [RefCell<Option<FrostedView>>; OVERLAY_COUNT],
    blur: bool,
}

impl Backdrop {
    pub(super) fn set_blur(&mut self, requested: bool) -> bool {
        let blur = requested && !reduce_transparency();
        std::mem::replace(&mut self.blur, blur) != blur
    }

    pub(super) fn hide(&self, active: [bool; OVERLAY_COUNT]) {
        for (view, show) in self.views.iter().zip(active) {
            if !show {
                view.take();
            }
        }
    }

    pub(super) fn prepare(&self, ctx: &Context, index: usize, scale: f32, title: &str) -> bool {
        let Some(window) = window(title) else {
            ctx.request_repaint();
            return false;
        };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(Behavior::CanJoinAllSpaces | Behavior::FullScreenAuxiliary);
        if index == OVERLAY_COUNT {
            window.setIgnoresMouseEvents(true);
            return true;
        }
        self.views[index].take();
        // Both lyric surfaces are transparent right up to the glyphs.
        if index == 0
            || !self.blur
            || std::env::var("AURALIS_BACKDROP").as_deref() == Ok("transparent")
        {
            return true;
        }
        let Some(content) = window.contentView() else {
            return false;
        };
        let view = FrostedView::behind(&content);
        if let Some(effect) = &view {
            let radius = if index == 1 {
                f64::from(24. * scale * ctx.zoom_factor())
            } else {
                content.frame().size.height * 0.5
            };
            effect.round(radius);
        }
        self.views[index].replace(view);
        true
    }
}

#[cfg(debug_assertions)]
pub(super) fn cockpit_flags() -> &'static str {
    if window(super::cockpit::TITLE)
        .is_some_and(|w| w.level() >= NSFloatingWindowLevel && w.ignoresMouseEvents())
    {
        "ok"
    } else {
        "missing floating level or mouse passthrough"
    }
}
