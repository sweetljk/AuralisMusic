//! Native display and font integration. AppKit uses points with the origin at
//! the bottom left of the primary display. egui uses top-left logical points.
use eframe::egui::{pos2, vec2, Context, FontData, FontDefinitions, Pos2, Rect};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSScreen};
use std::sync::Arc;

/// Show the original multiscale alpha image in the running app's Dock tile.
/// This changes only our tile, never the user's Dock or installed bundle.
pub fn install_dock_icon(mtm: MainThreadMarker) {
    use objc2::AnyThread;
    use objc2_app_kit::{NSApplication, NSImage, NSImageView};
    use objc2_foundation::{NSBundle, NSString};

    let image = NSBundle::mainBundle()
        .pathForResource_ofType(
            Some(&NSString::from_str(crate::APP_NAME)),
            Some(&NSString::from_str("icns")),
        )
        .and_then(|path| NSImage::initWithContentsOfFile(NSImage::alloc(), &path));
    if let Some(image) = image {
        let tile = NSApplication::sharedApplication(mtm).dockTile();
        let view = NSImageView::imageViewWithImage(&image, mtm);
        view.setFrameSize(tile.size());
        tile.setContentView(Some(&view));
        tile.display();
    }
}

pub fn fonts(fonts: &mut FontDefinitions) {
    // System font collections can be optional downloads. Validate both the
    // face and a representative glyph before passing any of them to egui.
    use ab_glyph::{Font, FontRef};
    for (name, file, glyph) in [
        ("kr", "AppleSDGothicNeo.ttc", '한'),
        ("symbols", "Apple Symbols.ttf", '♪'),
    ] {
        let Some(bytes) = [
            "/System/Library/Fonts",
            "/System/Library/Fonts/Supplemental",
        ]
        .iter()
        .find_map(|dir| std::fs::read(std::path::Path::new(dir).join(file)).ok()) else {
            continue;
        };
        if FontRef::try_from_slice(&bytes).is_ok_and(|font| font.glyph_id(glyph).0 != 0) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
        }
    }
}

fn displays(ctx: &Context) -> Vec<Rect> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Vec::new();
    };
    let screens = NSScreen::screens(mtm);
    let Some(main) = screens.firstObject() else {
        return Vec::new();
    };
    let primary = main.frame();
    let top = primary.origin.y + primary.size.height;
    let factor =
        ctx.input(|i| i.viewport().native_pixels_per_point.unwrap_or(1.)) / ctx.pixels_per_point();
    screens
        .iter()
        .map(|screen| {
            // Leave room for the menu bar, camera housing and Dock.
            let frame = screen.visibleFrame();
            let origin = pos2(
                frame.origin.x as f32,
                (top - frame.origin.y - frame.size.height) as f32,
            );
            let size = vec2(frame.size.width as f32, frame.size.height as f32);
            Rect::from_min_size(origin * factor, size * factor)
        })
        .filter(|r| r.is_positive())
        .collect()
}

fn fallback(ctx: &Context) -> Rect {
    Rect::from_min_size(
        Pos2::ZERO,
        ctx.input(|i| i.viewport().monitor_size.unwrap_or(vec2(1280., 800.))),
    )
}

pub fn bounds(ctx: &Context) -> Rect {
    displays(ctx)
        .into_iter()
        .reduce(Rect::union)
        .unwrap_or_else(|| fallback(ctx))
}

pub fn monitor(ctx: &Context, previous: Option<Rect>) -> Rect {
    let center = ctx
        .input(|i| {
            let v = i.viewport();
            v.outer_rect
                .filter(|r| !v.minimized.unwrap_or(false) && r.is_positive())
        })
        .or(previous)
        .map_or(Pos2::ZERO, |r| r.center());
    displays(ctx)
        .into_iter()
        .min_by(|a, b| {
            a.distance_sq_to_pos(center)
                .total_cmp(&b.distance_sq_to_pos(center))
        })
        .unwrap_or_else(|| fallback(ctx))
}

// Only motion deltas matter. Keep them in AppKit points when the pointer
// crosses displays with different backing scales.
pub fn cursor() -> Option<Pos2> {
    MainThreadMarker::new()?;
    let point = NSEvent::mouseLocation();
    Some(pos2(point.x as f32, -point.y as f32))
}

use objc2::{rc::Retained, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode, NSWorkspace,
};

pub fn reduce_transparency() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency()
}

pub fn increase_contrast() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
}

/// A native backdrop behind the OpenGL surface. No screen recording is involved.
pub struct FrostedView(Retained<NSVisualEffectView>);

impl FrostedView {
    pub fn behind(content: &NSView) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: The window owns its content view and parent. We query and
        // attach a sibling on the AppKit thread while holding both views.
        let parent = unsafe { content.superview()? };
        let view =
            NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), content.frame());
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        view.setMaterial(NSVisualEffectMaterial::HUDWindow);
        view.setState(NSVisualEffectState::Active);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.setWantsLayer(true);
        view.layer()?.setMasksToBounds(true);
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(content));
        Some(Self(view))
    }

    pub fn round(&self, radius: f64) {
        if let Some(layer) = self.0.layer() {
            if (layer.cornerRadius() - radius).abs() > 0.01 {
                layer.setCornerRadius(radius);
            }
        }
    }
}

impl Drop for FrostedView {
    fn drop(&mut self) {
        self.0.removeFromSuperview();
    }
}
