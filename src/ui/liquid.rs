//! The compositor provides the live desktop, with no screen capture. The
//! rounded panes, specular rim and pointer reflection are drawn in UI space.
use super::*;

mod frost;
pub(super) use frost::Frost;
use std::f32::consts::{FRAC_PI_2, PI};

pub(super) const WINDOW_RADIUS: f32 = 40.;
const ICE: C = C::from_rgb(210, 233, 255);
const NIGHT: C = C::from_rgb(8, 19, 43);

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::{window_handle, PlayerWindow};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(super) use macos::{window_handle, PlayerWindow};

#[cfg(windows)]
pub(super) type PlayerWindow = Option<isize>;

#[cfg(windows)]
pub(super) fn window_handle(cc: &eframe::CreationContext<'_>) -> PlayerWindow {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

pub(super) fn visuals(ctx: &Context, glass: bool) {
    let mut v = classic_visuals();
    if glass {
        v.window_fill = alpha(C::from_rgb(28, 44, 76), 241);
        v.selection.bg_fill = alpha(C::from_rgb(126, 185, 255), 138);
        v.widgets.inactive.fg_stroke.color = white(226);
        v.widgets.noninteractive.fg_stroke.color = white(186);
        v.window_stroke = Stroke::new(1_f32, white(64));
        v.window_corner_radius = CornerRadius::same(13);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, white(48));
        v.text_cursor.stroke.color = ICE;
    }
    ctx.set_visuals(v);
}

pub(super) fn ink(c: C) -> C {
    match c {
        FG => C::WHITE,
        SOFT => C::from_rgb(222, 232, 247),
        DIM => C::from_rgb(192, 207, 230),
        FAINT => C::from_rgb(163, 181, 213),
        ACCENT => C::from_rgb(255, 152, 177),
        // Preserve the brightness ordering of animated gray text.
        _ if c.a() == 255
            && c.r() == c.g()
            && (110..243).contains(&c.r())
            && c.b() >= c.r()
            && c.b() - c.r() <= 12 =>
        {
            mix(
                C::from_rgb(184, 202, 227),
                C::WHITE,
                (c.r() as f32 - 110.) / 133.,
            )
        }
        _ => c,
    }
}

// Use a small curved mesh for the tinted film. It is resolution-independent
// and interpolates across the sides without the seams of a center fan.
fn film(p: &Painter, b: Rect, radius: f32, color: impl Fn(f32, f32) -> C) {
    if b.width() < 2. || b.height() < 2. || !p.clip_rect().intersects(b) {
        return;
    }
    let r = radius.min(b.width().min(b.height()) * 0.5).max(0.);
    let mut mesh = Mesh::default();
    let mut heights = Vec::with_capacity(49);
    let round = if r > 0. { 12 } else { 0 };
    for i in 0..round {
        heights.push(r * (1. - (FRAC_PI_2 * i as f32 / round as f32).cos()));
    }
    for i in 0..=14 {
        heights.push(r + (b.height() - 2. * r) * i as f32 / 14.);
    }
    for i in (0..round).rev() {
        heights.push(b.height() - r * (1. - (FRAC_PI_2 * i as f32 / round as f32).cos()));
    }
    const COLS: u32 = 18;
    for (row, y) in heights.into_iter().enumerate() {
        let dy = (r - y.min(b.height() - y)).max(0.);
        let inset = r - (r * r - dy * dy).max(0.).sqrt();
        for j in 0..=COLS {
            let x = inset + (b.width() - inset * 2.) * j as f32 / COLS as f32;
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(b.min + vec2(x, y), color(x / b.width(), y / b.height()));
            if row > 0 && j > 0 {
                mesh.add_triangle(i - COLS - 2, i - COLS - 1, i);
                mesh.add_triangle(i - COLS - 2, i, i - 1);
            }
        }
    }
    p.add(mesh);
}

