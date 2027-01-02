mod browse;
mod canvas;
mod deck;
#[cfg_attr(target_os = "macos", path = "hotkeys_macos.rs")]
mod hotkeys;
mod liquid;
mod overlay;
mod panels;
mod settings;
#[cfg(debug_assertions)]
mod smoke;
use crate::{
    art::Art,
    audio,
    client::{share_url, Client, LoginState, PageState},
    model::*,
    party::{Party, Role},
    provider::Http,
    store::Store,
};
use canvas::*;
use eframe::egui::{self, ViewportCommand as Cmd, *};
use std::{
    hash::Hash,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Discover,
    Charts,
    Lists,
    Tracks(Card),
    Search(String),
    Queue,
    Artist(ArtistRef),
    Settings,
    Together,
    Now,
}
#[derive(Default, Clone)]
enum Popup {
    #[default]
    Closed,
    Sources,
    Account,
    Logout,
    Volume,
    Quality,
    Tune,
    Eq,
    Add(Song),
    NewList(Option<Song>),
    ClearQueue,
    Menu {
        song: Song,
        at: Pos2,
        index: Option<usize>,
    },
    Devices,
    CockpitColor,
    Licenses(usize),
    EditList(Card),
    DeleteList(Card),
}
#[derive(Default)]
struct Scroll {
    pos: f32,
    goal: f32,
    start: f32,
}
impl Scroll {
    fn reset(&mut self) {
        self.pos = 0.;
        self.goal = 0.
    }
    fn value(&mut self, cv: &Canvas, id: impl Hash, area: Rect, total: f32) -> f32 {
        let max = (total - area.height()).max(0.);
        if max < 0.01 {
            self.reset();
            return 0.;
        }
        self.goal = (self.goal - cv.scroll(area)).clamp(0., max);
        let size = (area.height() * area.height() / total).clamp(36., area.height().max(36.));
        let track = (area.height() - size).max(1.);
        let y = area.top() + (self.pos / max).clamp(0., 1.) * track;
        let b = r(area.right() - 10., y, 14., size);
        let h = cv.drag(("scroll", id), b);
        if h.start {
            self.start = cv.mouse.y - y
        }
        if h.dragging {
            self.pos = ((cv.mouse.y - area.top() - self.start) / track).clamp(0., 1.) * max;
            self.goal = self.pos
        }
        self.pos += (self.goal - self.pos) * (1. - (-cv.dt * 18.).exp());
        self.pos = self.pos.clamp(0., max);
        if (self.goal - self.pos).abs() > 0.3 {
            cv.ctx().request_repaint()
        } else {
            self.pos = self.goal
        }
        cv.fill(
            r(area.right() - 5., area.top(), 5., area.height()),
            3.,
            white(12),
        );
        cv.fill(
            r(area.right() - 5., y, 5., size),
            3.,
            white((62. + 60. * h.hover) as u8),
        );
        self.pos
    }
}
pub struct Desktop {
    core: Client,
    page: Page,
    history: Vec<Page>,
    popup: Popup,
    recent_rect: Option<Rect>,
    search: String,
    focus_search: bool,
    filter: String,
    rail_filter: String,
    rail: usize,
    selected: Option<Card>,
    queue_cache: Option<(u64, std::sync::Arc<PageData>)>,
    page_scroll: Scroll,
    rail_scroll: Scroll,
    modal_scroll: Scroll,
    menu_input: String,
    setting: usize,
    binding: Option<usize>,
    artist_albums: bool,
    flow: f32,
    flow_target: usize,
    flow_drag: f32,
    waiting: Option<Card>,
    seek_preview: Option<f32>,
    lyric_shift: f32,
    lyric_at: f64,
    lyric_row: f32,
    lyric_time: u64,
    visible_songs: browse::VisibleSongs,
    last_key: String,
    invite: String,
    addresses: Vec<std::net::Ipv4Addr>,
    address: usize,
    muted: f32,
    shortcuts: hotkeys::Global,
    overlay: overlay::Overlays,
    window: liquid::PlayerWindow,
    glass_active: bool,
    frost: liquid::Frost,
    last_size: Option<[f32; 2]>,
    fade: f32,
    #[cfg(debug_assertions)]
    qa: Option<smoke::Smoke>,
}
impl Desktop {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        store: Store,
        http: Http,
        files: Vec<PathBuf>,
        _smoke: Option<PathBuf>,
    ) -> Self {
        install(&cc.egui_ctx);
        let mut core = Client::new(&cc.egui_ctx, store, http);
        if !files.is_empty() {
            core.import(files, true)
        }
        let rail = if core.account(core.src()).is_some() {
            0
        } else {
            3
        };
        Self {
            core,
            page: Page::Home,
            history: vec![],
            popup: Popup::Closed,
            recent_rect: None,
            search: String::new(),
            focus_search: false,
            filter: String::new(),
            rail_filter: String::new(),
            rail,
            selected: None,
            queue_cache: None,
            page_scroll: Scroll::default(),
            rail_scroll: Scroll::default(),
            modal_scroll: Scroll::default(),
            menu_input: String::new(),
            setting: 0,
            binding: None,
            artist_albums: false,
            flow: 0.,
            flow_target: 0,
            flow_drag: 0.,
            waiting: None,
            seek_preview: None,
            lyric_shift: 0.,
            lyric_at: -20.,
            lyric_row: 0.,
            lyric_time: 0,
            visible_songs: Default::default(),
            last_key: String::new(),
            invite: String::new(),
            addresses: vec![],
            address: 0,
            muted: 0.2,
            shortcuts: Default::default(),
            overlay: Default::default(),
            window: liquid::window_handle(cc),
            glass_active: false,
            frost: liquid::Frost::default(),
            last_size: None,
            fade: 1.,
            #[cfg(debug_assertions)]
            qa: _smoke.map(smoke::Smoke::new),
        }
    }
    fn go(&mut self, page: Page) {
        if self.page != page {
            if page == Page::Home {
                self.history.clear()
            } else {
                if self.history.len() >= 20 {
                    self.history.remove(0);
                }
                self.history.push(self.page.clone())
            }
            self.change(page);
        } else {
            self.popup = Popup::Closed;
            self.page_scroll.reset()
        }
    }
    fn change(&mut self, page: Page) {
        self.popup = Popup::Closed;
        self.binding = None;
        self.waiting = None;
        self.filter.clear();
        self.page_scroll.reset();
        self.flow_target = 0;
        self.flow = 0.;
        self.artist_albums = false;
        self.lyric_shift = 0.;
        self.fade = 0.;
        match &page {
            Page::Discover => self.core.fetch(Query::Discover(self.core.src())),
            Page::Charts => self.core.fetch(Query::Charts(self.core.src())),
            Page::Tracks(c) => self.core.fetch(Query::Songs(c.clone())),
            Page::Artist(a) => self.core.fetch(Query::Artist(a.clone())),
            Page::Queue => {
                self.flow_target = self.core.lib.index;
                self.flow = self.flow_target as f32;
                self.page_scroll.goal = (self.flow * 60. - 155.).max(0.)
            }
            Page::Settings => self.core.read_devices(),
            Page::Together => {
                self.addresses = Party::ips();
                self.address = 0
            }
            Page::Now => self.lyric_row = self.core.lyric_index().unwrap_or_default() as f32,
            _ => (),
        }
        self.page = page
    }
    fn back(&mut self) {
        if self.core.login.is_some() {
            self.core.login = None
        } else if self.binding.is_some() {
            self.binding = None
        } else if !matches!(self.popup, Popup::Closed) {
            self.popup = Popup::Closed
        } else {
            let last = self.history.pop().unwrap_or(Page::Home);
            self.change(last)
        }
    }
    fn source(&mut self, s: Source) {
        let was = self.page.clone();
        self.core.activate(s);
        self.selected = None;
        self.rail = if self.core.account(s).is_some() { 0 } else { 3 };
        self.rail_filter.clear();
        self.rail_scroll.reset();
        self.history.clear();
        self.change(match was {
            Page::Search(q) => Page::Search(q),
            Page::Discover => Page::Discover,
            Page::Charts => Page::Charts,
            Page::Lists => Page::Lists,
            _ => Page::Home,
        })
    }
    fn prompt(&mut self, popup: Popup) {
        self.popup = popup;
        self.modal_scroll.reset();
        self.menu_input.clear();
        if matches!(self.popup, Popup::CockpitColor) {
            self.menu_input = format!("#{}", hex::encode_upper(self.core.prefs.cockpit.color));
        }
    }
    fn search_now(&mut self) {
        if let Some(Query::Search(_, text)) = self.core.search(&self.search) {
            self.go(Page::Search(text))
        }
    }
    fn like(&mut self, s: &Song) {
        self.core.toggle_like(s.clone())
    }
    fn volume(&mut self, delta: f32) {
        self.core.prefs.volume = (self.core.prefs.volume + delta).clamp(0., 1.)
    }
    fn key_name(key: Key, m: Modifiers) -> String {
        let mut v = String::new();
        if m.mac_cmd {
            v.push_str("Cmd+")
        }
        if m.ctrl {
            v.push_str("Ctrl+")
        }
        if m.alt {
            v.push_str("Alt+")
        }
        if m.shift {
            v.push_str("Shift+")
        }
        v.push_str(match key {
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            _ => key.name(),
        });
        v
    }
    fn shortcut(&mut self, ctx: &Context, action: usize) {
        if matches!(action, 6 | 7) {
            ctx.send_viewport_cmd(Cmd::Minimized(false));
            ctx.send_viewport_cmd(Cmd::Focus)
        }
        match action {
            0 => self.core.toggle(),
            1 => self.core.advance(false),
            2 => self.core.advance(true),
            3 => self.volume(0.05),
            4 => self.volume(-0.05),
            5 => {
                #[cfg(target_os = "linux")]
                if !crate::linux::x11() {
                    self.core.notice("桌面歌词需要 X11 或 XWayland");
                    return;
                }
                self.core.prefs.floating_lyrics = !self.core.prefs.floating_lyrics
            }
            6 => {
                if self.page == Page::Now {
                    self.back()
                }
                self.popup = Popup::Closed;
                self.focus_search = true
            }
            _ => {}
        }
    }
    fn input(&mut self, ctx: &Context) {
        let enabled = self.core.prefs.desktop_keys
            && !self.core.picking_files
            && self.binding.is_none()
            && self.core.login.is_none()
            && !ctx.wants_keyboard_input();
        #[cfg(target_os = "linux")]
        let enabled = enabled && crate::linux::x11();
        let keys = if enabled {
            self.core.prefs.hotkeys.as_slice()
        } else {
            &[]
        };
        for event in self.shortcuts.poll(ctx, keys) {
            match event {
                hotkeys::Event::Action(i) => self.shortcut(ctx, i),
                hotkeys::Event::Unavailable(s) => {
                    self.core.notice(format!("全局快捷键已占用或不可用  {s}"))
                }
            }
        }
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            self.core.import(files, true)
        }
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                repeat,
                ..
            } = event
            else {
                continue;
            };
            if key == Key::Escape && !repeat {
                if let Some(id) = ctx.memory(|m| m.focused()) {
                    ctx.memory_mut(|m| m.surrender_focus(id))
                } else {
                    self.back()
                }
                continue;
            }
            let shortcut = Self::key_name(key, modifiers);
            if let Some(i) = self.binding {
                if !repeat {
                    if key == Key::Backspace || key == Key::Delete {
                        self.core.prefs.hotkeys[i].clear()
                    } else {
                        for k in &mut self.core.prefs.hotkeys {
                            if *k == shortcut {
                                k.clear()
                            }
                        }
                        self.core.prefs.hotkeys[i] = shortcut;
                    }
                    self.binding = None;
                }
                continue;
            }
            if self.core.login.is_some() || ctx.wants_keyboard_input() {
                continue;
            }
            if matches!(shortcut.as_str(), "Ctrl+O" | "Cmd+O") && !repeat {
                self.core.pick(false);
                continue;
            }
            if matches!(shortcut.as_str(), "Ctrl+Shift+O" | "Cmd+Shift+O") && !repeat {
                self.core.pick(true);
                continue;
            }
            if shortcut == "Alt+Left" && !repeat {
                self.back();
                continue;
            }
            let action = self.core.prefs.hotkeys.iter().position(|s| *s == shortcut);
            if repeat && !matches!(action, Some(3 | 4)) {
                continue;
            }
            if let Some(i) = action {
                self.shortcut(ctx, i)
            } else if key == Key::F5 {
                self.reload()
            }
        }
    }
    fn reload(&mut self) {
        let src = self.core.src();
        match self.page.clone() {
            Page::Home | Page::Discover => self.core.refresh(Query::Discover(src)),
            Page::Charts => self.core.refresh(Query::Charts(src)),
            Page::Lists => {
                if self.rail < 3 {
                    self.core.refresh(if self.rail == 2 {
                        Query::Albums(src)
                    } else {
                        Query::Library(src)
                    })
                }
                if let Some(c) = self.selected.clone() {
                    self.core.refresh(Query::Songs(c))
                }
            }
            Page::Tracks(c) => self.core.refresh(Query::Songs(c)),
            Page::Search(t) => self.core.refresh(Query::Search(src, t)),
            Page::Artist(a) => self.core.refresh(Query::Artist(a)),
            _ => {}
        }
    }
    fn art(&mut self, s: &Song) -> Option<Art> {
        self.core.art.get(&s.cover, s.src)
    }
    fn current_art(&mut self) -> Option<Art> {
        let s = self.core.song.as_ref()?;
        self.core.art.get(&s.cover, s.src)
    }
    fn window_background(
        &mut self,
        size: [u32; 2],
        radius: f32,
        _scale: f32,
    ) -> liquid::Background {
        #[cfg(windows)]
        {
            self.overlay
                .player_backdrop(self.window.filter(|_| size != [0, 0]), size, radius)
        }
        #[cfg(target_os = "linux")]
        {
            self.window.apply(size, radius, _scale)
        }
        #[cfg(target_os = "macos")]
        {
            self.window.apply(size, radius, _scale, &self.core.prefs)
        }
    }
    fn paint(&mut self, ui: &mut Ui) {
        let mut cv = Canvas::new(ui, self.core.prefs.language == "en", None);
        let all = r(0., 0., cv.w, cv.h);
        let max = cv.ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if !max {
            self.last_size = Some([all.width() * cv.s, all.height() * cv.s])
        }
        #[cfg(unix)]
        let rounded = !max && self.window.can_blend();
        #[cfg(windows)]
        let rounded = !max;
        cv.glass = self.core.prefs.theme == AppTheme::LiquidGlass;
        if cv.glass != self.glass_active {
            liquid::visuals(cv.ctx(), cv.glass);
            self.glass_active = cv.glass;
            if !cv.glass {
                self.window_background([0, 0], 0., 1.);
                self.frost.release_after_frame(&cv);
            }
        }
        if cv.glass {
            cv.frost = Some(self.frost.clone());
            let radius = if rounded { liquid::WINDOW_RADIUS } else { 0. };
            let density = cv.ctx().pixels_per_point();
            let pixels = (cv.rect(all).size() * density).round();
            let background = self.window_background(
                [pixels.x as u32, pixels.y as u32],
                radius * cv.s * density,
                cv.ui
                    .input(|i| i.viewport().native_pixels_per_point.unwrap_or(density)),
            );
            let tint = if self.core.prefs.accent_from_cover
                && matches!(self.page, Page::Home | Page::Now)
            {
                self.current_art().map(|art| art.accent)
            } else {
                None
            };
            liquid::window(&cv, radius, background, tint);
        }
        if !cv.liquid() {
            cv.fill(all, if rounded { 19. } else { 0. }, BG);
        }
        let was_login = self.core.login.is_some();
        let was_popup = !matches!(self.popup, Popup::Closed);
        cv.enabled = !was_login && !was_popup;
        if !max {
            self.resize(&cv)
        }
        self.fade = (self.fade + cv.dt * 7.).min(1.);
        if self.fade < 1. {
            cv.ctx().request_repaint()
        }
        let key = self.core.key();
        if self.last_key != key {
            self.last_key = key;
            self.lyric_row = 0.;
            self.lyric_shift = 0.;
            self.overlay.song_changed()
        }
        if self.page == Page::Now {
            self.now(&mut cv)
        } else {
            self.topbar(&mut cv);
            if let Some(field) = self.recent_rect {
                if cv.mouse.y >= field.bottom()
                    && cv.mouse.y <= field.bottom() + 339.
                    && cv.mouse.x > field.left()
                    && cv.mouse.x < field.right()
                {
                    cv.enabled = false
                }
            }
            let has_bar = self.page != Page::Home;
            let area = r(
                32.,
                89. + (1. - self.fade).powi(2) * 8.,
                cv.w - 64.,
                cv.h - if has_bar { 216. } else { 103. },
            );
            match self.page.clone() {
                Page::Home => self.home(&mut cv, area),
                Page::Discover | Page::Charts => self.grid(&mut cv, area),
                Page::Lists => self.lists(&mut cv, area),
                Page::Tracks(_) | Page::Search(_) | Page::Queue => self.tracks(&mut cv, area),
                Page::Artist(a) => self.artist(&mut cv, area, &a),
                Page::Settings => self.settings(&mut cv, area),
                Page::Together => self.together(&mut cv, area),
                _ => {}
            }
            if has_bar {
                self.player_bar(&mut cv)
            }
            if let Some(field) = self.recent_rect {
                cv.enabled = !was_login && !was_popup;
                self.recent(&mut cv, field)
            }
        }
        if !was_login && !self.core.login.is_some() && !matches!(self.popup, Popup::Closed) {
            cv.enabled = was_popup;
            self.panels(&mut cv);
        }
        if self.core.login.is_some() {
            cv.enabled = was_login;
            self.login(&mut cv)
        }
        if let Some(t) = &self.core.toast {
            let elapsed = t.start.elapsed().as_secs_f32();
            let f = (elapsed / 0.15)
                .min(1.)
                .min(((3.8 - elapsed) / 0.25).max(0.));
            let width = (cv.width(&t.text, 15., MED) + 50.).min(cv.w - 170.);
            let x = if self.page == Page::Home && width < 340. {
                cv.w - 32. - width / 2.
            } else {
                cv.w / 2.
            };
            let y = if self.page == Page::Now {
                48.
            } else if self.page == Page::Home && width < 340. {
                cv.h - 48.
            } else if self.page == Page::Home {
                94.
            } else {
                cv.h - 147.
            };
            let b = center(x, y + 10. * (1. - f), width, 44.);
            if cv.liquid() {
                let opacity = cv.p.opacity();
                cv.p.multiply_opacity(f);
                cv.surface(b, 22., Material::Flyout, C::TRANSPARENT);
                cv.p.set_opacity(opacity);
            } else {
                cv.blur(b, 22., 16., black(68));
                cv.fill(b, 22., alpha(FIELD, (f * 248.) as u8));
                cv.stroke(b, 22., 1., white(32));
            }
            cv.fit(
                &t.text,
                b.shrink2(vec2(17., 0.)),
                15.,
                MED,
                white((f * 245.) as u8),
                true,
            )
        }
        if cv.ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let a = all.shrink(14.);
            cv.surface(a, 18., Material::Flyout, black(216));
            cv.stroke(a, 18., 2., cv.ink(ACCENT));
            cv.icon(Icon::Folder, pos2(cv.w / 2., cv.h / 2. - 42.), 58., FG);
            cv.mid(
                cv.t("松开以导入并播放", "Drop to import and play"),
                cv.w / 2.,
                cv.h / 2. + 38.,
                29.,
                BOLD,
                FG,
            )
        }
    }
}
impl eframe::App for Desktop {
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _ctx: &Context, raw: &mut RawInput) {
        if let Some(qa) = &mut self.qa {
            qa.input(raw)
        }
    }
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.core.update();
        self.input(ctx);
        #[cfg(debug_assertions)]
        if let Some(mut qa) = self.qa.take() {
            qa.step(self, ctx);
            self.qa = Some(qa)
        }
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| self.paint(ui));
        #[cfg(debug_assertions)]
        if let Some(qa) = &mut self.qa {
            qa.intercept_output(ctx);
        }
        self.overlay.show(ctx, &mut self.core);
    }
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        // Release borrowed Wayland resources before eframe closes the display.
        self.window = Default::default();
        if let Some(gl) = gl {
            self.frost.release(gl);
        }
        if let Some(size) = self.last_size {
            let _ = self.core.data.save("window.json", &size);
        }
    }
}
