//! Drawing and input helpers shared by the player themes. Coordinates use a
//! 1280 × 850 logical canvas which follows the window and per-monitor DPI.
use crate::art::Art;
use eframe::egui::{
    self,
    epaint::RectShape,
    text::{LayoutJob, TextWrapping},
    *,
};
use std::{hash::Hash, sync::Arc};

pub type C = Color32;
pub const BG: C = C::from_rgb(22, 22, 24);
pub const PANEL: C = C::from_rgb(35, 35, 38);
pub const FIELD: C = C::from_rgb(46, 46, 50);
pub const ACCENT: C = C::from_rgb(255, 53, 96);
pub const FG: C = C::from_rgb(244, 244, 246);
pub const SOFT: C = C::from_rgb(168, 168, 176);
pub const DIM: C = C::from_rgb(127, 127, 137);
pub const FAINT: C = C::from_rgb(102, 102, 110);
pub const TEXT: u8 = 0;
pub const MED: u8 = 1;
pub const BOLD: u8 = 2;
pub const DISPLAY: u8 = 3;
const FAMILIES: [&str; 4] = ["body", "medium", "semibold", "display"];

// Pin both SC faces before any system symbol or Hangul font. The first face in a
// system collection need not be Simplified Chinese or have the requested weight.
#[cfg(any(test, target_os = "macos"))]
fn macos_han(fonts: &mut FontDefinitions) {
    let faces: [(&str, &'static [u8]); 2] = [
        (
            "han",
            include_bytes!("../../assets/fonts/AuralisHan-Regular.otf"),
        ),
        (
            "han-bold",
            include_bytes!("../../assets/fonts/AuralisHan-Bold.otf"),
        ),
    ];
    for (name, data) in faces {
        // epaint already normalizes both faces to the same em. Only correct
        // the vertical gap between the CJK ink center and Inter's cap line.
        let font = FontData::from_static(data).tweak(FontTweak {
            y_offset_factor: -0.04,
            ..Default::default()
        });
        fonts.font_data.insert(name.into(), Arc::new(font));
    }
}

#[cfg(any(test, target_os = "macos"))]
fn macos_ink_offset(galley: &Galley) -> f32 {
    // Center the ink of one full-height CJK line as a unit. Preserve the
    // baseline for short marks, Latin text and multiple lines of lyrics.
    let ink = galley.mesh_bounds;
    let height = galley.size().y;
    if galley.rows.len() == 1
        && ink.height() >= height * 0.6
        && galley
            .text()
            .chars()
            .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    {
        (0.5 * height - ink.center().y).clamp(-1.5, 1.5)
    } else {
        0.
    }
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    #[cfg(target_os = "linux")]
    crate::linux::fonts(&mut fonts);
    #[cfg(target_os = "macos")]
    {
        macos_han(&mut fonts);
        crate::macos::fonts(&mut fonts);
    }
    #[cfg(windows)]
    {
        let root = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("Fonts");
        for (key, paths) in [
            (
                "han",
                &[
                    "msyh.ttc",
                    "msyh.ttf",
                    "NotoSansSC-VF.ttf",
                    "simhei.ttf",
                    "simsun.ttc",
                ][..],
            ),
            ("han-bold", &["msyhbd.ttc", "msyhbd.ttf", "simhei.ttf"][..]),
            ("symbols", &["seguisym.ttf"][..]),
            ("jp", &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"][..]),
            ("kr", &["malgun.ttf"][..]),
        ] {
            if let Some(bytes) = paths.iter().find_map(|f| std::fs::read(root.join(f)).ok()) {
                fonts
                    .font_data
                    .insert(key.into(), Arc::new(FontData::from_owned(bytes)));
            }
        }
    }
    ctx.set_fonts(player_fonts(fonts));
    ctx.set_visuals(classic_visuals());
    ctx.style_mut(|s| {
        s.animation_time = 0.15;
        s.interaction.tooltip_delay = 0.46;
        s.interaction.show_tooltips_only_when_still = true
    });
}

fn player_fonts(mut fonts: FontDefinitions) -> FontDefinitions {
    let base = fonts.families[&FontFamily::Proportional].clone();
    let inter: [&'static [u8]; 4] = [
        include_bytes!("../../assets/fonts/Inter-Regular-cut.ttf"),
        include_bytes!("../../assets/fonts/Inter-Medium-cut.ttf"),
        include_bytes!("../../assets/fonts/Inter-SemiBold-cut.ttf"),
        include_bytes!("../../assets/fonts/InterDisplay-Bold-cut.ttf"),
    ];
    for (i, face) in FAMILIES.iter().enumerate() {
        fonts
            .font_data
            .insert(face.to_string(), Arc::new(FontData::from_static(inter[i])));
        let mut names = vec![face.to_string()];
        for fallback in [
            if i >= 2 { "han-bold" } else { "han" },
            "han",
            "jp",
            "kr",
            "symbols",
            #[cfg(unix)]
            "han-fallback",
        ] {
            if fonts.font_data.contains_key(fallback) && !names.iter().any(|k| k == fallback) {
                names.push(fallback.into())
            }
        }
        names.extend(base.clone());
        if i == 0 {
            fonts
                .families
                .insert(FontFamily::Proportional, names.clone());
        }
        fonts
            .families
            .insert(FontFamily::Name((*face).into()), names);
    }
    fonts
}

pub(super) fn classic_visuals() -> Visuals {
    let mut visual = Visuals::dark();
    visual.panel_fill = C::TRANSPARENT;
    visual.window_fill = PANEL;
    visual.extreme_bg_color = C::TRANSPARENT;
    visual.selection.bg_fill = alpha(ACCENT, 110);
    visual.selection.stroke = Stroke::new(1.3_f32, FG);
    visual.widgets.inactive.fg_stroke.color = SOFT;
    visual.widgets.noninteractive.fg_stroke.color = DIM;
    visual
}
pub fn alpha(c: C, a: u8) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
pub fn white(a: u8) -> C {
    C::from_white_alpha(a)
}
pub fn black(a: u8) -> C {
    C::from_black_alpha(a)
}
pub fn mix(a: C, b: C, f: f32) -> C {
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f.clamp(0., 1.)) as u8;
    C::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn center(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_center_size(pos2(x, y), vec2(w, h))
}
pub fn square(x: f32, y: f32, size: f32) -> Rect {
    center(x, y, size, size)
}
#[derive(Default, Clone, Copy)]
pub struct Hit {
    pub over: bool,
    pub click: bool,
    pub right: bool,
    pub dbl: bool,
    pub down: bool,
    pub dragging: bool,
    pub stopped: bool,
    pub start: bool,
    pub hover: f32,
}
pub struct FieldResult {
    pub enter: bool,
    pub focus: bool,
    pub changed: bool,
}
#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Loop,
    Single,
    Shuffle,
    Queue,
    Search,
    Gear,
    Swap,
    Account,
    Heart,
    HeartOutline,
    Add,
    Check,
    X,
    Minus,
    Maximize,
    Restore,
    Down,
    Right,
    Left,
    Volume,
    Mute,
    Eq,
    Tune,
    More,
    Cloud,
    Folder,
    Note,
    Refresh,
    Clock,
    Plus,
    Music,
    Copy,
    Switch,
}
#[derive(Clone, Copy)]
pub enum Material {
    Pane,
    Dock,
    Flyout,
    Input,
    Button,
    Inset,
    Selected,
    Primary,
}

pub struct Canvas<'a> {
    pub glass: bool,
    pub(super) frost: Option<super::liquid::Frost>,
    pub ui: &'a mut Ui,
    pub p: Painter,
    pub w: f32,
    pub h: f32,
    pub s: f32,
    pub offset: Pos2,
    pub mouse: Pos2,
    pub time: f64,
    pub dt: f32,
    pub english: bool,
    pub enabled: bool,
}
impl<'a> Canvas<'a> {
    pub fn new(ui: &'a mut Ui, english: bool, scale: Option<f32>) -> Self {
        let rect = ui.max_rect();
        let o = rect.min;
        let s = scale.unwrap_or_else(|| {
            (rect.width() / 1280.)
                .min(rect.height() / 850.)
                .clamp(0.38, 1.7)
        });
        let (mouse, time, dt) = ui.input(|i| {
            (
                i.pointer
                    .interact_pos()
                    .or(i.pointer.hover_pos())
                    .unwrap_or(pos2(-10000., -10000.)),
                i.time,
                i.stable_dt.min(0.05),
            )
        });
        Self {
            glass: false,
            frost: None,
            p: ui.painter().clone(),
            ui,
            w: rect.width() / s,
            h: rect.height() / s,
            s,
            offset: o,
            mouse: ((mouse - o) / s).to_pos2(),
            time,
            dt,
            english,
            enabled: true,
        }
    }
    pub fn t<'b>(&self, zh: &'b str, en: &'b str) -> &'b str {
        if self.english {
            en
        } else {
            zh
        }
    }
    pub fn ctx(&self) -> &Context {
        self.ui.ctx()
    }
    pub fn point(&self, p: Pos2) -> Pos2 {
        self.offset + p.to_vec2() * self.s
    }
    pub fn rect(&self, rect: Rect) -> Rect {
        Rect::from_min_max(self.point(rect.min), self.point(rect.max))
    }
    pub fn clip(&mut self, rect: Rect) -> Rect {
        let old = self.p.clip_rect();
        self.p.set_clip_rect(old.intersect(self.rect(rect)));
        old
    }
    pub fn restore(&mut self, clip: Rect) {
        self.p.set_clip_rect(clip)
    }
    pub fn inside(&self, b: Rect) -> bool {
        self.enabled
            && b.contains(self.mouse)
            && self.p.clip_rect().contains(self.point(self.mouse))
    }
    pub fn scroll(&self, b: Rect) -> f32 {
        if self.inside(b) {
            self.ui.input(|i| i.smooth_scroll_delta.y / self.s)
        } else {
            0.
        }
    }
    pub fn anim(&self, id: impl Hash, on: bool) -> f32 {
        self.ctx().animate_bool_with_time(Id::new(id), on, 0.15)
    }
    pub fn hit(&self, id: impl Hash, b: Rect) -> Hit {
        self.interact(id, b, false, None)
    }
    pub fn drag(&self, id: impl Hash, b: Rect) -> Hit {
        self.interact(id, b, true, None)
    }
    pub fn hint(&self, id: impl Hash, b: Rect, tip: &str) -> Hit {
        self.interact(id, b, false, Some(tip))
    }
    fn interact(&self, id: impl Hash, b: Rect, drag: bool, tip: Option<&str>) -> Hit {
        if !self.enabled {
            return Hit::default();
        }
        let id = Id::new(("action", id));
        let br = self.rect(b).intersect(self.p.clip_rect());
        if !br.is_positive() {
            return Hit::default();
        }
        let resp = self.ui.interact(
            br,
            id,
            if drag {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        let over = resp.hovered();
        let down = resp.is_pointer_button_down_on();
        if over || down {
            self.ctx().set_cursor_icon(CursorIcon::PointingHand)
        }
        let mut h = Hit {
            over,
            click: resp.clicked(),
            right: resp.secondary_clicked(),
            dbl: resp.double_clicked(),
            down,
            dragging: resp.dragged(),
            stopped: resp.drag_stopped(),
            start: resp.drag_started(),
            hover: 0.,
        };
        h.hover = self.anim(id.with("hover"), over || down);
        if let Some(tip) = tip {
            if over && !tip.is_empty() {
                resp.on_hover_text(tip);
            }
        }
        h
    }
    pub fn liquid(&self) -> bool {
        self.glass
    }
    pub fn ink(&self, color: C) -> C {
        if self.glass {
            return super::liquid::ink(color);
        }
        color
    }
    pub fn surface(&self, b: Rect, radius: f32, kind: Material, classic: C) {
        if self.glass {
            super::liquid::surface(self, b, radius, kind);
            return;
        }
        self.fill(b, radius, classic)
    }
    pub fn radius(&self, v: f32) -> u8 {
        (v * self.s).round().clamp(0., 255.) as u8
    }
    pub fn fill(&self, b: Rect, r: f32, c: C) {
        self.p.rect_filled(self.rect(b), self.radius(r), c);
    }
    pub fn stroke(&self, b: Rect, r: f32, width: f32, c: C) {
        self.p.rect_stroke(
            self.rect(b),
            self.radius(r),
            Stroke::new(width * self.s, c),
            StrokeKind::Inside,
        );
    }
    pub fn dot(&self, p: Pos2, r: f32, c: C) {
        self.p.circle_filled(self.point(p), r * self.s, c);
    }
    pub fn ring(&self, p: Pos2, r: f32, w: f32, c: C) {
        self.p
            .circle_stroke(self.point(p), r * self.s, Stroke::new(w * self.s, c));
    }
    pub fn line(&self, a: Pos2, b: Pos2, w: f32, c: C) {
        self.p
            .line_segment([self.point(a), self.point(b)], Stroke::new(w * self.s, c));
    }
    pub fn blur(&self, b: Rect, r: f32, blur: f32, c: C) {
        self.p
            .add(RectShape::filled(self.rect(b), self.radius(r), c).with_blur_width(blur * self.s));
    }
    pub fn image(&self, tex: &TextureHandle, b: Rect, r: f32, tint: C) {
        self.p.add(
            RectShape::filled(self.rect(b), self.radius(r), tint).with_texture(
                tex.id(),
                egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            ),
        );
    }
    pub fn album(&self, pic: Option<&Art>, b: Rect, r: f32) {
        if let Some(a) = pic {
            self.image(&a.tex, b, r, C::WHITE)
        } else {
            self.surface(b, r, Material::Button, FIELD);
            self.icon(Icon::Note, b.center(), b.height() * 0.4, white(72));
        }
    }
    pub fn font(&self, size: f32, weight: u8) -> FontId {
        FontId::new(
            size * self.s,
            FontFamily::Name(FAMILIES[weight as usize].into()),
        )
    }
    pub fn width(&self, t: &str, size: f32, weight: u8) -> f32 {
        self.p
            .layout_no_wrap(t.into(), self.font(size, weight), FG)
            .size()
            .x
            / self.s
    }
    pub fn text(&self, t: &str, p: Pos2, align: Align2, size: f32, weight: u8, c: C) {
        let color = self.ink(c);
        let galley = self
            .p
            .layout_no_wrap(t.to_owned(), self.font(size, weight), color);
        let pos = align.anchor_size(self.point(p), galley.size()).min;
        self.label(pos, galley, color);
    }
    pub(super) fn label(&self, pos: Pos2, galley: Arc<Galley>, color: C) {
        #[cfg(target_os = "macos")]
        let pos = pos + vec2(0., macos_ink_offset(&galley));
        if self.liquid() && color.a() > 100 {
            self.p.galley_with_override_text_color(
                pos + vec2(0., 0.9 * self.s),
                galley.clone(),
                black(if cfg!(target_os = "macos") {
                    color.a() / 2
                } else {
                    color.a() / 4
                }),
            );
        }
        self.p.galley(pos, galley, color);
    }
    pub fn left(&self, t: &str, x: f32, y: f32, size: f32, weight: u8, c: C) {
        self.text(t, pos2(x, y), Align2::LEFT_CENTER, size, weight, c)
    }
    pub fn mid(&self, t: &str, x: f32, y: f32, size: f32, weight: u8, c: C) {
        self.text(t, pos2(x, y), Align2::CENTER_CENTER, size, weight, c)
    }
    pub fn right(&self, t: &str, x: f32, y: f32, size: f32, weight: u8, c: C) {
        self.text(t, pos2(x, y), Align2::RIGHT_CENTER, size, weight, c)
    }
    pub fn fit(&self, t: &str, b: Rect, size: f32, weight: u8, c: C, centered: bool) {
        if b.width() < 2. || !self.p.clip_rect().intersects(self.rect(b)) {
            return;
        }
        let c = self.ink(c);
        let mut job = LayoutJob::simple(
            t.replace(['\r', '\n'], " "),
            self.font(size, weight),
            c,
            b.width() * self.s,
        );
        job.wrap = TextWrapping::truncate_at_width(b.width() * self.s);
        let galley = self.p.layout_job(job);
        let pos = self.point(if centered {
            b.center()
        } else {
            b.left_center()
        }) - vec2(
            if centered { galley.size().x / 2. } else { 0. },
            galley.size().y / 2.,
        );
        self.label(pos, galley, c);
    }
    pub fn wrap(&self, t: &str, b: Rect, size: f32, c: C) {
        let c = self.ink(c);
        let g = self
            .p
            .layout(t.into(), self.font(size, TEXT), c, b.width() * self.s);
        self.p
            .with_clip_rect(self.rect(b))
            .galley(self.point(b.min), g, c);
    }
    pub fn pill(&self, id: impl Hash, b: Rect, t: &str, active: bool) -> bool {
        let h = self.hit(id, b);
        let color = if active {
            mix(ACCENT, C::WHITE, h.hover * 0.12)
        } else {
            mix(FIELD, C::WHITE, h.hover * 0.08)
        };
        self.surface(
            b,
            b.height() / 2.,
            if active {
                Material::Primary
            } else {
                Material::Button
            },
            color,
        );
        self.fit(
            t,
            b.shrink2(vec2(8., 0.)),
            16.,
            BOLD,
            if active { C::WHITE } else { FG },
            true,
        );
        h.click
    }
    pub fn btn(&self, id: impl Hash, b: Rect, icon: Icon, size: f32, tip: &str) -> Hit {
        let h = self.hint(id, b, tip);
        if h.hover > 0. {
            self.fill(b, b.height() / 2., white((24. * h.hover) as u8))
        }
        self.icon(
            icon,
            b.center(),
            size * (1. - if h.down { 0.08 } else { 0. }),
            mix(SOFT, FG, h.hover),
        );
        h
    }
    pub fn field(
        &mut self,
        id: impl Hash,
        b: Rect,
        value: &mut String,
        placeholder: &str,
        search: bool,
        request_focus: bool,
    ) -> FieldResult {
        let id = Id::new(("field", id));
        let focus = self.ctx().memory(|m| m.has_focus(id));
        let hot = self.anim(id.with("edit"), focus || self.inside(b));
        #[cfg(target_os = "macos")]
        if self.liquid() && search {
            // Keep the search hint legible even over text in a bright window.
            self.fill(b, b.height() / 2., alpha(BG, 103));
        }
        self.surface(b, b.height() / 2., Material::Input, mix(PANEL, FIELD, hot));
        if focus {
            self.stroke(b, b.height() / 2., 1., white(50))
        }
        let left = if search { 42. } else { 14. };
        let clear = !value.is_empty() && b.width() > 118.;
        if search {
            self.icon(Icon::Search, pos2(b.left() + 22., b.center().y), 19., SOFT)
        }
        let rect = self.rect(r(
            b.left() + left,
            b.top() + 1.,
            (b.width() - left - if clear { 32. } else { 12. }).max(5.),
            b.height() - 2.,
        ));
        let mut changed = false;
        let mut enter = false;
        let mut focused = false;
        if self.enabled {
            let font = self.font(15.5, TEXT);
            let edit = TextEdit::singleline(value)
                .id(id)
                .desired_width(rect.width())
                .font(font)
                .text_color(self.ink(FG))
                .hint_text(placeholder)
                .margin(0)
                .frame(false)
                .vertical_align(Align::Center)
                .char_limit(160);
            #[cfg(target_os = "macos")]
            let edit = if self.liquid() && search {
                edit.hint_text(RichText::new(placeholder).color(self.ink(SOFT)))
            } else {
                edit
            };
            let resp = self.ui.put(rect, edit);
            if request_focus {
                resp.request_focus()
            }
            focused = resp.has_focus();
            changed = resp.changed();
            enter = (resp.lost_focus() || focused) && self.ui.input(|i| i.key_pressed(Key::Enter));
            if clear
                && self
                    .btn(
                        id.with("clear"),
                        square(b.right() - 17., b.center().y, 23.),
                        Icon::X,
                        12.,
                        "",
                    )
                    .click
            {
                value.clear();
                changed = true;
                resp.request_focus()
            }
        } else {
            self.fit(
                if value.is_empty() { placeholder } else { value },
                r(b.left() + left, b.top(), b.width() - left - 10., b.height()),
                15.5,
                TEXT,
                if value.is_empty() { DIM } else { FG },
                false,
            );
        }
        FieldResult {
            enter,
            focus: focused,
            changed,
        }
    }
    pub fn slider(&self, id: impl Hash, b: Rect, fraction: &mut f32, accent: C) -> bool {
        let h = self.drag(id, b);
        let old = *fraction;
        if h.down || h.click || h.stopped {
            *fraction = ((self.mouse.x - b.left()) / b.width()).clamp(0., 1.)
        }
        let x = b.left() + b.width() * *fraction;
        let cy = b.center().y;
        let accent = if self.liquid() && accent == ACCENT {
            FG
        } else {
            accent
        };
        self.fill(
            r(b.left(), cy - 2., b.width(), 4.),
            2.,
            white(if self.liquid() { 65 } else { 38 }),
        );
        self.fill(r(b.left(), cy - 2., (x - b.left()).max(0.), 4.), 2., accent);
        self.dot(pos2(x, cy), 6.2 + h.hover * 1.4, FG);
        old != *fraction
    }
    pub fn toggle(&self, id: impl Hash, b: Rect, value: &mut bool) -> bool {
        let id = Id::new(id);
        let h = self.hit(id, b);
        if h.click {
            *value = !*value
        }
        let on = self.anim(id.with("switch"), *value);
        if self.liquid() {
            self.surface(b, b.height() / 2., Material::Inset, C::TRANSPARENT);
            self.fill(
                b,
                b.height() / 2.,
                alpha(C::from_rgb(120, 175, 255), (on * 202.) as u8),
            );
            self.stroke(b, b.height() / 2., 1., white((33. + 54. * on) as u8));
        } else {
            self.fill(b, b.height() / 2., mix(C::from_gray(67), ACCENT, on));
        }
        let d = b.height() / 2.;
        self.dot(
            pos2(b.left() + d + (b.width() - 2. * d) * on, b.center().y),
            d - 3.,
            C::WHITE,
        );
        h.click
    }
    pub fn spinner(&self, at: Pos2, size: f32, color: C) {
        let pts = (0..=28)
            .map(|i| {
                let t = self.time as f32 * 5. + i as f32 * 0.17;
                self.point(at + vec2(t.cos(), t.sin()) * (size / 2.))
            })
            .collect();
        self.p
            .add(Shape::line(pts, Stroke::new(2.1 * self.s, color)));
        self.ctx()
            .request_repaint_after(std::time::Duration::from_millis(20));
    }
}

impl Canvas<'_> {
    pub fn icon(&self, kind: Icon, at: Pos2, size: f32, color: C) {
        let color = self.ink(color);
        let k = size / 24.;
        let w = (1.8 * k).max(1.);
        let pt = |x: f32, y: f32| at + vec2(x - 12., y - 12.) * k;
        let seg = |x: f32, y: f32, u: f32, v: f32| self.line(pt(x, y), pt(u, v), w, color);
        let circ = |x: f32, y: f32, r: f32| self.ring(pt(x, y), r * k, w, color);
        let dot = |x: f32, y: f32, r: f32| self.dot(pt(x, y), r * k, color);
        let path = |pts: &[(f32, f32)]| {
            let p = pts.iter().map(|&(x, y)| self.point(pt(x, y))).collect();
            self.p.add(Shape::line(p, Stroke::new(w * self.s, color)));
        };
        let fill = |pts: &[(f32, f32)]| {
            let p = pts.iter().map(|&(x, y)| self.point(pt(x, y))).collect();
            self.p.add(Shape::convex_polygon(p, color, Stroke::NONE));
        };
        let rect = |x: f32, y: f32, u: f32, v: f32, rad: f32| {
            self.stroke(Rect::from_min_max(pt(x, y), pt(u, v)), rad * k, w, color)
        };
        let bar = |x: f32, y: f32, u: f32, v: f32, rad: f32| {
            self.fill(Rect::from_min_max(pt(x, y), pt(u, v)), rad * k, color)
        };
        match kind {
            Icon::Play => fill(&[
                (5., 3.2),
                (6., 2.8),
                (21.3, 11.3),
                (21.3, 12.7),
                (6., 21.2),
                (5., 20.8),
            ]),
            Icon::Pause => {
                bar(4.6, 2., 8.8, 22., 1.25);
                bar(15.2, 2., 19.4, 22., 1.25)
            }
            Icon::Prev => {
                bar(2., 4., 4., 20., 0.7);
                fill(&[(20.5, 3.6), (6.5, 12.), (20.5, 20.4)])
            }
            Icon::Next => {
                bar(20., 4., 22., 20., 0.7);
                fill(&[(3.5, 3.6), (17.5, 12.), (3.5, 20.4)])
            }
            Icon::Loop | Icon::Single => {
                path(&[(2., 10.5), (2., 8.), (5., 5.), (20., 5.)]);
                path(&[(16., 1.), (20., 5.), (16., 9.)]);
                path(&[(22., 13.5), (22., 16.), (19., 19.), (4., 19.)]);
                path(&[(8., 15.), (4., 19.), (8., 23.)]);
                if matches!(kind, Icon::Single) {
                    path(&[(10., 10.), (12., 8.5), (12., 15.5)])
                }
            }
            Icon::Shuffle => {
                path(&[(1., 6.), (8., 6.), (16., 18.), (23., 18.)]);
                path(&[(1., 18.), (8., 18.), (10., 15.)]);
                path(&[(14., 9.), (16., 6.), (23., 6.)]);
                for y in [6., 18.] {
                    path(&[(19., y - 4.), (23., y), (19., y + 4.)])
                }
            }
            Icon::Queue => {
                for j in [6., 12., 18.] {
                    seg(4., j, 20., j)
                }
            }
            Icon::Search => {
                circ(10.5, 10.5, 8.2);
                seg(16.6, 16.6, 22., 22.)
            }
            Icon::Gear => {
                circ(12., 12., 7.25);
                circ(12., 12., 2.4);
                for i in 0..8 {
                    let v = Vec2::angled(i as f32 * std::f32::consts::TAU / 8.);
                    self.line(at + v * 7. * k, at + v * 10. * k, 2.45 * k, color)
                }
            }
            Icon::Swap => {
                path(&[(2., 8.), (22., 8.), (18., 4.)]);
                path(&[(22., 16.), (2., 16.), (6., 20.)]);
            }
            Icon::Account => {
                circ(12., 7.5, 4.2);
                path(&[
                    (3.5, 21.),
                    (4., 18.),
                    (6., 15.7),
                    (9., 14.5),
                    (15., 14.5),
                    (18., 15.7),
                    (20., 18.),
                    (20.5, 21.),
                ])
            }
            Icon::Heart | Icon::HeartOutline => {
                let pts: Vec<_> = (0..=48)
                    .map(|i| {
                        let t = i as f32 * std::f32::consts::TAU / 48.;
                        self.point(pt(
                            12. + 9.8 * t.sin().powi(3),
                            10.6 - 0.63
                                * (13. * t.cos()
                                    - 5. * (2. * t).cos()
                                    - 2. * (3. * t).cos()
                                    - (4. * t).cos()),
                        ))
                    })
                    .collect();
                if matches!(kind, Icon::Heart) {
                    let mut mesh = Mesh::default();
                    mesh.colored_vertex(self.point(at), color);
                    for p in pts {
                        mesh.colored_vertex(p, color);
                    }
                    for i in 1..=48 {
                        mesh.add_triangle(0, i, i + 1)
                    }
                    self.p.add(Shape::mesh(mesh));
                    self.p.add(Shape::closed_line(
                        (0..48)
                            .map(|i| {
                                let t = i as f32 * std::f32::consts::TAU / 48.;
                                self.point(pt(
                                    12. + 9.8 * t.sin().powi(3),
                                    10.6 - 0.63
                                        * (13. * t.cos()
                                            - 5. * (2. * t).cos()
                                            - 2. * (3. * t).cos()
                                            - (4. * t).cos()),
                                ))
                            })
                            .collect(),
                        Stroke::new(0.8 * self.s, color),
                    ));
                } else {
                    self.p.add(Shape::line(pts, Stroke::new(w * self.s, color)));
                }
            }
            Icon::Add => {
                rect(1.5, 5., 22.5, 22., 4.);
                seg(5., 2., 19., 2.);
                seg(7., 13.5, 17., 13.5);
                seg(12., 8.5, 12., 18.5)
            }
            Icon::Check => path(&[(3., 12.), (9., 18.), (21., 5.)]),
            Icon::X => {
                seg(4., 4., 20., 20.);
                seg(4., 20., 20., 4.)
            }
            Icon::Minus => seg(3., 12., 21., 12.),
            Icon::Plus => {
                seg(3., 12., 21., 12.);
                seg(12., 3., 12., 21.)
            }
            Icon::Maximize => rect(3.5, 3.5, 20.5, 20.5, 2.),
            Icon::Restore => {
                rect(3., 7., 17., 21., 1.4);
                path(&[(7., 7.), (7., 3.), (21., 3.), (21., 17.), (17., 17.)])
            }
            Icon::Down => path(&[(4., 8.), (12., 16.), (20., 8.)]),
            Icon::Right => path(&[(8., 4.), (16., 12.), (8., 20.)]),
            Icon::Left => path(&[(16., 4.), (8., 12.), (16., 20.)]),
            Icon::Volume | Icon::Mute => {
                fill(&[
                    (1., 9.),
                    (5., 9.),
                    (11., 4.),
                    (11., 20.),
                    (5., 15.),
                    (1., 15.),
                ]);
                if matches!(kind, Icon::Mute) {
                    seg(15., 8., 22., 16.);
                    seg(22., 8., 15., 16.)
                } else {
                    path(&[(14., 8.), (15.5, 10.), (15.5, 14.), (14., 16.)]);
                    path(&[(17., 4.), (20., 7.), (21., 12.), (20., 17.), (17., 20.)])
                }
            }
            Icon::Eq => {
                for (y, x) in [(5., 9.), (12., 16.), (19., 7.)] {
                    seg(2., y, 22., y);
                    dot(x, y, 2.45)
                }
            }
            Icon::Tune => {
                for (x, h) in [(2., 3.), (7., 7.), (12., 10.), (17., 5.), (22., 3.)] {
                    seg(x, 12. - h, x, 12. + h)
                }
            }
            Icon::More => {
                for x in [4., 12., 20.] {
                    dot(x, 12., 1.6)
                }
            }
            Icon::Cloud => {
                dot(7., 14., 5.4);
                dot(11., 11., 6.4);
                dot(17., 14., 5.5);
                bar(6., 12., 18., 19.4, 2.)
            }
            Icon::Folder => path(&[
                (3., 5.),
                (9., 5.),
                (11., 7.5),
                (22., 7.5),
                (22., 20.),
                (2., 20.),
                (2., 5.),
                (3., 5.),
            ]),
            Icon::Note => {
                dot(6., 17.5, 3.5);
                dot(17., 15., 3.5);
                path(&[(9., 17.5), (9., 6.), (20., 3.), (20., 15.)]);
                seg(9., 9., 20., 6.)
            }
            Icon::Refresh => {
                let pts = (0..28)
                    .map(|i| {
                        let a = i as f32 * 0.201 - 0.29;
                        self.point(at + Vec2::angled(a) * 9. * k)
                    })
                    .collect();
                self.p.add(Shape::line(pts, Stroke::new(w * self.s, color)));
                path(&[(14., 7.), (20., 8.), (21., 2.)])
            }
            Icon::Clock => {
                circ(12., 12., 9.5);
                path(&[(12., 5.5), (12., 12.), (17., 15.)])
            }
            Icon::Music => {
                circ(12., 12., 10.);
                circ(12., 12., 3.);
                seg(5., 9., 8., 6.)
            }
            Icon::Copy => {
                rect(7., 3., 21., 17., 2.);
                path(&[(4., 7.), (3., 7.), (3., 21.), (17., 21.), (17., 20.)])
            }
            Icon::Switch => {
                circ(12., 13., 8.6);
                seg(12., 1., 12., 10.)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_chinese_labels_use_one_baseline_across_weights_and_scales() {
        let mut fonts = FontDefinitions::default();
        macos_han(&mut fonts);
        let fonts = player_fonts(fonts);
        for (weight, name) in FAMILIES.iter().enumerate() {
            let family = FontFamily::Name((*name).into());
            let han = if weight >= 2 { "han-bold" } else { "han" };
            assert_eq!(fonts.families[&family][1], han);
        }
        let ctx = Context::default();
        ctx.set_fonts(fonts);
        for density in [1., 1.25, 1.5, 2.] {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(density);
            let _ = ctx.run(input, |ctx| {
                assert_eq!(ctx.pixels_per_point(), density);
                ctx.fonts(|f| {
                    for (name, size) in FAMILIES.iter().zip([13.5, 16., 17., 45.]) {
                        let font = FontId::new(size, FontFamily::Name((*name).into()));
                        let sample =
                            "首页推荐排行榜歌单一起听歌选点什么来听下午好看看推荐登录网易云";
                        let line = f.layout_no_wrap(sample.into(), font.clone(), FG);
                        let glyphs = &line.rows[0].glyphs;
                        assert_eq!(glyphs.len(), sample.chars().count());
                        for g in glyphs {
                            assert_eq!(g.pos.y, glyphs[0].pos.y);
                            assert_eq!(g.advance_width, glyphs[0].advance_width);
                            assert!((g.advance_width - size).abs() * density <= 0.51);
                            assert!(g.uv_rect.size.y > 0.);
                        }
                        let mid = |label: &str| {
                            let g = f.layout_no_wrap(label.into(), font.clone(), FG);
                            (g.mesh_bounds.center().y + macos_ink_offset(&g) - g.size().y * 0.5)
                                * density
                        };
                        let nav = ["首页", "推荐", "排行榜", "歌单", "一起听歌"].map(mid);
                        let latin = mid("ABCM");
                        for title in [
                            "下午好",
                            "选点什么来听",
                            "看看推荐",
                            "网易云",
                            "Auralis 音乐",
                        ] {
                            assert!(mid(title).abs() <= 0.51, "{name} {density} {title}");
                        }
                        for offset in nav {
                            assert!((offset - nav[0]).abs() <= 1.01);
                            assert!((offset - latin).abs() <= 2.01);
                        }
                    }
                });
            });
        }
    }
}
