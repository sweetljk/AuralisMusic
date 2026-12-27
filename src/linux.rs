//! Linux desktop capabilities. Prefer X11 (including XWayland) for absolute
//! placement of transparent overlays. Pure Wayland still runs the player.
use eframe::egui::{pos2, vec2, Context, FontData, FontDefinitions, Pos2, Rect};
use std::{
    cell::RefCell,
    env,
    path::PathBuf,
    process::Command,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{randr::ConnectionExt as _, xproto::ConnectionExt as _},
    rust_connection::RustConnection,
};

pub fn has_display() -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .into_iter()
        .any(|key| env::var_os(key).is_some_and(|v| !v.is_empty()))
}

pub fn x11() -> bool {
    static CHOICE: OnceLock<bool> = OnceLock::new();
    *CHOICE.get_or_init(|| match env::var("AURALIS_BACKEND").as_deref() {
        Ok("wayland") => false,
        Ok("x11") => true,
        _ => env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) && x11rb::connect(None).is_ok(),
    })
}

pub fn backend() -> Option<eframe::EventLoopBuilderHook> {
    Some(Box::new(|builder| {
        if x11() {
            winit::platform::x11::EventLoopBuilderExtX11::with_x11(builder);
        } else {
            winit::platform::wayland::EventLoopBuilderExtWayland::with_wayland(builder);
        }
    }))
}

thread_local! {
    static CONNECTION: Option<(RustConnection,usize)> = x11().then(||x11rb::connect(None).ok()).flatten();
    static MONITORS: RefCell<Option<(Instant, Vec<Rect>)>> = const { RefCell::new(None) };
}

pub fn with_display<T>(f: impl FnOnce(&RustConnection, u32) -> Option<T>) -> Option<T> {
    CONNECTION.with(|conn| {
        let (connection, screen) = conn.as_ref()?;
        let root = connection.setup().roots.get(*screen)?.root;
        f(connection, root)
    })
}
// A plain X server ignores window alpha when no compositing manager
// owns the screen selection. XWayland delegates blending to Wayland.
pub fn composited() -> bool {
    thread_local! {
        static LAST: std::cell::Cell<Option<(Instant,bool)>>=const { std::cell::Cell::new(None) };
    }
    LAST.with(|last| {
        if let Some((checked, active)) = last.get() {
            if checked.elapsed() < Duration::from_secs(2) {
                return active;
            }
        }
        let active = CONNECTION
            .with(|conn| {
                let (c, screen) = conn.as_ref()?;
                let selection = format!("_NET_WM_CM_S{screen}");
                let atom = c
                    .intern_atom(false, selection.as_bytes())
                    .ok()?
                    .reply()
                    .ok()?
                    .atom;
                Some(
                    c.get_selection_owner(atom).ok()?.reply().ok()?.owner != 0
                        || c.query_extension(b"XWAYLAND").ok()?.reply().ok()?.present
                        || env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()),
                )
            })
            .unwrap_or(true);
        last.set(Some((Instant::now(), active)));
        active
    })
}

pub fn cursor() -> Option<Pos2> {
    with_display(|c, root| {
        let p = c.query_pointer(root).ok()?.reply().ok()?;
        p.same_screen
            .then(|| pos2(p.root_x as f32, p.root_y as f32))
    })
}
fn fallback(ctx: &Context) -> Rect {
    let size = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or(vec2(1366., 768.));
    Rect::from_min_size(Pos2::ZERO, size)
}
fn displays<T>(ctx: &Context, f: impl FnOnce(&[Rect]) -> T) -> T {
    MONITORS.with(|cache| {
        let mut cached = cache.borrow_mut();
        if cached
            .as_ref()
            .is_none_or(|(t, _)| t.elapsed() > Duration::from_millis(750))
        {
            let monitors = with_display(|c, root| {
                let info = c.randr_get_monitors(root, true).ok()?.reply().ok()?;
                let result = info
                    .monitors
                    .iter()
                    .map(|m| {
                        Rect::from_min_size(
                            pos2(m.x as f32, m.y as f32),
                            vec2(m.width as f32, m.height as f32),
                        )
                    })
                    .filter(|r| r.is_positive())
                    .collect::<Vec<_>>();
                (!result.is_empty()).then_some(result)
            })
            .unwrap_or_else(|| vec![fallback(ctx) * ctx.pixels_per_point()]);
            *cached = Some((Instant::now(), monitors));
        }
        f(&cached.as_ref().unwrap().1)
    })
}
pub fn bounds(ctx: &Context) -> Rect {
    displays(ctx, |all| {
        all.iter().copied().fold(Rect::NOTHING, Rect::union)
    }) / ctx.pixels_per_point()
}
pub fn monitor(ctx: &Context, previous: Option<Rect>) -> Rect {
    let current = ctx
        .input(|i| {
            let v = i.viewport();
            v.outer_rect
                .filter(|w| !v.minimized.unwrap_or(false) && w.is_positive())
        })
        .or(previous);
    let factor = ctx.pixels_per_point();
    displays(ctx, |all| {
        let center = current.map_or(Pos2::ZERO, |rect| rect.center() * factor);
        all.iter()
            .min_by(|a, b| {
                a.distance_sq_to_pos(center)
                    .total_cmp(&b.distance_sq_to_pos(center))
            })
            .copied()
            .unwrap_or_else(|| fallback(ctx) * factor)
            / factor
    })
}

fn font_match(pattern: &str) -> Option<(PathBuf, u32)> {
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}", pattern])
        .output()
        .ok()?;
    let output = String::from_utf8(output.stdout).ok()?;
    let (path, index) = output.split_once('\n')?;
    // Fontconfig may put a named variation instance in the upper 16 bits.
    Some((PathBuf::from(path), index.parse::<u32>().ok()? & 0xffff))
}
pub fn fonts(fonts: &mut FontDefinitions) {
    for (key, pattern, fallback, index) in [
        (
            "han",
            "sans-serif:lang=zh-cn",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            2,
        ),
        (
            "han-bold",
            "sans-serif:lang=zh-cn:weight=bold",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
            2,
        ),
        (
            "symbols",
            "DejaVu Sans",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            0,
        ),
    ] {
        let font = font_match(pattern)
            .into_iter()
            .chain([(fallback.into(), index)])
            .find_map(|(path, index)| {
                let mut font = FontData::from_owned(std::fs::read(path).ok()?);
                font.index = index;
                Some(font)
            });
        if let Some(font) = font {
            fonts.font_data.insert(key.into(), Arc::new(font));
        }
    }
}
