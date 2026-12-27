//! Winit handles alpha blending, window level and the X Shape input region.
//! Ask compatible compositors to blur only the rounded glass surface.
use super::*;
use crate::linux::{composited, with_display};
use std::{
    cell::Cell,
    sync::{Arc, OnceLock},
};
use x11rb::protocol::{
    shape::{ConnectionExt as _, SK, SO},
    xproto::{
        ChangeWindowAttributesAux, ClipOrdering, CreateWindowAux, MapState, Rectangle, WindowClass,
    },
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{
        Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, PropMode, Window,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

// Save only deliberate drags. Window managers can report transient frame
// coordinates while creating an overlay or changing the island's width.
#[derive(Default)]
pub(super) struct Drag {
    grip: Option<Vec2>,
}
impl Drag {
    pub(super) fn update(
        &mut self,
        ctx: &Context,
        hit: Hit,
        offset: Vec2,
        size: Vec2,
        desktop: Rect,
    ) -> Option<Pos2> {
        if !hit.dragging && !hit.stopped {
            self.grip = None;
            return None;
        }
        if hit.start || self.grip.is_none() {
            self.grip = ctx
                .input(|i| i.pointer.press_origin())
                .map(|p| p.to_vec2() - offset);
        }
        let grip = self.grip?;
        if hit.stopped {
            self.grip = None;
        }
        let pointer = crate::linux::cursor()? / ctx.pixels_per_point();
        let top_left =
            (pointer - grip - offset).clamp(desktop.min, (desktop.max - size).max(desktop.min));
        ctx.request_repaint_of(ViewportId::ROOT);
        Some(top_left + offset)
    }
}

// Weston reparents even borderless XWayland windows, paints a large
// rectangular shadow, and ignores the "above" hint. Show only our own
// overlays as unmanaged popups there. Other WMs keep normal stacking.
fn weston() -> bool {
    static WESTON: OnceLock<bool> = OnceLock::new();
    *WESTON.get_or_init(|| {
        with_display(|c, root| {
            let wm = c
                .get_property(
                    false,
                    root,
                    atom(c, "_NET_SUPPORTING_WM_CHECK")?,
                    AtomEnum::WINDOW,
                    0,
                    1,
                )
                .ok()?
                .reply()
                .ok()?
                .value32()?
                .next()?;
            let name = c
                .get_property(false, wm, atom(c, "_NET_WM_NAME")?, AtomEnum::ANY, 0, 64)
                .ok()?
                .reply()
                .ok()?;
            Some(name.value == b"Weston WM")
        })
        .unwrap_or(false)
    })
}

pub(super) fn overlay_builder(builder: ViewportBuilder) -> ViewportBuilder {
    if weston() {
        // Set override_redirect before mapping to avoid a flash of decoration.
        builder.with_visible(false)
    } else {
        builder
    }
}

// Weston remembers the redirect flag from the first time a window becomes
// a child of the root. Reattach the still-hidden viewport once so Weston
// observes the flag before winit maps it. Never touch the main window.
fn weston_popup(c: &RustConnection, root: Window, w: Window, x: i16, y: i16) -> Option<()> {
    let attr = c.get_window_attributes(w).ok()?.reply().ok()?;
    if attr.override_redirect || attr.map_state != MapState::UNMAPPED {
        return Some(());
    }
    let parent = c.generate_id().ok()?;
    c.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        parent,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )
    .ok()?
    .check()
    .ok()?;
    c.reparent_window(w, parent, 0, 0).ok()?.check().ok()?;
    c.change_window_attributes(w, &ChangeWindowAttributesAux::new().override_redirect(1))
        .ok()?;
    c.reparent_window(w, root, x, y).ok()?.check().ok()?;
    c.destroy_window(parent).ok()?;
    Some(())
}

// Avoid resending thousands of X Shape spans while a song is paused
// or only the text color is changing.
type MaskCache = Arc<parking_lot::Mutex<Option<Vec<Rectangle>>>>;

#[derive(Default)]
pub(super) struct Backdrop {
    retries: [Cell<u8>; OVERLAY_COUNT + 1],
    windows: [Cell<Option<Window>>; OVERLAY_COUNT + 1],
    masks: [MaskCache; OVERLAY_COUNT + 1],
}

fn atom(c: &RustConnection, name: &str) -> Option<Atom> {
    Some(
        c.intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

fn window(c: &RustConnection, root: Window, title: &str) -> Option<Window> {
    let pid = atom(c, "_NET_WM_PID")?;
    let name = atom(c, "_NET_WM_NAME")?;
    let list = c
        .get_property(
            false,
            root,
            atom(c, "_NET_CLIENT_LIST")?,
            AtomEnum::WINDOW,
            0,
            8192,
        )
        .ok()?
        .reply()
        .ok()?;
    let clients = list
        .value32()
        .filter(|_| !weston())
        .map(|v| v.collect::<Vec<_>>())
        .or_else(|| Some(c.query_tree(root).ok()?.reply().ok()?.children))?;
    // Restrict hints to the precise viewport in this process, even if the
    // user has two profiles running simultaneously.
    for w in clients.into_iter().rev() {
        let Ok(p) = c
            .get_property(false, w, pid, AtomEnum::CARDINAL, 0, 1)
            .ok()?
            .reply()
        else {
            continue;
        };
        if p.value32().and_then(|mut v| v.next()) != Some(std::process::id()) {
            continue;
        }
        let Ok(text) = c
            .get_property(false, w, name, AtomEnum::ANY, 0, 128)
            .ok()?
            .reply()
        else {
            continue;
        };
        if text.value == title.as_bytes() {
            return Some(w);
        }
    }
    None
}

fn rounded(width: u32, height: u32, radius: f32) -> Vec<u32> {
    let mut region = Vec::new();
    let r = radius.min(width.min(height) as f32 / 2.);
    for y in 0..height {
        let d = (r - (y.min(height - y - 1) as f32 + 0.5)).max(0.);
        let x = (r - (r * r - d * d).max(0.).sqrt()).round() as u32;
        if width > 2 * x {
            region.extend_from_slice(&[x, y, width - 2 * x, 1]);
        }
    }
    region
}
fn shape(c: &RustConnection, w: Window, rects: &[Rectangle]) -> Option<()> {
    c.shape_rectangles(
        SO::SET,
        SK::BOUNDING,
        ClipOrdering::YX_SORTED,
        w,
        0,
        0,
        rects,
    )
    .ok()?;
    c.flush().ok()
}

// The X Shape extension accepts rectangular scanline spans. Only read the
// alpha channel of this player's own glyphs, never the desktop underneath.
fn glyphs(frame: &ColorImage) -> Vec<Rectangle> {
    let mut rects = Vec::new();
    for (y, row) in frame.pixels.chunks_exact(frame.width()).enumerate() {
        let mut start = None;
        for (x, alpha) in row.iter().map(|p| p.a()).chain([0]).enumerate() {
            if alpha >= 42 {
                start.get_or_insert(x);
            } else if let Some(left) = start.take() {
                rects.push(Rectangle {
                    x: left as i16,
                    y: y as i16,
                    width: (x - left) as u16,
                    height: 1,
                });
            }
        }
    }
    rects
}

impl Backdrop {
    pub(super) fn clip_lyrics(&self, ctx: &Context, index: usize) {
        if composited() {
            return;
        }
        let Some(w) = self.windows[index].get() else {
            return;
        };
        let masks = self.masks[index].clone();
        let callback = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            if info.screen_size_px.contains(&0) {
                return;
            }
            let frame = painter.read_screen_rgba(info.screen_size_px);
            let area = glyphs(&frame);
            let mut last = masks.lock();
            let span = |r: &Rectangle| (r.x, r.y, r.width, r.height);
            let changed = last.as_ref().is_none_or(|old| {
                old.len() != area.len() || old.iter().map(span).ne(area.iter().map(span))
            });
            if changed && with_display(|c, _| shape(c, w, &area)).is_some() {
                *last = Some(area);
            }
        });
        ctx.layer_painter(LayerId::new(
            egui::Order::Foreground,
            Id::new("X11 lyric mask"),
        ))
        .add(egui::PaintCallback {
            rect: ctx.screen_rect(),
            callback: Arc::new(callback),
        });
    }

    // All compositor properties are scoped to the actual viewport. They go
    // away with the window, so there is no secondary native surface to hide.
    pub(super) fn hide(&self, _active: [bool; OVERLAY_COUNT]) {}
    pub(super) fn prepare(&self, ctx: &Context, index: usize, scale: f32, title: &str) -> bool {
        // Winit's X11 Window::title returns an empty string. Use the title
        // we assigned and allow the WM time to map the new child window.
        let alpha = composited();
        self.windows[index].set(None);
        *self.masks[index].lock() = None;
        let applied = with_display(|c, root| {
            let w = window(c, root, title)?;
            let geo = c.get_geometry(w).ok()?.reply().ok()?;
            if weston() {
                weston_popup(c, root, w, geo.x, geo.y)?;
            }
            let size = vec2(f32::from(geo.width), f32::from(geo.height));
            let state = atom(c, "_NET_WM_STATE")?;
            let msg = ClientMessageEvent::new(
                32,
                w,
                state,
                [
                    1,
                    atom(c, "_NET_WM_STATE_SKIP_TASKBAR")?,
                    atom(c, "_NET_WM_STATE_SKIP_PAGER")?,
                    1,
                    0,
                ],
            );
            c.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                msg,
            )
            .ok()?;
            if alpha {
                c.shape_mask(SO::SET, SK::BOUNDING, w, 0, 0, x11rb::NONE)
                    .ok()?;
            }
            if index == 1 || index == 2 {
                let radius = if index == 1 {
                    24. * scale * ctx.pixels_per_point()
                } else {
                    size.y / 2.
                };
                let region = rounded(size.x.round() as u32, size.y.round() as u32, radius);
                if !alpha {
                    let rects = region
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|&[x, y, width, height]| Rectangle {
                            x: x as i16,
                            y: y as i16,
                            width: width as u16,
                            height: height as u16,
                        })
                        .collect::<Vec<_>>();
                    shape(c, w, &rects)?;
                }
                if !region.is_empty() {
                    c.change_property32(
                        PropMode::REPLACE,
                        w,
                        atom(c, "_KDE_NET_WM_BLUR_BEHIND_REGION")?,
                        AtomEnum::CARDINAL,
                        &region,
                    )
                    .ok()?;
                }
            }
            self.windows[index].set(Some(w));
            c.flush().ok()
        });
        let retries = &self.retries[index];
        if applied.is_some() || retries.get() >= 12 {
            retries.set(0);
            if weston() {
                ctx.send_viewport_cmd(Cmd::Visible(true));
            }
            return true;
        }
        retries.set(retries.get() + 1);
        ctx.request_repaint_after_for(Duration::from_millis(50), ViewportId::ROOT);
        false
    }
}

