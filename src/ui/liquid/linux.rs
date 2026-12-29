//! Keep the main visual unchanged across themes. Only the glass theme asks
//! the compositor for a blur, clipped to the inside of the player.
use super::Background;
use crate::linux::{composited, rounded_region, with_display};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    protocol::xproto::{Atom, AtomEnum, ConnectionExt, PropMode, Window},
    wrapper::ConnectionExt as _,
};

#[path = "wayland.rs"]
mod wayland;

#[derive(Default)]
pub(in crate::ui) struct PlayerWindow {
    backend: Option<Backend>,
    opaque: bool,
    previous: Option<Region>,
}

enum Backend {
    X11(X11),
    Wayland(Box<wayland::Blur>),
}

#[derive(Clone, Copy, PartialEq)]
struct Region {
    size: [u32; 2],
    radius: f32,
}

impl Region {
    fn new(size: [u32; 2], radius: f32, scale: f32) -> Option<Self> {
        if size.contains(&0) {
            return None;
        }
        // X11 uses physical pixels. Wayland regions are surface-local,
        // independent of both the GL buffer resolution and egui zoom.
        let scale = scale.max(0.1);
        Some(Self {
            size: size.map(|v| (v as f32 / scale).round().max(1.) as u32),
            radius: radius / scale,
        })
    }
    fn spans(self) -> Vec<u32> {
        rounded_region(self.size, self.radius)
    }
}

pub(in crate::ui) fn window_handle(cc: &eframe::CreationContext<'_>) -> PlayerWindow {
    let mode = std::env::var("AURALIS_BACKDROP").unwrap_or_default();
    let handle = cc.window_handle().ok().map(|h| h.as_raw());
    let xid = match handle {
        Some(RawWindowHandle::Xlib(x)) => x.window.try_into().ok(),
        Some(RawWindowHandle::Xcb(x)) => Some(x.window.get()),
        _ => None,
    };
    // Even with a compositor the GL driver may have selected an RGB-only
    // visual. Don't paint transparent corners into a window that ignores alpha.
    let opaque = mode == "opaque"
        || xid.is_some_and(|window| {
            with_display(|c, _| Some(c.get_geometry(window).ok()?.reply().ok()?.depth != 32))
                .unwrap_or(false)
        });
    let backend = if opaque || mode == "transparent" {
        None
    } else if let Some(window) = xid {
        X11::new(window).map(Backend::X11)
    } else {
        wayland::Blur::new(cc).map(|w| Backend::Wayland(Box::new(w)))
    };
    PlayerWindow {
        backend,
        opaque,
        previous: None,
    }
}

impl PlayerWindow {
    pub(in crate::ui) fn can_blend(&self) -> bool {
        !self.opaque && composited()
    }

    pub(in crate::ui) fn apply(&mut self, size: [u32; 2], radius: f32, scale: f32) -> Background {
        let blend = self.can_blend();
        let region = match &self.backend {
            Some(Backend::X11(_)) if blend => Region::new(size, radius, 1.),
            Some(Backend::Wayland(_)) if blend => Region::new(size, radius, scale),
            _ => None,
        };
        if self.previous != region {
            match &mut self.backend {
                Some(Backend::X11(x)) => x.update(region),
                Some(Backend::Wayland(w)) => w.update(region),
                None => {}
            }
            self.previous = region;
        }
        match &mut self.backend {
            _ if !blend => Background::Opaque,
            Some(Backend::X11(x)) => {
                if x.kwin() {
                    Background::LegacyBlur
                } else {
                    Background::Translucent
                }
            }
            Some(Backend::Wayland(w)) => w.background(),
            None => Background::Translucent,
        }
    }
}

struct X11 {
    window: Window,
    blur: Atom,
    running: Atom,
    last: Option<(Instant, bool)>,
}

impl X11 {
    fn new(window: Window) -> Option<Self> {
        with_display(|c, _| {
            let atom = |s| Some(c.intern_atom(false, s).ok()?.reply().ok()?.atom);
            Some(Self {
                window,
                blur: atom(b"_KDE_NET_WM_BLUR_BEHIND_REGION")?,
                running: atom(b"KWIN_RUNNING")?,
                last: None,
            })
        })
    }

    fn update(&self, region: Option<Region>) {
        with_display(|c, _| {
            if let Some(region) = region {
                c.change_property32(
                    PropMode::REPLACE,
                    self.window,
                    self.blur,
                    AtomEnum::CARDINAL,
                    &region.spans(),
                )
                .ok()?;
            } else {
                c.delete_property(self.window, self.blur).ok()?;
            }
            c.flush().ok()
        });
    }

    fn kwin(&mut self) -> bool {
        if let Some((when, active)) = self.last {
            if when.elapsed() < Duration::from_secs(2) {
                return active;
            }
        }
        // Setting a property succeeds on every X server, including ones
        // where no effect interprets it. Prefer a stronger tint there.
        let active = with_display(|c, root| {
            let present = |atom: Atom| {
                Some(
                    c.get_property(false, root, atom, AtomEnum::ANY, 0, 1)
                        .ok()?
                        .reply()
                        .ok()?
                        .type_
                        != x11rb::NONE,
                )
            };
            Some(present(self.blur)? || present(self.running)?)
        })
        .unwrap_or(false);
        self.last = Some((Instant::now(), active));
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blur_region_matches_surface_coordinates() {
        let x11 = Region::new([1200, 900], 45., 1.).unwrap();
        let wayland = Region::new([1200, 900], 45., 1.5).unwrap();
        assert_eq!(x11.size, [1200, 900]);
        assert_eq!(wayland.size, [800, 600]);
        assert_eq!(wayland.radius, 30.);
        assert_eq!(
            Region::new([1600, 900], 0., 1.25).unwrap().spans(),
            [0, 0, 1280, 720]
        );
        assert!(Region::new([0, 0], 0., 1.).is_none());
    }
}
