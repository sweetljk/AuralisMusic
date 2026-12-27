//! Cache a glyph silhouette and its soft halo together. Animation only moves
//! textured quads and updates their colors, never rasterizes a font per frame.
use super::*;
use egui::epaint::{text::Row, Vertex};

const PAD: f32 = 9.;
const SLANT: f32 = 0.14054; // tan(8°)
const YAW: f32 = 0.95106;
const DEPTH: f32 = 0.00032;

pub(super) struct Label {
    pub lines: Vec<Strip>,
    pub count: usize,
}

impl Label {
    pub fn layout(c: &Canvas, text: &str, size: f32, limit: usize, glass: bool) -> Self {
        let mut lines = Vec::new();
        let mut count = 0;
        if !text.trim().is_empty() {
            let ppp = c.ctx().pixels_per_point();
            let density = (c.s * ppp * 1.28).clamp(1.5, 3.75);
            let font = c.font(size * density / (ppp * c.s), BOLD);
            let mut job = egui::text::LayoutJob::simple(
                text.replace(['\n', '\r'], " "),
                font,
                C::WHITE,
                WIDTH * density / ppp,
            );
            job.wrap.max_rows = limit;
            job.wrap.overflow_character = Some('…');
            let galley = c.p.layout_job(job);
            let atlas = c.ctx().fonts(|fonts| fonts.texture_atlas());
            for row in &galley.rows {
                let data = read_row(row, atlas.lock().image(), density, ppp);
                if let Some(bitmap) = data {
                    let strip = Strip::new(c, bitmap, glass);
                    count += strip.cuts.len() - 1;
                    lines.push(strip);
                }
            }
        }
        Self { lines, count }
    }

    pub fn height(&self, size: f32) -> f32 {
        if self.lines.is_empty() {
            0.
        } else {
            size * (1. + (self.lines.len() - 1) as f32 * SPACING)
        }
    }
}

struct Bitmap {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    cuts: Vec<f32>,
    density: f32,
}

fn read_row(row: &Row, atlas: &ColorImage, density: f32, ppp: f32) -> Option<Bitmap> {
    let mut bounds = Rect::NOTHING;
    let mut glyphs = Vec::with_capacity(row.glyphs.len());
    for g in &row.glyphs {
        let uv = g.uv_rect;
        if g.chr.is_whitespace() || uv.is_nothing() {
            continue;
        }
        let origin = ((g.pos + uv.offset).to_vec2() * ppp).round().to_pos2();
        let dim = vec2(
            (uv.max[0] - uv.min[0]) as f32,
            (uv.max[1] - uv.min[1]) as f32,
        );
        let b = Rect::from_min_size(origin, dim);
        bounds = bounds.union(b);
        glyphs.push((b, uv));
    }
    if !bounds.is_positive() {
        return None;
    }
    let pad = (PAD * density).ceil();
    bounds = bounds.expand(pad);
    let w = bounds.width() as usize;
    let h = bounds.height() as usize;
    if w > 4096 || h > 768 {
        return None;
    }
    let mut pixels = vec![0u8; w * h];
    let mut cuts = vec![0.];
    let mut last: Option<f32> = None;
    for (b, uv) in glyphs {
        let x = (b.left() - bounds.left()) as usize;
        let y = (b.top() - bounds.top()) as usize;
        let end = b.right() - bounds.left();
        if let Some(prev) = last {
            cuts.push(((prev + x as f32) * 0.5_f32).max(*cuts.last().unwrap()));
        }
        last = Some(end);
        let nw = b.width() as usize;
        for j in 0..b.height() as usize {
            let src = (uv.min[1] as usize + j) * atlas.width() + uv.min[0] as usize;
            let dst = (y + j) * w + x;
            for (out, p) in pixels[dst..dst + nw]
                .iter_mut()
                .zip(&atlas.pixels[src..src + nw])
            {
                *out = (*out).max(p.a());
            }
        }
    }
    cuts.push(w as f32);
    Some(Bitmap {
        width: w,
        height: h,
        pixels,
        cuts,
        density,
    })
}

// Separable box filter. The padded border stays clear, including after
// several passes, and the cost does not grow with the screen scale.
fn blur(src: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let mut tmp = vec![0u8; src.len()];
    let mut dst = vec![0u8; src.len()];
    slide(src, &mut tmp, 1, w, h, w, r);
    slide(&tmp, &mut dst, w, h, w, 1, r);
    dst
}

