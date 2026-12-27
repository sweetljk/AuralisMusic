//! Nonblocking artwork loader with a bounded in-memory texture cache.
//! The disk cache contains only image bytes, never provider cookies or URLs.
use crate::{model::Source, provider::Http, store};
use crossbeam_channel::{bounded, Receiver, Sender};
use eframe::egui::{Color32, ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};
use image::{ImageReader, Limits};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[derive(Clone)]
pub struct Art {
    pub tex: TextureHandle,
    pub accent: Color32,
    pub palette: [Color32; 3],
}
struct Item {
    art: Art,
    last: Instant,
    bytes: usize,
}
struct Pic {
    image: ColorImage,
    color: Color32,
    palette: [Color32; 3],
}

// Run on the artwork worker, once per decoded cover. Select a dominant
// cluster and two well-separated colors without weighting transparent pixels.
fn cover_palette(raw: &image::RgbaImage, fallback: Color32) -> [Color32; 3] {
    let mut bins = [[0f32; 4]; 64];
    let step = (raw.len() / (4 * 4096)).max(1);
    for p in raw.pixels().step_by(step) {
        let [r, g, b, a] = p.0;
        let peak = r.max(g).max(b);
        if a < 48 || peak < 22 {
            continue;
        }
        let key = ((r >> 6) << 4) | ((g >> 6) << 2) | (b >> 6);
        let weight = a as f32 * (22. + (peak - r.min(g).min(b)) as f32);
        let bin = &mut bins[key as usize];
        for i in 0..3 {
            bin[i] += p[i] as f32 * weight;
        }
        bin[3] += weight;
    }
    let mut result = [fallback; 3];
    for i in 0..3 {
        let mut best = 0.;
        let mut pick = result[0];
        for [r, g, b, w] in bins.iter().copied().filter(|v| v[3] > 0.) {
            let c = Color32::from_rgb(
                (r / w).round() as u8,
                (g / w).round() as u8,
                (b / w).round() as u8,
            );
            let distance = result[..i]
                .iter()
                .map(|old| {
                    (0..3)
                        .map(|k| (old[k] as f32 - c[k] as f32).powi(2))
                        .sum::<f32>()
                })
                .fold(3. * 255. * 255., f32::min);
            let score = distance * w.sqrt();
            if distance > 24. * 24. && score > best {
                best = score;
                pick = c;
            }
        }
        result[i] = pick;
    }
    if result[0] == result[2] && result[1] != result[0] {
        result[2] = result[1];
        result[1] = result[0].lerp_to_gamma(result[2], 0.5);
    }
    result
}
struct Job {
    key: String,
    source: Source,
}
pub struct Artwork {
    ctx: Context,
    cache: HashMap<String, Item>,
    busy: HashSet<String>,
    failed: HashMap<String, Instant>,
    send: Sender<Job>,
    done: Receiver<(String, Option<Pic>)>,
    pub logo: Art,
    mem: usize,
}
fn image_limited(bytes: &[u8]) -> Option<image::DynamicImage> {
    if bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    let mut r = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(6500);
    limits.max_image_height = Some(6500);
    limits.max_alloc = Some(110 * 1024 * 1024);
    r.limits(limits);
    r.decode().ok()
}
fn decode(bytes: &[u8]) -> Option<Pic> {
    let picture = image_limited(bytes)?;
    let side = picture.width().min(picture.height());
    if side == 0 {
        return None;
    }
    let picture = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let raw = if side > 512 {
        picture.thumbnail(512, 512)
    } else {
        picture
    }
    .into_rgba8();
    let mut sum = [0.; 3];
    let mut weight = 0.;
    for p in raw.pixels().step_by(13) {
        let max = *p.0[..3].iter().max()? as f32;
        let min = *p.0[..3].iter().min()? as f32;
        let w = (max - min + 1.).powf(1.6) * p.0[3] as f32;
        weight += w;
        for i in 0..3 {
            sum[i] += p.0[i] as f32 * w
        }
    }
    let channel = |n: usize| ((sum[n] / weight.max(1.)) * 1.15 + 10.).clamp(28., 250.) as u8;
    let color = Color32::from_rgb(channel(0), channel(1), channel(2));
    Some(Pic {
        palette: cover_palette(&raw, color),
        image: ColorImage::from_rgba_unmultiplied(
            [raw.width() as usize, raw.height() as usize],
            &raw,
        ),
        color,
    })
}
fn load(http: &Http, root: &Path, job: &Job) -> Option<Pic> {
    if let Some(k) = job.key.strip_prefix("art:") {
        if k.len() != 64 || !k.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return decode(&fs::read(root.join(format!("{k}.art"))).ok()?);
    }
    let hash = hex::encode(Sha256::digest(job.key.as_bytes()));
    let disk = root.join(format!("{hash}.web"));
    if let Ok(bytes) = fs::read(&disk) {
        if let Some(pic) = decode(&bytes) {
            return Some(pic);
        }
    }
    let bytes = http
        .download(&job.key, job.source, true, |_, _| true)
        .ok()?;
    let pic = decode(&bytes)?;
    let _ = store::replace(&disk, &bytes);
    Some(pic)
}
fn trim(root: &Path) {
    let Ok(paths) = fs::read_dir(root) else {
        return;
    };
    let mut files = vec![];
    let mut total = 0;
    for e in paths.flatten() {
        let path = e.path();
        if !path.extension().is_some_and(|v| v == "web")
            || !path
                .file_stem()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            continue;
        }
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                files.push((m.modified().ok(), m.len(), path));
                total += m.len()
            }
        }
    }
    if total > 256 * 1024 * 1024 {
        files.sort_by_key(|v| v.0);
        for (_, size, path) in files {
            if total <= 220 * 1024 * 1024 {
                break;
            }
            if fs::remove_file(path).is_ok() {
                total = total.saturating_sub(size)
            }
        }
    }
}
impl Artwork {
    pub fn new(ctx: &Context, http: Http, root: PathBuf) -> Self {
        let (send, jobs) = bounded::<Job>(60);
        let (tx, done) = bounded(24);
        for i in 0..6 {
            let root = root.clone();
            let http = http.clone();
            let jobs = jobs.clone();
            let tx = tx.clone();
            let context = ctx.clone();
            std::thread::spawn(move || {
                if i == 0 {
                    trim(&root)
                }
                for job in jobs {
                    let pic = load(&http, &root, &job);
                    if tx.send((job.key, pic)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            });
        }
        let pic = decode(crate::APP_ICON).expect("embedded logo");
        let logo = Art {
            tex: ctx.load_texture(
                crate::APP_NAME,
                pic.image,
                TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)),
            ),
            accent: pic.color,
            palette: pic.palette,
        };
        Self {
            ctx: ctx.clone(),
            cache: HashMap::new(),
            busy: HashSet::new(),
            failed: HashMap::new(),
            send,
            done,
            logo,
            mem: 0,
        }
    }
    pub fn update(&mut self) {
        for (key, result) in self.done.try_iter().take(8) {
            self.busy.remove(&key);
            if let Some(pic) = result {
                let bytes = pic.image.pixels.len() * 4;
                let item = Item {
                    art: Art {
                        tex: self
                            .ctx
                            .load_texture("art", pic.image, TextureOptions::LINEAR),
                        accent: pic.color,
                        palette: pic.palette,
                    },
                    bytes,
                    last: Instant::now(),
                };
                self.cache.insert(key, item);
                self.mem += bytes;
            } else {
                self.failed.insert(key, Instant::now());
            }
        }
        while self.mem > 96 * 1024 * 1024 || self.cache.len() > 300 {
            let Some(key) = self
                .cache
                .iter()
                .min_by_key(|(_, i)| i.last)
                .map(|(s, _)| s.clone())
            else {
                break;
            };
            if let Some(v) = self.cache.remove(&key) {
                self.mem = self.mem.saturating_sub(v.bytes)
            }
        }
        if self.failed.len() > 400 {
            self.failed
                .retain(|_, t| t.elapsed() < Duration::from_secs(60))
        }
        if !self.done.is_empty() {
            self.ctx.request_repaint()
        }
    }
    pub fn get(&mut self, url: &str, source: Source) -> Option<Art> {
        if url.is_empty() || url.len() > 4096 {
            return None;
        }
        if let Some(item) = self.cache.get_mut(url) {
            item.last = Instant::now();
            return Some(item.art.clone());
        }
        if self.busy.contains(url)
            || self
                .failed
                .get(url)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
        {
            return None;
        }
        if self
            .send
            .try_send(Job {
                key: url.into(),
                source,
            })
            .is_ok()
        {
            self.busy.insert(url.into());
        }
        None
    }
    pub fn qr(&self, bytes: &[u8]) -> Option<TextureHandle> {
        let raw = image_limited(bytes)?.into_rgba8();
        if raw.width() > 1500 || raw.height() > 1500 || raw.width() < 30 || raw.height() < 30 {
            return None;
        }
        let img =
            ColorImage::from_rgba_unmultiplied([raw.width() as usize, raw.height() as usize], &raw);
        Some(self.ctx.load_texture("login", img, TextureOptions::NEAREST))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_prefers_visible_pixels_and_preserves_a_solid_color() {
        let hidden = image::Rgba([250, 0, 0, 0]);
        let mut image = image::RgbaImage::from_pixel(32, 32, hidden);
        assert_eq!(cover_palette(&image, Color32::GREEN), [Color32::GREEN; 3]);
        let blue = Color32::from_rgb(45, 105, 216);
        for i in 0..12 {
            image.put_pixel(i, 0, image::Rgba(blue.to_array()));
        }
        assert_eq!(cover_palette(&image, Color32::WHITE), [blue; 3]);
        image.put_pixel(0, 1, image::Rgba([17, 241, 17, 255]));
        let colors = cover_palette(&image, Color32::RED);
        assert_eq!(colors[0], blue);
        assert_eq!(colors[2], Color32::from_rgb(17, 241, 17));
        assert_ne!(colors[1], blue);
        image.put_pixel(0, 2, image::Rgba([242, 219, 62, 205]));
        assert!(cover_palette(&image, Color32::RED).contains(&Color32::from_rgb(242, 219, 62)));
    }
}
