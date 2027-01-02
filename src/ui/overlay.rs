//! Independent desktop overlays. Geometry is kept in logical screen points.
//! They exist only while an active item can supply the content.
use super::*;
mod cockpit;
mod glass;
#[cfg_attr(target_os = "linux", path = "overlay/linux.rs")]
#[cfg_attr(target_os = "macos", path = "overlay/macos.rs")]
mod native;
#[cfg(target_os = "linux")]
use crate::linux::bounds;
#[cfg(target_os = "macos")]
use crate::macos::bounds;

#[derive(Default)]
pub struct Overlays {
    epoch: [u32; OVERLAY_COUNT],
    visible: [bool; OVERLAY_COUNT],
    prepared: [Option<(Vec2, bool)>; OVERLAY_COUNT],
    glass: [glass::Surface; 2],
    composition: native::Backdrop,
    #[cfg(target_os = "linux")]
    composited: bool,
    #[cfg(target_os = "linux")]
    drag: [native::Drag; OVERLAY_COUNT],
    cockpit: cockpit::Cockpit,
    paused: bool,
    changed: Option<Instant>,
    on_top: bool,
    #[cfg(debug_assertions)]
    pub capture: Option<PathBuf>,
    #[cfg(debug_assertions)]
    pending: [bool; OVERLAY_COUNT],
}
#[cfg(windows)]
fn bounds(ctx: &Context) -> Rect {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    let factor = ctx.pixels_per_point();
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    r(
        x as f32 / factor,
        y as f32 / factor,
        w as f32 / factor,
        h as f32 / factor,
    )
}
#[cfg(debug_assertions)]
fn capture_overlay(child: &Context, file: PathBuf) {
    let callback = eframe::egui_glow::CallbackFn::new(move |info, painter| {
        super::smoke::save_image(&file, &painter.read_screen_rgba(info.screen_size_px));
        #[cfg(unix)]
        if file.ends_with("cockpit-overlay.png") {
            let _ = std::fs::write(
                file.with_file_name("cockpit.flags"),
                native::cockpit_flags(),
            );
        }
        #[cfg(windows)]
        if file.ends_with("cockpit-overlay.png") {
            use windows_sys::Win32::{
                Graphics::{Gdi::WindowFromDC, OpenGL::wglGetCurrentDC},
                UI::WindowsAndMessaging::{
                    GetWindowLongW, GWL_EXSTYLE, WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                },
            };
            // SAFETY: Only inspect the current test viewport while drawing it.
            let flags =
                unsafe { GetWindowLongW(WindowFromDC(wglGetCurrentDC()), GWL_EXSTYLE) } as u32;
            let required = WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST;
            let status = if flags & required == required {
                "ok".to_owned()
            } else {
                format!("0x{flags:X}")
            };
            let _ = std::fs::write(file.with_file_name("cockpit.flags"), status);
        }
    });
    child
        .layer_painter(LayerId::new(
            egui::Order::Foreground,
            Id::new("overlay capture"),
        ))
        .add(egui::PaintCallback {
            rect: child.screen_rect(),
            callback: std::sync::Arc::new(callback),
        });
}

impl Overlays {
    #[cfg(windows)]
    pub(super) fn player_backdrop(
        &self,
        hwnd: Option<isize>,
        size: [u32; 2],
        radius: f32,
    ) -> liquid::Background {
        self.composition.player(hwnd, size, radius)
    }

    #[cfg(debug_assertions)]
    pub(super) fn capture_cockpit(&mut self, path: PathBuf) {
        self.cockpit.capture = Some(path);
        self.cockpit.offscreen = true;
    }

    #[cfg(debug_assertions)]
    pub(super) fn cockpit_status(&self) -> (bool, bool) {
        (!self.cockpit.idle(), self.cockpit.native_glass())
    }