// A thin line at the silhouette flows into a soft internal reflection.
// Bright shoulders roll toward the pointer without moving the hit targets.
fn rim(c: &Canvas, rect: Rect, radius: f32, power: f32) {
    let b = c.rect(rect);
    if !c.p.clip_rect().intersects(b) || b.width() < 3. || b.height() < 3. {
        return;
    }
    let d = c.ctx().pixels_per_point();
    let pixel = 1. / d;
    let r = (radius * c.s).min(b.width().min(b.height()) * 0.5);
    if r < 1. {
        return;
    }
    let center = b.center();
    let half = b.size() * 0.5;
    let inner = half - Vec2::splat(r);
    let mouse = c.point(c.mouse);
    let light = vec2(-0.54, -0.84);
    let mut mesh = Mesh::default();
    let softness = (r * 0.52).clamp(2.8 * pixel, 19. * c.s).min(r * 0.91);
    let w = (0.87 * c.s).max(0.93 * pixel).min(r * 0.35);
    let coords = [
        (0., 0.),
        (0.48 * w, 1.),
        (1.15 * w, 0.50),
        (1.8 * w, 0.19),
        (softness.max(2.1 * w).min(r), 0.),
    ];
    let mut emit = |pt: Pos2, normal: Vec2| {
        let at = pt - center;
        let diag = normal.dot(light);
        let lobe = 0.55 + (at.x / half.x) * (at.y / half.y) * 0.32;
        let spec = (0.28 + (diag.abs().powi(4)) * 0.65 + (-normal.y).max(0.) * 0.20) * lobe;
        let distance = mouse.distance_sq(pt) / (126. * c.s).powi(2);
        let shine = (1. - distance).max(0.).powi(3);
        let strength = ((0.115 + spec * 0.58 + shine * 0.35) * power).min(0.88);
        let base = mesh.vertices.len() as u32;
        for (idx, (depth, falloff)) in coords.iter().copied().enumerate() {
            let tint = if idx < 2 { C::WHITE } else { ICE };
            let v = base + idx as u32;
            mesh.colored_vertex(
                pt - normal * depth,
                alpha(tint, (255. * strength * falloff) as u8),
            );
            if base > 0 && idx > 0 {
                mesh.add_triangle(v - 6, v - 5, v);
                mesh.add_triangle(v - 6, v, v - 1);
            }
        }
    };
    let n = ((r * d * 0.55).ceil() as usize).clamp(5, 24);
    let corners = [
        (vec2(-inner.x, -inner.y), PI),
        (vec2(inner.x, -inner.y), PI + FRAC_PI_2),
        (inner, 0.),
        (vec2(-inner.x, inner.y), FRAC_PI_2),
    ];
    for (i, &(delta, angle)) in corners.iter().enumerate() {
        for step in 0..=n {
            let normal = Vec2::angled(angle + FRAC_PI_2 * step as f32 / n as f32);
            emit(center + delta + normal * r, normal);
        }
        let normal = [vec2(0., -1.), vec2(1., 0.), vec2(0., 1.), vec2(-1., 0.)][i];
        let edge = corners[(i + 1) % 4].0 - delta;
        let count = (edge.length() / (45. * c.s)).ceil().clamp(1., 42.) as usize;
        for step in 1..=count {
            emit(
                center + delta + normal * r + edge * (step as f32 / count as f32),
                normal,
            );
        }
    }
    c.p.add(mesh);
}

fn pool(x: f32, y: f32, cx: f32, cy: f32, wx: f32, wy: f32) -> f32 {
    (1. - ((x - cx) / wx).powi(2) - ((y - cy) / wy).powi(2))
        .max(0.)
        .powi(2)
}

// A compositor may blend individual pixels without supporting blur.
// Use an opaque film for high contrast or a non-composited X server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Background {
    #[cfg(any(test, not(target_os = "macos")))]
    Desktop,
    #[cfg(any(test, not(target_os = "macos")))]
    LegacyBlur,
    #[cfg(any(test, target_os = "macos"))]
    ClearGlass(u8),
    #[default]
    Translucent,
    Opaque,
}

impl Background {
    fn film(self, rgb: C, y: f32) -> C {
        let top = (1. - y / 0.34).max(0.);
        let bottom = ((y - 0.63) / 0.37).max(0.);
        let shade = 0.78 * top + 0.33 * bottom;
        let (opacity, boost, darken) = match self {
            #[cfg(any(test, not(target_os = "macos")))]
            Self::Desktop => (117., 80., 0.22),
            #[cfg(any(test, not(target_os = "macos")))]
            Self::LegacyBlur => (139., 69., 0.29),
            // Leave the middle at the requested transmission. The top and
            // bottom gain just enough tint to separate the controls.
            #[cfg(any(test, target_os = "macos"))]
            Self::ClearGlass(transmission) => (255. - f32::from(transmission), 24., 0.57),
            // Keep lettering legible over a sharp background. Tint just the
            // background, leaving text, artwork and controls at full opacity.
            Self::Translucent => (167., 51., 0.38),
            Self::Opaque => return mix(rgb, NIGHT, 0.68),
        };
        let tint = mix(rgb, NIGHT, darken + 0.54 * shade);
        alpha(tint, (opacity + boost * shade) as u8)
    }
}