fn slide(
    src: &[u8],
    dst: &mut [u8],
    stride: usize,
    len: usize,
    lines: usize,
    advance: usize,
    r: usize,
) {
    let norm = (r * 2 + 1) as u32;
    for n in 0..lines {
        let base = n * advance;
        let mut sum = 0u32;
        for i in 0..r.min(len) {
            sum += src[base + i * stride] as u32;
        }
        for i in 0..len {
            if i + r < len {
                sum += src[base + (i + r) * stride] as u32;
            }
            dst[base + i * stride] = ((sum + r as u32) / norm) as u8;
            if i >= r {
                sum -= src[base + (i - r) * stride] as u32;
            }
        }
    }
}

pub(super) struct Strip {
    tex: TextureHandle,
    cuts: Vec<f32>,
    dims: Vec2,
    density: f32,
    // Only the coverage of our own text, for clipping a glass lens.
    #[cfg(windows)]
    mask: Option<Vec<u8>>,
}

impl Strip {
    fn new(c: &Canvas, bitmap: Bitmap, glass: bool) -> Self {
        let Bitmap {
            width: w,
            height: h,
            pixels: mask,
            cuts,
            density,
        } = bitmap;
        let radius = |amount: f32| (density * amount).round().max(1.) as usize;
        let edge = blur(&mask, w, h, radius(0.75));
        let haze = blur(&edge, w, h, radius(2.3));
        let haze = blur(&haze, w, h, radius(3.1));
        let mut image = ColorImage::filled([w, h * 2], C::TRANSPARENT);
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let i = y * w + x;
                let a = mask[i] as f32 / 255.;
                let soft = edge[i] as f32 / 255.;
                let outer = haze[i] as f32 / 255.;
                let shadow = edge[(y.saturating_sub(radius(0.9))) * w + x] as f32 / 255.;
                let border = (soft * 0.87 + shadow * 0.93 + outer * 0.4).min(0.89);
                let (face, shade) = if glass {
                    let dx = (edge[i + 1] as f32 - edge[i - 1] as f32) / 255.;
                    let dy = (edge[i + w] as f32 - edge[i - w] as f32) / 255.;
                    let rim = (dx.hypot(dy) * density * 1.5).clamp(0., 1.);
                    let shine = ((dx * 0.55 + dy) * density).clamp(-1., 1.);
                    let band = ((y as f32 / h as f32 - 0.45) * 5.).abs().min(1.);
                    let lit = (0.19 + 0.22 * band + 0.56 * rim + 0.36 * shine).clamp(0.14, 1.);
                    (
                        a * lit,
                        (1. - a) * border * 0.74 + a * (-shine).max(0.) * 0.35,
                    )
                } else {
                    (a, border * (1. - a))
                };
                let ink = (face * 255.).round() as u8;
                image.pixels[i] = C::from_rgba_premultiplied(
                    ink,
                    ink,
                    ink,
                    ((face + shade).min(1.) * 255.).round() as u8,
                );
                image.pixels[i + w * h] =
                    white(((outer * 1.22 + soft * 0.32).min(1.) * 255.) as u8);
            }
        }
        let tex = c.ctx().load_texture(
            "cockpit line",
            image,
            TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
        );
        Self {
            tex,
            cuts,
            dims: vec2(w as f32, h as f32),
            density,
            #[cfg(windows)]
            mask: glass.then_some(mask),
        }
    }
    pub fn characters(&self) -> usize {
        self.cuts.len() - 1
    }
    pub fn projection(
        &self,
        cx: f32,
        anchor: f32,
        center: f32,
        ratio: f32,
        right: bool,
    ) -> Projection {
        let k = ratio / self.density;
        let xmin = if right {
            anchor + PAD * ratio - self.dims.x * k
        } else {
            anchor - PAD * ratio
        };
        Projection {
            xmin,
            k,
            half: self.dims.y * 0.5,
            cy: cx,
            anchor,
            center,
        }
    }
    // The native lens only needs the coverage of our own characters. Reuse
    // its shape until at least a quarter pixel of motion has accumulated.
    #[cfg(windows)]
    pub fn geometry(&self, projection: Projection, scale: f32) -> (TextureId, [i32; 4]) {
        let px = |x: f32| (x * scale * 4.).round() as i32;
        let a = projection.map(0., 0.);
        let b = projection.map(self.dims.x, self.dims.y);
        (self.tex.id(), [px(a.x), px(a.y), px(b.x), px(b.y)])
    }

    #[cfg(windows)]
    pub fn spans(&self, projection: Projection, scale: f32, mut run: impl FnMut(i32, i32, i32)) {
        let Some(mask) = &self.mask else { return };
        let mut area = Rect::NOTHING;
        for x in [0., self.dims.x] {
            for y in [0., self.dims.y] {
                area.extend_with(projection.map(x, y) * scale);
            }
        }
        let left = area.left().floor().max(0.) as i32;
        let right = area.right().ceil() as i32;
        for y in area.top().floor().max(0.) as i32..area.bottom().ceil() as i32 {
            let mut start = None;
            for x in left..right {
                let uv = projection.inverse(pos2(x as f32 + 0.5, y as f32 + 0.5) / scale);
                let inside = uv.x >= 0.
                    && uv.x < self.dims.x
                    && uv.y >= 0.
                    && uv.y < self.dims.y
                    && mask[uv.y as usize * self.dims.x as usize + uv.x as usize] >= 130;
                if inside {
                    start.get_or_insert(x);
                } else if let Some(a) = start.take() {
                    run(y, a, x);
                }
            }
            if let Some(a) = start {
                run(y, a, right);
            }
        }
    }

    pub fn paint(&self, c: &Canvas, projection: Projection, style: &Ink<'_>) {
        let width = self.dims.x;
        let height = self.dims.y;
        let mut mesh = Mesh::with_texture(self.tex.id());
        mesh.vertices.reserve(self.characters() * 8);
        mesh.indices.reserve(self.characters() * 12);
        for layer in [1, 0] {
            let top = layer as f32 * 0.5;
            for (i, span) in self.cuts.windows(2).enumerate() {
                let (a, b) = (span[0], span[1]);
                let u = ((a + b) * 0.5 / width).clamp(0., 1.);
                let col = style.theme.ink(style.prefs, u, style.row, style.time);
                let level = style.progress.map_or(1., |v| (v - i as f32).clamp(0., 1.));
                let color = if layer == 1 {
                    alpha(
                        col,
                        (style.alpha * style.glow * (0.40 + 0.6 * level) * 255.) as u8,
                    )
                } else {
                    alpha(
                        mix(C::WHITE, col, style.prefs.tint),
                        (style.alpha * (0.64 + 0.36 * level) * 255.) as u8,
                    )
                };
                let base = mesh.vertices.len() as u32;
                for (x, y) in [(a, 0.), (b, 0.), (a, height), (b, height)] {
                    mesh.vertices.push(Vertex {
                        pos: c.point(projection.map(x, y)),
                        color,
                        uv: pos2(x / width, top + y / (height * 2.)),
                    });
                }
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base + 2, base + 1, base + 3);
            }
        }
        c.p.add(Shape::mesh(mesh));
    }
}

