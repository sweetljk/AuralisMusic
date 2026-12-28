//! Cached optical edge and glints for the two desktop controls. The desktop
//! itself stays in the system compositor. No screen capture or wallpaper copy.
use super::*;

#[derive(Default)]
pub(super) struct Surface {
    stamp: Option<([usize; 2], u32)>,
    optics: Option<TextureHandle>,
}

impl Surface {
    pub(super) fn draw(&mut self, c: &Canvas, radius: f32, transparency: f32, hover: bool) {
        let rect = c.rect(r(0., 0., c.w, c.h));
        let density = c.ctx().pixels_per_point();
        let bounds = (rect.size() * density).round();
        if bounds.x < 4. || bounds.y < 4. {
            return;
        }
        let dims = [bounds.x as usize, bounds.y as usize];
        let radius_px = (radius * c.s * density).min(bounds.y / 2.);
        let stamp = (dims, radius_px.to_bits());
        if self.stamp != Some(stamp) {
            let image = optics(dims, radius_px);
            self.optics = Some(
                c.ctx()
                    .load_texture("glass edge", image, TextureOptions::LINEAR),
            );
            self.stamp = Some(stamp);
        }
        // The two controls share the player's tint without altering their opacity settings.
        let inset = 1.25 / (density * c.s);
        let b = r(0., 0., c.w, c.h).shrink(inset);
        let shade = if c.liquid() {
            C::from_rgb(19, 45, 83)
        } else {
            C::from_rgb(12, 17, 26)
        };
        c.fill(
            b,
            radius - inset,
            alpha(shade, (255. * (1. - transparency)) as u8),
        );
        if let Some(texture) = &self.optics {
            c.p.image(texture.id(), rect, r(0., 0., 1., 1.), C::WHITE);
        }
        if hover {
            glint(c, b, radius - inset);
        }
    }
}

// Track the pointer with a narrow reflection along the upper lip. This is
// just a few triangles and doesn't invalidate the cached material.
fn glint(c: &Canvas, b: Rect, radius: f32) {
    let x = c.mouse.x.clamp(b.left() + radius, b.right() - radius);
    let half = radius * 1.9;
    let mut strip = Mesh::default();
    let power = (1. - c.mouse.y / c.h).clamp(0., 1.);
    for i in 0..=24 {
        let f = i as f32 / 12. - 1.;
        let at = (x + half * f).clamp(b.left() + radius, b.right() - radius);
        let amount = (1. - f * f).powi(3) * (0.30 + 0.70 * power);
        strip.colored_vertex(
            c.point(pos2(at, b.top() + 0.45)),
            white((151. * amount) as u8),
        );
        strip.colored_vertex(c.point(pos2(at, b.top() + radius * 0.28)), C::TRANSPARENT);
        if i != 0 {
            let v = 2 * i;
            strip.add_triangle(v - 2, v - 1, v);
            strip.add_triangle(v - 1, v + 1, v);
        }
    }
    c.p.add(strip);
}

// A rounded lens has a broad reflection along its shoulders and a very fine,
// brighter outer edge. Use distance to the physical edge at the current DPI
// for antialiasing, including at the semicircular ends of the pill.
fn optics([w, h]: [usize; 2], radius: f32) -> ColorImage {
    let half = vec2(w as f32, h as f32) * 0.5;
    let radius = radius.min(half.x.min(half.y));
    let inner = half - Vec2::splat(radius);
    let mut image = ColorImage::filled([w, h], C::TRANSPARENT);
    let rim = (radius * 0.044).clamp(1.15, 2.5);
    let shoulder = (radius * 0.44).clamp(6., 24.);
    for (i, px) in image.pixels.iter_mut().enumerate() {
        let p = vec2((i % w) as f32 + 0.5, (i / w) as f32 + 0.5) - half;
        let v = p - p.clamp(-inner, inner);
        let len = v.length();
        let depth = radius - len;
        if depth <= 0.5 {
            continue;
        }
        let x = p.x / half.x;
        let y = p.y / half.y;
        let normal = v / len.max(0.001);
        let light = (normal.x * 0.54 + normal.y * 0.84).abs().clamp(0., 1.);
        let sparkle = light.powi(8);
        let edge = (1. - ((depth - 1.48) / rim).abs()).clamp(0., 1.);
        let reflection = (1. - depth / shoulder).max(0.).powi(3);
        let bevel = (1. - (depth / shoulder - 0.45).abs() * 2.3).max(0.).powi(2);
        let caustic = (1. - (depth / shoulder - 0.68).abs() * 2.85)
            .max(0.)
            .powi(3);
        let sweep = (1. - (x + 0.45 + y * 0.27).abs() * 1.47).max(0.).powi(2);
        let lobe = 0.58 + 0.42 * x * y;
        let spec = edge * (0.23 + 0.43 * light + 0.30 * sparkle) * lobe
            + reflection * (0.16 + 0.42 * sparkle) * lobe
            + caustic * (0.065 + 0.055 * normal.y)
            + 0.064 * sweep
            + 0.018 * (1. - y);
        let shade = bevel * (0.14 - 0.048 * light) + 0.09 * (1.9 - depth).max(0.);
        let opacity = (spec + shade).clamp(0., 1.) * (depth - 0.5).clamp(0., 1.);
        let col = mix(
            C::from_rgb(9, 19, 43),
            C::from_rgb(229, 244, 255),
            spec / (spec + shade).max(0.001),
        );
        *px = alpha(col, (opacity * 255.).round() as u8);
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clear_corners_and_rim_at_each_scale() {
        for (w, h, r) in [(350, 120, 24.), (245, 48, 24.), (332, 82, 41.)] {
            for s in [0.6, 1., 1.25, 1.75, 2.] {
                let dims = [(w as f32 * s) as usize, (h as f32 * s) as usize];
                let [width, height] = dims;
                let img = optics(dims, r * s);
                for x in [0, 1, width - 2, width - 1] {
                    for y in [0, 1, height - 2, height - 1] {
                        assert_eq!(img[(x, y)], C::TRANSPARENT)
                    }
                }
                assert!(img[(width / 2, height / 2)].a() < 24);
                assert!((0..6).any(|y| img[(width / 2, y)].a() > 55));
            }
        }
    }
}