#[cfg(debug_assertions)]
pub(super) fn cockpit_flags() -> &'static str {
    with_display(|c, root| {
        let w = window(c, root, cockpit::TITLE)?;
        let states = c
            .get_property(false, w, atom(c, "_NET_WM_STATE")?, AtomEnum::ATOM, 0, 64)
            .ok()?
            .reply()
            .ok()?;
        let above = atom(c, "_NET_WM_STATE_ABOVE")?;
        if !states.value32()?.any(|s| s == above) {
            return Some("not above");
        }
        let input = c.shape_get_rectangles(w, SK::INPUT).ok()?.reply().ok()?;
        Some(if input.rectangles.is_empty() {
            "ok"
        } else {
            "not click-through"
        })
    })
    .unwrap_or("window missing")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask_keeps_disjoint_glyphs_and_closes_spans_at_row_end() {
        let frame = ColorImage::new(
            [5, 2],
            [0, 41, 42, 0, 199, 255, 90, 43, 0, 0].map(white).to_vec(),
        );
        let runs = glyphs(&frame)
            .into_iter()
            .map(|r| (r.x, r.y, r.width, r.height))
            .collect::<Vec<_>>();
        assert_eq!(runs, [(2, 0, 1, 1), (4, 0, 1, 1), (0, 1, 3, 1)]);
    }

    #[test]
    fn blur_does_not_cover_transparent_corners() {
        let regions = rounded(245, 48, 24.);
        assert!(regions[0] > 0);
        assert_eq!(&regions[24 * 4..25 * 4], &[0, 24, 245, 1]);
        assert!(regions
            .as_chunks::<4>()
            .0
            .iter()
            .all(|a| a[0] * 2 + a[2] == 245));
    }
}