#[derive(Clone, Copy)]
pub(super) struct Projection {
    xmin: f32,
    k: f32,
    half: f32,
    cy: f32,
    anchor: f32,
    center: f32,
}
impl Projection {
    pub fn map(&self, x: f32, y: f32) -> Pos2 {
        let dy = (y - self.half) * self.k;
        let dx = self.xmin + self.k * x - self.anchor - SLANT * dy;
        // Project an 18-degree inward-facing panel about the screen-edge
        // anchor. The outer edge stays fixed as a long line recedes.
        let d = 1. / (1. + dx.abs() * DEPTH);
        pos2(
            self.anchor + dx * YAW * d,
            self.center + (self.cy + dy - self.center) * d,
        )
    }
    #[cfg(any(windows, test))]
    fn inverse(&self, p: Pos2) -> Pos2 {
        let x = p.x - self.anchor;
        let dx = x / (YAW - x.abs() * DEPTH);
        let dy = (p.y - self.center) * (1. + dx.abs() * DEPTH) + self.center - self.cy;
        pos2(
            (dx + self.anchor + SLANT * dy - self.xmin) / self.k,
            dy / self.k + self.half,
        )
    }
}

pub(super) struct Ink<'a> {
    pub theme: Theme,
    pub prefs: &'a CockpitSettings,
    pub time: f32,
    pub row: usize,
    pub alpha: f32,
    pub glow: f32,
    pub progress: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_and_lens_masks_align_on_both_edges() {
        for (xmin, anchor) in [(25., 36.), (44., 336.)] {
            for k in [0.25, 0.5, 0.66] {
                let proj = Projection {
                    xmin,
                    anchor,
                    k,
                    half: 32.,
                    cy: 65.,
                    center: 180.,
                };
                for x in [1., 23., 223., 453.] {
                    for y in [0., 25., 63.] {
                        let sample = proj.inverse(proj.map(x, y));
                        assert!(sample.distance(pos2(x, y)) < 0.002);
                    }
                }
            }
        }
    }

    #[test]
    fn soft_halo_is_symmetric_and_does_not_reach_the_edge() {
        let mut data = vec![0u8; 17 * 17];
        data[8 * 17 + 8] = 255;
        let blurred = blur(&data, 17, 17, 3);
        assert_eq!(blurred, blurred.iter().copied().rev().collect::<Vec<_>>());
        assert!(blurred[8 * 17 + 8] > 0);
        assert_eq!(blurred[8 * 17], 0);
        assert_eq!(blurred[8], 0);
    }
}