    pub fn song_changed(&mut self) {
        self.changed = Some(Instant::now())
    }
    pub fn reset(&mut self, i: usize) {
        self.epoch[i] = self.epoch[i].wrapping_add(1);
        self.visible[i] = false
    }
    pub fn show(&mut self, ctx: &Context, core: &mut Client) {
        #[cfg(target_os = "macos")]
        if self
            .composition
            .set_blur(core.prefs.theme == AppTheme::Classic || core.prefs.system_blur)
        {
            self.prepared.fill(None);
        }
        #[cfg(target_os = "linux")]
        if !crate::linux::x11() {
            return;
        }
        #[cfg(target_os = "linux")]
        if self.composited != crate::linux::composited() {
            self.composited = crate::linux::composited();
            self.prepared.fill(None);
            self.cockpit.reset_surface();
        }
        if self.on_top != core.prefs.always_on_top {
            self.on_top = core.prefs.always_on_top;
            ctx.send_viewport_cmd(Cmd::WindowLevel(if self.on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }
        let Some(song) = core.song.clone() else {
            self.composition.hide([false; OVERLAY_COUNT]);
            self.visible = [false; OVERLAY_COUNT];
            self.cockpit.clear();
            return;
        };
        if core.paused != self.paused || core.prefs.island && !self.visible[2] {
            self.paused = core.paused;
            self.song_changed();
        }
        let p = &core.prefs;
        let show = [
            p.floating_lyrics,
            p.song_card && (!core.paused || p.card_paused),
            p.island,
        ];
        self.composition.hide(show);
        if !show.iter().any(|v| *v) && !p.cockpit.enabled && self.cockpit.idle() {
            self.visible = show;
            return;
        }
        let locked = p.overlay_locked;
        let english = p.language == "en";
        let expanded = p.island_expand
            && self
                .changed
                .is_some_and(|v| v.elapsed().as_secs_f32() < p.island_time);
        if expanded && p.island {
            ctx.request_repaint_after(Duration::from_millis(100))
        }
        let art = core.art.get(&song.cover, song.src);
        if p.cockpit.enabled || !self.cockpit.idle() {
            #[cfg(debug_assertions)]
            if self.capture.is_some() {
                self.cockpit.offscreen = !cfg!(target_os = "macos");
            }
            self.cockpit
                .show(ctx, core, &song, art.as_ref(), &self.composition);
        }
        #[cfg(target_os = "linux")]
        let monitor = crate::linux::monitor(ctx, None);
        #[cfg(target_os = "macos")]
        let monitor = crate::macos::monitor(ctx, None);
        #[cfg(unix)]
        let screen = monitor.size();
        #[cfg(windows)]
        let screen = ctx.input(|i| i.viewport().monitor_size.unwrap_or(vec2(1366., 768.)));
        let desktop = bounds(ctx);
        let titles = [
            "AuralisMusic · 桌面歌词",
            "AuralisMusic · 歌曲卡片",
            "AuralisMusic · 灵动岛",
        ];
        for i in 0..OVERLAY_COUNT {
            if !show[i] {
                self.visible[i] = false;
                continue;
            }
            let p = &core.prefs;
            let (w, h, mut scale) = match i {
                0 => (
                    if p.lyric_side == 2 { 780. } else { 536. },
                    108.,
                    p.lyric_size,
                ),
                1 => (350., 120., p.overlay_scale),
                _ => {
                    if expanded {
                        (332., 82., p.island_scale)
                    } else {
                        (245., 48., p.island_scale)
                    }
                }
            };
            scale = scale.min((screen.x - 40.).max(300.) / w);
            let size = vec2(w, h) * scale;
            let default = match i {
                0 => match p.lyric_side {
                    0 => pos2(26., (screen.y - size.y) * 0.48),
                    1 => pos2(screen.x - size.x - 26., (screen.y - size.y) * 0.48),
                    _ => pos2((screen.x - size.x) * 0.5, screen.y - size.y - 92.),
                },
                1 => pos2(24., screen.y - size.y - 82.),
                _ => pos2((screen.x - size.x) * 0.5, 18.),
            };
            #[cfg(unix)]
            let default = default + monitor.min.to_vec2();
            // Store the anchor, not the left edge, so the island stays centred
            // through its expanded and compact layouts.
            let offset = if i == 2 {
                vec2(size.x * 0.5, 0.)
            } else {
                Vec2::ZERO
            };
            let pos = p.overlay_pos[i]
                .map(|v| pos2(v[0], v[1]) - offset)
                .filter(|v| {
                    desktop.intersect(Rect::from_min_size(*v, size)).area() > size.x * size.y * 0.35
                })
                .unwrap_or(default);
            #[cfg(debug_assertions)]
            let pos = if self.capture.is_some() && !cfg!(target_os = "macos") {
                pos2(-2800., -2450. + i as f32 * 200.)
            } else {
                pos
            };
            let first = !self.visible[i];
            self.visible[i] = true;
            let id = ViewportId::from_hash_of(("AuralisMusic_overlay", i, self.epoch[i]));
            let builder = ViewportBuilder::default()
                .with_title(titles[i])
                .with_decorations(false)
                .with_transparent(true)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_always_on_top()
                .with_mouse_passthrough(locked)
                .with_inner_size(size)
                .with_position(pos);
            #[cfg(target_os = "linux")]
            let builder = native::overlay_builder(builder);
            let mut close = false;
            let mut action = None;
            ctx.show_viewport_immediate(id, builder, |child, class| {
                if class == ViewportClass::Embedded {
                    return;
                }
                // A new XWayland surface can still carry its temporary frame
                // origin. Apply the logical anchor once as the window opens.
                #[cfg(target_os = "linux")]
                if first {
                    child.send_viewport_cmd(Cmd::OuterPosition(pos));
                }
                let state = (
                    child.screen_rect().size() * child.pixels_per_point(),
                    locked,
                );
                if first || self.prepared[i] != Some(state) {
                    self.prepared[i] = self
                        .composition
                        .prepare(child, i, scale, titles[i])
                        .then_some(state);
                }
                close = child.input(|i| i.viewport().close_requested());
                #[cfg(any(windows, target_os = "macos"))]
                if !first && !locked {
                    let rect = child.input(|i| i.viewport().outer_rect);
                    if let Some(b) =
                        rect.filter(|b| (b.size() - size).length() < 2.5 && b.is_positive())
                    {
                        if (b.min - pos).length() > 2.5 && desktop.contains(b.center()) {
                            core.prefs.overlay_pos[i] = Some((b.min + offset).into());
                        }
                    }
                }
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(child, |ui| {
                        let mut c = Canvas::new(ui, english, Some(scale));
                        c.glass = i != 0 && core.prefs.theme == AppTheme::LiquidGlass;
                        let area = r(0., 0., c.w, c.h);
                        let drag = c.drag(("overlay-drag", i), area);
                        #[cfg(any(windows, target_os = "macos"))]
                        if drag.start && !locked {
                            child.send_viewport_cmd(Cmd::StartDrag)
                        }
                        #[cfg(target_os = "linux")]
                        if !locked {
                            if let Some(anchor) =
                                self.drag[i].update(child, drag, offset, size, desktop)
                            {
                                core.prefs.overlay_pos[i] = Some(anchor.into());
                            }
                        }
                        if drag.dbl && !locked {
                            action = Some(0)
                        }
                        let hover = c.inside(area) && !locked;
                        let accent = art.as_ref().map_or(ACCENT, |a| a.accent);
                        if i != 0 {
                            let (rad, transparency) = if i == 1 {
                                (24., core.prefs.card_transparency)
                            } else {
                                (c.h * 0.5, core.prefs.island_transparency)
                            };
                            self.glass[i - 1].draw(&c, rad, transparency, hover);
                        }
                        match i {
                            0 => lyrics(&c, core, &song, accent),
                            1 => {
                                action =
                                    card(&c, core, &song, art.as_ref(), accent, locked).or(action)
                            }
                            _ => island(&c, core, &song, art.as_ref(), accent, expanded, hover),
                        }
                        if hover {
                            let x = if i == 2 { c.w - 21. } else { c.w - 16. };
                            let y = if i == 2 { c.h / 2. } else { 16. };
                            c.dot(pos2(x, y), 11., black(160));
                            if c.btn(
                                ("overlay-close", i),
                                square(x, y, 24.),
                                Icon::X,
                                13.,
                                c.t("关闭悬浮窗", "Close overlay"),
                            )
                            .click
                            {
                                close = true
                            }
                        }
                    });
                #[cfg(target_os = "linux")]
                if i == 0 && self.prepared[i].is_some() {
                    self.composition.clip_lyrics(child, i);
                }
                #[cfg(debug_assertions)]
                if let Some(dir) = &self.capture {
                    let file = dir.join(format!("overlay-{i}.png"));
                    if !self.pending[i] && !first {
                        self.pending[i] = true;
                        capture_overlay(child, file);
                    }
                }
            });
            if close {
                match i {
                    0 => core.prefs.floating_lyrics = false,
                    1 => core.prefs.song_card = false,
                    _ => core.prefs.island = false,
                }
            }
            match action {
                Some(0) => core.toggle(),
                Some(1) => core.advance(false),
                Some(2) => core.advance(true),
                _ => {}
            }
        }
    }
}

enum TextLayer {
    Lyric(f32),
    Glass(f32),
}

const CARDINALS: [Vec2; 4] = [vec2(-1., 0.), vec2(1., 0.), vec2(0., -1.), vec2(0., 1.)];

// At high transparency a white desktop can wash out even bold labels.
// Strengthen just the glyph shadows, without dimming the surrounding glass.
fn glass_contrast(transparency: f32) -> f32 {
    ((transparency - 0.48) / 0.42).clamp(0., 1.)
}

fn glass_icon(c: &Canvas, icon: Icon, at: Pos2, size: f32, contrast: f32) {
    let edge = 0.9_f32.max(0.8 / (c.s * c.ctx().pixels_per_point()));
    for delta in CARDINALS {
        c.icon(
            icon,
            at + delta * edge,
            size,
            black((19. + 86. * contrast) as u8),
        );
    }
    c.icon(icon, at + vec2(0., 1.3), size, black(78));
    c.icon(icon, at, size, white(248));
}

// Reuse a single glyph layout for both the soft edge and the foreground.
// The halo follows the glyph masks, leaving the rest of the window clear.
fn foreground(c: &Canvas, text: &str, area: Rect, size: f32, weight: u8, ink: C, layer: TextLayer) {
    use egui::text::{LayoutJob, TextWrapping};
    let bounds = c.rect(area);
    if text.is_empty() || bounds.width() < 2. {
        return;
    }
    let mut job = LayoutJob::simple(
        text.replace(['\r', '\n'], " "),
        c.font(size, weight),
        C::WHITE,
        bounds.width(),
    );
    job.wrap = TextWrapping::truncate_at_width(bounds.width());
    let galley = c.p.layout_job(job);
    let (sung, contrast) = match layer {
        TextLayer::Lyric(p) => (Some(p), 1.),
        TextLayer::Glass(strength) => (None, strength),
    };
    let origin = if sung.is_some() {
        bounds.center() - galley.size() * 0.5
    } else {
        bounds.left_center() - vec2(0., galley.size().y * 0.5)
    };
    let paint = |at, color| {
        c.p.galley_with_override_text_color(at, galley.clone(), color)
    };
    let pixel = 1. / c.ctx().pixels_per_point();
    let edge = (size * c.s * 0.037).max(pixel);
    let shade = (17. + 59. * contrast) as u8;
    for delta in CARDINALS {
        paint(origin + delta * edge, black(shade));
    }
    if contrast > 0.55 {
        let diagonal = black(((contrast - 0.55) * 85.) as u8);
        for delta in [vec2(-1., -1.), vec2(1., -1.), vec2(-1., 1.), vec2(1., 1.)] {
            paint(origin + delta * (edge * 0.75), diagonal);
        }
    }
    paint(
        origin + vec2(0., 1.55 * edge),
        black((60. + 33. * contrast) as u8),
    );
    if let Some(p) = sung.filter(|p| *p < 1.) {
        let mut left = bounds;
        left.max.x = origin.x + galley.size().x * p.clamp(0., 1.);
        let mut right = bounds;
        right.min.x = left.max.x;
        c.p.with_clip_rect(right).galley_with_override_text_color(
            origin,
            galley.clone(),
            white(162),
        );
        c.p.with_clip_rect(left)
            .galley_with_override_text_color(origin, galley, ink);
    } else {
        paint(origin, ink);
    }
}
fn lyrics(c: &Canvas, core: &Client, song: &Song, accent: C) {
    let p = &core.prefs;
    let now = core.lyric_pos();
    let line = crate::lyrics::active(&core.lines, now).and_then(|index| core.lines.get(index));
    let main = line
        .map(|v| v.text.as_str())
        .filter(|v| !v.is_empty())
        .unwrap_or(&song.title);
    let artist = song.artist();
    let sub = if let Some(l) = line {
        if p.translation {
            l.translation.as_str()
        } else {
            ""
        }
    } else {
        &artist
    };
    let f = (c.time * 0.19) as f32;
    let col = match p.lyric_color {
        1 => C::WHITE,
        2 => ACCENT,
        3 => C::from_rgb(p.lyric_rgb[0], p.lyric_rgb[1], p.lyric_rgb[2]),
        4 => egui::ecolor::Hsva::new(f.fract(), 0.7, 1., 1.).into(),
        5 => mix(
            C::from_rgb(88, 255, 204),
            C::from_rgb(162, 129, 255),
            f.sin() * 0.5 + 0.5,
        ),
        _ => accent,
    };
    let width = c.w - 56.;
    let natural = c.width(main, 31., BOLD);
    let size = (31. * (width / natural.max(1.)).min(1.)).max(17.);
    let b = center(
        c.w / 2.,
        if sub.is_empty() {
            c.h / 2.
        } else {
            c.h / 2. - 14.
        },
        width,
        46.,
    );
    let portion = if p.words {
        line.map_or(1., |v| v.progress(now))
    } else {
        1.
    };
    foreground(
        c,
        main,
        b,
        size,
        BOLD,
        mix(C::WHITE, col, p.lyric_tint),
        TextLayer::Lyric(portion),
    );
    if !sub.is_empty() {
        let second = center(c.w / 2., c.h / 2. + 20., width, 28.);
        foreground(c, sub, second, 18., MED, white(244), TextLayer::Lyric(1.));
    }
}
fn progress(c: &Canvas, core: &Client, b: Rect, col: C) {
    let p = (core.position() as f32 / core.duration().max(1) as f32).min(1.);
    c.fill(b.translate(vec2(0., 0.6)), b.height() / 2., black(54));
    c.fill(b, b.height() / 2., white(82));
    if p > 0. {
        c.fill(
            r(b.left(), b.top(), b.width() * p, b.height()),
            b.height() / 2.,
            col,
        )
    }
}
fn card(
    c: &Canvas,
    core: &Client,
    song: &Song,
    pic: Option<&Art>,
    accent: C,
    locked: bool,
) -> Option<usize> {
    let contrast = glass_contrast(core.prefs.card_transparency);
    let cover = r(15., 15., 90., 90.);
    c.blur(cover.translate(vec2(0., 2.)), 16., 9., black(52));
    c.album(pic, cover, 16.);
    c.stroke(cover, 16., 1., white(55));
    foreground(
        c,
        &song.title,
        r(121., 12., 194., 27.),
        19.,
        BOLD,
        C::WHITE,
        TextLayer::Glass(contrast),
    );
    foreground(
        c,
        &song.artist(),
        r(121., 39., 208., 21.),
        14.,
        MED,
        white(225),
        TextLayer::Glass(contrast),
    );
    progress(
        c,
        core,
        r(122., 70., 208., 3.5),
        mix(accent, C::WHITE, 0.38),
    );
    foreground(
        c,
        &format!("{} / {}", fmt_ms(core.position()), fmt_ms(core.duration())),
        r(122., 81., 111., 24.),
        13.,
        MED,
        white(235),
        TextLayer::Glass(contrast),
    );
    for (i, icon) in [
        Icon::Prev,
        if core.paused { Icon::Play } else { Icon::Pause },
        Icon::Next,
    ]
    .iter()
    .enumerate()
    {
        let b = square(250. + i as f32 * 34., 93., 30.);
        let mut size = if i == 1 { 18. } else { 16. };
        if !locked {
            let hit = c.hit(("mini-transport", i), b);
            if hit.click {
                return Some([1, 0, 2][i]);
            }
            if hit.hover > 0. {
                c.dot(b.center(), 15., white((39. * hit.hover) as u8));
            }
            if hit.down {
                size *= 0.89;
            }
        }
        glass_icon(c, *icon, b.center(), size, contrast);
    }
    None
}
fn island(
    c: &Canvas,
    core: &Client,
    song: &Song,
    pic: Option<&Art>,
    accent: C,
    expanded: bool,
    hover: bool,
) {
    let contrast = glass_contrast(core.prefs.island_transparency);
    let size = if expanded { 55. } else { 32. };
    let left = if expanded { 14. } else { 9. };
    c.album(pic, square(left + size / 2., c.h / 2., size), size * 0.32);
    let x = left + size + 12.;
    let space = c.w - x - 63.;
    foreground(
        c,
        &song.title,
        r(x, if expanded { 14. } else { 9. }, space, 29.),
        if expanded { 18. } else { 15. },
        BOLD,
        C::WHITE,
        TextLayer::Glass(contrast),
    );
    if expanded {
        foreground(
            c,
            &song.artist(),
            r(x, 41., space, 22.),
            14.,
            MED,
            white(225),
            TextLayer::Glass(contrast),
        );
        progress(c, core, r(x, 66., space, 2.), mix(accent, C::WHITE, 0.35));
    }
    if !hover {
        if core.paused {
            glass_icon(c, Icon::Pause, pos2(c.w - 35., c.h / 2.), 18., contrast)
        } else {
            for j in 0..6 {
                let a = core.bands[j * core.bands.len() / 6].clamp(0., 1.);
                let bar = 5. + a * 18. + (c.time as f32 * 6. + j as f32 * 1.3).sin() * 1.6;
                let b = center(c.w - 47. + 5. * j as f32, c.h / 2., 3., bar);
                c.fill(b.expand(0.75), 2., black((16. + 76. * contrast) as u8));
                c.fill(b, 2., mix(accent, FG, 0.52));
            }
        }
    }
}
