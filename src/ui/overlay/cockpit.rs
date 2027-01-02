//! A fixed, input-transparent lyric viewport on the player's monitor.
//! A clock independent of the player window keeps the HUD moving when minimized.
use super::*;
#[cfg(target_os = "linux")]
use crate::linux::{cursor, monitor};
use crate::lyrics::{self, Line};
#[cfg(target_os = "macos")]
use crate::macos::{cursor, monitor};
use std::collections::BTreeMap;
#[cfg(windows)]
mod lens;
mod motion;
mod text;
use self::text::{Ink, Label};
use motion::{Motion, Theme};

pub(super) const TITLE: &str = "AuralisMusic · 驾驶舱歌词";
const WIDTH: f32 = 300.;
const MARGIN: f32 = 36.;
const CURRENT: f32 = 21.;
const OTHER: f32 = 15.;
const SUB: f32 = 11.;
const SPACING: f32 = 1.1;
const VISIBLE: f32 = 7.;

#[derive(Default)]
pub(super) struct Cockpit {
    last: Option<Instant>,
    start: Option<Instant>,
    appear: f32,
    song: String,
    motion: Motion,
    #[cfg(windows)]
    lens: Option<lens::Lens>,
    old: Theme,
    next: Theme,
    transition: f32,
    cache: BTreeMap<usize, Block>,
    style: Option<(u32, bool, bool)>,
    screen: Option<Rect>,
    position: Option<Pos2>,
    prepared: Option<Vec2>,
    #[cfg(debug_assertions)]
    pub(super) capture: Option<PathBuf>,
    #[cfg(debug_assertions)]
    pub(super) offscreen: bool,
}

struct Block {
    original: String,
    translation: String,
    main: Label,
    sub: Label,
    height: f32,
}
impl Block {
    fn new(c: &Canvas, header: bool, body: &str, sub: &str, row_h: f32, glass: bool) -> Self {
        let main = Label::layout(
            c,
            body,
            if header { 16. } else { CURRENT },
            if header { 1 } else { 3 },
            glass,
        );
        let second = Label::layout(
            c,
            sub,
            if header { 11.5 } else { SUB },
            if header { 1 } else { 2 },
            glass,
        );
        let height = if header {
            row_h.max(if sub.is_empty() { 32. } else { 38. })
        } else {
            row_h
                + SPACING
                    * (CURRENT * main.lines.len().saturating_sub(1) as f32
                        + SUB * second.lines.len().saturating_sub(1) as f32)
        };
        Self {
            original: body.to_owned(),
            translation: sub.to_owned(),
            main,
            sub: second,
            height,
        }
    }
}

fn letters(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}
fn sung(line: &Line, now: u64, next: Option<u64>, visible: usize) -> f32 {
    if now < line.ms {
        return 0.;
    }
    if line.words.is_empty() {
        return visible as f32
            * next.map_or(1., |end| {
                ((now - line.ms) as f32 / end.saturating_sub(line.ms).max(1) as f32).clamp(0., 1.)
            });
    }
    let mut amount = 0.;
    for w in &line.words {
        let t = (now.saturating_sub(w.start) as f32 / w.len.max(1) as f32).min(1.);
        amount += letters(&w.text) as f32 * t;
        if t < 1. {
            break;
        }
    }
    let length = letters(&line.text).max(1) as f32;
    amount.min(length) / length * visible as f32
}

#[cfg(windows)]
fn cursor() -> Option<Pos2> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: One cursor sample is used for this frame's spring input only.
    (unsafe { GetCursorPos(&mut p) } != 0).then(|| pos2(p.x as f32, p.y as f32))
}

#[cfg(windows)]
fn monitor(ctx: &Context, previous: Option<Rect>) -> Rect {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };
    let (window, minimized, size) = ctx.input(|i| {
        let v = i.viewport();
        (v.outer_rect, v.minimized.unwrap_or(false), v.monitor_size)
    });
    let factor = ctx.pixels_per_point();
    if let Some(win) = window.filter(|w| !minimized && w.is_positive() && w.top() > -30000.) {
        let center = win.center();
        let p = POINT {
            x: (center.x * factor) as i32,
            y: (center.y * factor) as i32,
        };
        // SAFETY: The returned monitor is borrowed. We only read its bounds.
        unsafe {
            let h = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
            let mut info = std::mem::zeroed::<MONITORINFO>();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as _;
            if !h.is_null() && GetMonitorInfoW(h, &mut info) != 0 {
                let m = info.rcMonitor;
                return Rect::from_min_max(
                    pos2(m.left as f32 / factor, m.top as f32 / factor),
                    pos2(m.right as f32 / factor, m.bottom as f32 / factor),
                );
            }
        }
    }
    previous.unwrap_or_else(|| Rect::from_min_size(Pos2::ZERO, size.unwrap_or(vec2(1366., 768.))))
}