pub(super) fn window(c: &Canvas, radius: f32, background: Background, tint: Option<C>) {
    let frame = r(0., 0., c.w, c.h);
    let bounds = c.rect(frame);
    let radius_px = radius * c.s;
    film(&c.p, bounds, radius_px, |x, y| {
        let mut rgb = mix(C::from_rgb(18, 49, 92), C::from_rgb(8, 17, 39), y);
        rgb = mix(
            rgb,
            C::from_rgb(77, 112, 184),
            0.68 * pool(x, y, 0.30, 0.16, 0.67, 0.75),
        );
        rgb = mix(
            rgb,
            C::from_rgb(158, 66, 119),
            0.85 * pool(x, y, 1.03, 0.48, 0.71, 0.59),
        );
        rgb = mix(
            rgb,
            C::from_rgb(57, 99, 155),
            0.61 * pool(x, y, 0.01, 0.86, 0.63, 0.58),
        );
        if let Some(color) = tint {
            rgb = mix(rgb, color, 0.37 * pool(x, y, 0.25, 0.41, 0.63, 0.81));
        }
        background.film(rgb, y)
    });
    rim(c, frame, radius, 1.25);
}

pub(super) fn surface(c: &Canvas, b: Rect, radius: f32, kind: Material) {
    if b.width() <= 0. || b.height() <= 0. || !c.p.clip_rect().intersects(c.rect(b)) {
        return;
    }
    let h = if c.inside(b) { 1. } else { 0. };
    // Blur the local content beneath a menu before adding the tinted film.
    // Short toasts and the desktop widgets do not need a separate render pass.
    let frosted = matches!(kind, Material::Flyout)
        && b.height() > 58.
        && c.frost
            .as_ref()
            .is_some_and(|lens| lens.paint(c, b, radius));
    let (base, power, shade, shine) = match kind {
        Material::Pane => (alpha(NIGHT, 66), 0.84, 28, 17),
        Material::Dock => (alpha(NIGHT, 78), 1.04, 45, 21),
        Material::Flyout => (
            alpha(C::from_rgb(23, 40, 72), if frosted { 138 } else { 236 }),
            1.24,
            if frosted { 54 } else { 91 },
            24,
        ),
        Material::Input => (alpha(C::from_rgb(20, 35, 64), 61), 0.92 + h * 0.21, 0, 18),
        Material::Button => (white(20 + (11. * h) as u8), 0.52 + h * 0.24, 0, 9),
        Material::Inset => (alpha(NIGHT, 65), 0.36, 0, 4),
        Material::Selected => (white(40 + (9. * h) as u8), 0.81, 18, 15),
        Material::Primary => (
            alpha(C::from_rgb(121, 164, 246), 126 + (20. * h) as u8),
            1.05,
            22,
            21,
        ),
    };
    let big = matches!(kind, Material::Pane | Material::Dock | Material::Flyout);
    let rad = radius.min(b.height() * 0.5).min(b.width() * 0.5);
    if shade > 0 {
        let offset = if big { 5. } else { 1.8 };
        let shadow = b.shrink(1.).translate(vec2(0., offset));
        c.blur(
            shadow,
            rad,
            if big { 20. } else { 6. },
            alpha(C::from_rgb(0, 8, 25), shade),
        );
    }
    c.fill(b, rad, base);
    if big {
        film(&c.p, c.rect(b), rad * c.s, |x, y| {
            let broad = 0.33 * (1. - y) + 0.67 * (1. - x * 0.75 - y * 0.68).max(0.);
            let tint = mix(ICE, C::from_rgb(244, 185, 219), x * x * 0.58);
            alpha(tint, (shine as f32 * broad) as u8)
        });
    }
    rim(c, b, rad, power);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_clear_glass_preserves_desktop_contrast_at_every_height() {
        let color = C::from_rgb(77, 112, 184);
        let glass = |transparency: f32| Background::ClearGlass((transparency * 255.).round() as u8);
        let default = Settings::default().player_transparency;
        for row in 0..=100 {
            let y = row as f32 / 100.;
            let opacity = |t| glass(t).film(color, y).a();
            assert!(opacity(GLASS_RANGE.1) < opacity(default));
            assert!(opacity(default) < opacity(GLASS_RANGE.0));
            assert!((107..=126).contains(&opacity(default)));
            assert!(opacity(GLASS_RANGE.1) >= 51 && opacity(GLASS_RANGE.0) <= 210);
        }
        assert_eq!(glass(default).film(color, 0.5).a(), 107);
    }

    #[test]
    fn glass_without_blur_still_transmits_desktop_pixels() {
        use Background::*;
        assert_eq!(Background::default(), Translucent);
        for row in 0..=100 {
            let y = row as f32 / 100.;
            for color in [C::WHITE, C::BLACK, C::from_rgb(61, 137, 222)] {
                let opacity = |b: Background| b.film(color, y).a();
                assert!((117..=179).contains(&opacity(Desktop)));
                assert!(opacity(Desktop) < opacity(LegacyBlur));
                assert!(opacity(LegacyBlur) < opacity(Translucent));
                assert!(opacity(Translucent) <= 207);
                assert_eq!(opacity(Opaque), 255);
            }
        }
    }
}