fn placement(screen: Rect, right: bool, row_h: f32) -> (Pos2, Vec2, f32) {
    let scale = (screen.width() / 1280.)
        .min(screen.height() / 800.)
        .max(0.5);
    let size = vec2(WIDTH + MARGIN * 2., row_h * (VISIBLE + 1.) + 42.) * scale;
    let x = if right {
        screen.right() - size.x
    } else {
        screen.left()
    };
    (pos2(x, screen.center().y - size.y * 0.5), size, scale)
}

impl Cockpit {
    #[cfg(target_os = "linux")]
    pub(super) fn reset_surface(&mut self) {
        self.prepared = None;
    }
    pub fn idle(&self) -> bool {
        self.last.is_none()
    }
    pub fn clear(&mut self) {
        if !self.idle() {
            *self = Self::default();
        }
    }
    pub fn show(
        &mut self,
        ctx: &Context,
        core: &mut Client,
        song: &Song,
        art: Option<&Art>,
        backdrop: &native::Backdrop,
    ) {
        let settings = &core.prefs.cockpit;
        let now = Instant::now();
        let elapsed = self
            .last
            .replace(now)
            .map_or(0.016, |prev| now.duration_since(prev).as_secs_f32());
        let gap = elapsed > 0.25;
        let dt = elapsed.clamp(0.001, 0.05);
        let want = if settings.enabled { 1. } else { 0. };
        self.appear += (want - self.appear) * (1. - (-dt / 0.15).exp());
        if !settings.enabled && self.appear < 0.01 {
            self.clear();
            return;
        }
        let key = song.key();
        let changed = key != self.song;
        if changed {
            self.song = key;
            self.cache.clear();
            self.start = Some(now);
        }
        // Retain the previous palette only while the next cover is loading.
        let waiting = art.is_none()
            && !song.cover.is_empty()
            && self.start.is_some_and(|s| s.elapsed().as_secs_f32() < 1.4);
        let theme = if waiting {
            self.next
        } else {
            art.map(Theme::art).unwrap_or_default()
        };
        if theme != self.next {
            self.old = self.old.blend(self.next, self.transition);
            self.next = theme;
            self.transition = if gap || self.prepared.is_none() {
                1.
            } else {
                0.
            };
        }
        self.transition = (self.transition + dt / 0.6).min(1.);
        let pos_ms = core.lyric_pos();
        let current = lyrics::active(&core.lines, pos_ms).map_or(0, |index| index + 1);
        let right = settings.side == 1;
        let screen = monitor(ctx, self.screen);
        self.screen = Some(screen);
        let row_h = if settings.translation { 44. } else { 32. };
        let (pos, size, scale) = placement(screen, right, row_h);
        let mouse = if settings.inertia {
            let density = if cfg!(target_os = "macos") {
                ctx.zoom_factor()
            } else {
                ctx.pixels_per_point()
            };
            cursor().map(|p| p / (scale * density))
        } else {
            None
        };
        self.motion.update(
            current,
            dt,
            changed || gap || self.prepared.is_none(),
            mouse,
        );
        let animate = core.playing()
            || self.motion.moving()
            || self.transition < 1.
            || (self.appear - want).abs() > 0.003
            || matches!(settings.colors, 3 | 4);
        if animate || settings.inertia || settings.glass || waiting {
            ctx.request_repaint_after(Duration::from_millis(if animate { 16 } else { 40 }));
        }
        #[cfg(debug_assertions)]
        let pos = if self.offscreen {
            pos2(-3400., -1860.)
        } else {
            pos
        };
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_decorations(false)
            .with_taskbar(false)
            .with_active(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_mouse_passthrough(true)
            .with_clamp_size_to_monitor_size(false)
            .with_position(pos)
            .with_inner_size(size);
        #[cfg(target_os = "linux")]
        let builder = native::overlay_builder(builder);
        let id = ViewportId::from_hash_of("AuralisMusic.cockpit");
        let mut close = false;
        ctx.show_viewport_immediate(id, builder, |child, class| {
            if class == ViewportClass::Embedded {
                return;
            }
            close = child.input(|i| i.viewport().close_requested());
            if self.position != Some(pos) {
                child.send_viewport_cmd(Cmd::OuterPosition(pos));
                self.position = Some(pos);
            }
            let size_px = child.screen_rect().size() * child.pixels_per_point();
            if self.prepared != Some(size_px) {
                self.prepared = backdrop
                    .prepare(child, OVERLAY_COUNT, scale, TITLE)
                    .then_some(size_px);
            }
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(child, |ui| {
                    let c = Canvas::new(ui, core.prefs.language == "en", Some(scale));
                    self.paint(&c, core, song, current, pos_ms, row_h);
                });
            #[cfg(target_os = "linux")]
            if self.prepared.is_some() {
                backdrop.clip_lyrics(child, OVERLAY_COUNT);
            }
            #[cfg(debug_assertions)]
            if let Some(path) = self.capture.take() {
                super::capture_overlay(child, path);
            }
        });
        if close {
            core.prefs.cockpit.enabled = false;
            self.clear();
        }
    }

    fn paint(
        &mut self,
        c: &Canvas,
        core: &Client,
        song: &Song,
        current: usize,
        pos_ms: u64,
        row_h: f32,
    ) {
        let p = &core.prefs.cockpit;
        let right = p.side == 1;
        let style = (
            (c.s * c.ctx().pixels_per_point()).to_bits(),
            p.translation,
            p.glass,
        );
        if self.style != Some(style) {
            self.cache.clear();
            self.style = Some(style);
        }
        #[cfg(windows)]
        let mut glass_parts = Vec::new();
        let theme = self.old.blend(self.next, self.transition);
        let time = c.time.rem_euclid(3600.) as f32;
        let beat = if core.playing() {
            core.bands[1..6]
                .iter()
                .copied()
                .fold(0., f32::max)
                .clamp(0., 1.)
        } else {
            0.
        };
        let pulse = 0.8 + 0.25 * beat;
        let anchor = if right { c.w - MARGIN } else { MARGIN } + self.motion.offset.x;
        let center = c.h * 0.5 + self.motion.offset.y;
        let scroll = self.motion.row.clamp(0., core.lines.len() as f32);
        let active = scroll.floor() as usize;
        let first = active.saturating_sub(5);
        let last = (active + 6).min(core.lines.len());
        let mut centers = [0f32; 12];
        self.cache.retain(|&row, _| row >= first && row <= last);
        let mut prev_h = 0.;
        // Only a small window is measured, even for very long transcripts.
        // Layout at the largest size keeps wrapping stable during interpolation.
        let header = if first == 0 {
            Some((format!("♪ {}", song.title), song.artist()))
        } else {
            None
        };
        for row in first..=last {
            let (body, sub) = if row == 0 {
                let (title, artist) = header.as_ref().unwrap();
                (title.as_str(), artist.as_str())
            } else {
                let l = &core.lines[row - 1];
                (
                    l.text.as_str(),
                    if p.translation {
                        l.translation.as_str()
                    } else {
                        ""
                    },
                )
            };
            let block = self
                .cache
                .entry(row)
                .or_insert_with(|| Block::new(c, row == 0, body, sub, row_h, p.glass));
            if block.original != body || block.translation != sub {
                *block = Block::new(c, row == 0, body, sub, row_h, p.glass);
            }
            if row > first {
                centers[row - first] = centers[row - first - 1] + (prev_h + block.height) * 0.5;
            }
            prev_h = block.height;
        }
        let a = centers[active - first];
        let b = centers[(active + 1).min(last) - first];
        let middle = a + (b - a) * scroll.fract();
        let focus = centers[current.clamp(first, last) - first] - middle;
        let guide_x = anchor + if right { 14. } else { -14. };
        let color = theme.ink(p, 0.5, current, time);
        guide(
            c,
            pos2(guide_x, center),
            row_h,
            focus,
            self.appear,
            color,
            pulse,
        );
        for row in first..=last {
            let off = centers[row - first] - middle;
            let edge = ((VISIBLE * 0.5 + 0.35 - off.abs() / row_h) / 1.6).clamp(0., 1.);
            let fade = edge * edge * (3. - 2. * edge) * self.appear;
            if fade < 0.005 {
                continue;
            }
            let emph = (1. - (row as f32 - scroll).abs()).clamp(0., 1.);
            let block = &self.cache[&row];
            let size = if row == 0 {
                16.
            } else {
                OTHER + (CURRENT - OTHER) * emph
            };
            let sub_size = if row == 0 { 11.5 } else { SUB };
            let main_h = block.main.height(size);
            let sub_h = block.sub.height(sub_size);
            let gap = if sub_h > 0. { 4. } else { 0. };
            let top = center + off - (main_h + gap + sub_h) * 0.5;
            let mut progress = if row == current && row > 0 && core.prefs.words {
                Some(sung(
                    &core.lines[row - 1],
                    pos_ms,
                    core.lines.get(row).map(|l| l.ms),
                    block.main.count,
                ))
            } else {
                None
            };
            for (label, sz, max_sz, y, secondary) in [
                (
                    &block.main,
                    size,
                    if row == 0 { 16. } else { CURRENT },
                    top,
                    false,
                ),
                (&block.sub, sub_size, sub_size, top + main_h + gap, true),
            ] {
                let opacity = if secondary {
                    0.33 + 0.43 * emph
                } else {
                    0.47 + 0.53 * emph
                };
                for (line_i, strip) in label.lines.iter().enumerate() {
                    let line_y = y + sz * 0.5 + sz * SPACING * line_i as f32;
                    let projection = strip.projection(line_y, anchor, center, sz / max_sz, right);
                    #[cfg(windows)]
                    if p.glass && fade > 0.12 {
                        glass_parts.push((strip, projection));
                    }
                    strip.paint(
                        c,
                        projection,
                        &Ink {
                            theme,
                            prefs: p,
                            row,
                            time,
                            alpha: opacity * fade,
                            glow: pulse * (0.24 + 0.54 * emph),
                            progress: if secondary { None } else { progress },
                        },
                    );
                    if let Some(amount) = &mut progress {
                        *amount -= strip.characters() as f32;
                    }
                }
            }
        }
        #[cfg(windows)]
        if p.glass {
            self.lens
                .get_or_insert_with(Default::default)
                .present(c, &glass_parts, self.appear);
        } else {
            self.lens = None;
        }
    }
    #[cfg(debug_assertions)]
    pub(super) fn native_glass(&self) -> bool {
        #[cfg(windows)]
        {
            self.lens.as_ref().is_some_and(lens::Lens::active)
        }
        #[cfg(unix)]
        {
            false
        }
    }
}

fn guide(c: &Canvas, origin: Pos2, row_h: f32, focus: f32, appear: f32, color: C, pulse: f32) {
    let height = row_h * VISIBLE * 0.5;
    let mut mesh = Mesh::default();
    let tint = mix(C::WHITE, color, 0.35);
    for (y, opacity) in [(-height, 0.), (0., 0.43), (height, 0.)] {
        for x in [-0.65, 0.65] {
            mesh.colored_vertex(
                c.point(origin + vec2(x, y)),
                alpha(tint, (opacity * appear * 255.) as u8),
            );
        }
    }
    mesh.indices
        .extend_from_slice(&[0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
    c.p.add(Shape::mesh(mesh));
    if focus.abs() < height {
        let bar = Rect::from_center_size(origin + vec2(0., focus), vec2(3., row_h * 0.42));
        c.blur(
            bar.expand(1.7),
            2.,
            7.,
            alpha(color, (appear * pulse * 100.) as u8),
        );
        c.fill(bar, 0.6, alpha(tint, (appear * 251.) as u8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Word;
    #[test]
    fn ordinary_and_word_timed_progress_survive_wraps_and_seeking() {
        let mut line = Line {
            ms: 1000,
            text: "甲 乙丙丁".into(),
            ..Default::default()
        };
        assert_eq!(sung(&line, 900, Some(3000), 4), 0.);
        assert_eq!(sung(&line, 2000, Some(3000), 4), 2.);
        assert_eq!(sung(&line, 1700, None, 4), 4.);
        line.words = vec![
            Word {
                start: 1000,
                len: 800,
                text: "甲 乙".into(),
            },
            Word {
                start: 2100,
                len: 600,
                text: "丙丁".into(),
            },
        ];
        assert_eq!(sung(&line, 1400, None, 4), 1.);
        assert_eq!(sung(&line, 2050, None, 4), 2.);
        assert_eq!(sung(&line, 2400, None, 4), 3.);
        assert_eq!(sung(&line, 2400, None, 2), 1.5);
        assert_eq!(sung(&line, 1000, None, 4), 0.);
    }
    #[test]
    fn anchors_follow_negative_and_portrait_monitors() {
        for screen in [
            r(-1920., -300., 1920., 1080.),
            r(0., 0., 1080., 1920.),
            r(1280., 0., 2560., 1440.),
        ] {
            for right in [true, false] {
                let (pos, size, _) = placement(screen, right, 44.);
                let win = Rect::from_min_size(pos, size);
                assert!((win.center().y - screen.center().y).abs() < 0.1);
                assert!(screen.contains_rect(win));
                assert_eq!(
                    if right { win.right() } else { win.left() },
                    if right { screen.right() } else { screen.left() }
                );
            }
        }
    }
}
