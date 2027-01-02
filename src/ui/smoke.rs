//! Debug-only UI harness. It injects input solely into this app's isolated
//! viewport. No real credentials, Windows input injection or online playback.
use super::*;
use std::{collections::VecDeque, io::Write};
const VIEWS: &[&str] = &[
    "idle",
    "home",
    "now",
    "local",
    "queue",
    "settings",
    "theme-glass",
    #[cfg(target_os = "macos")]
    "glass-more",
    #[cfg(target_os = "macos")]
    "glass-blur",
    #[cfg(target_os = "macos")]
    "glass-sharp",
    #[cfg(target_os = "macos")]
    "glass-default",
    "theme-menu",
    "theme-fallback",
    "theme-classic",
    "theme-return",
    "project-link",
    "copy-project",
    "about-en",
    "credits",
    "credits-font",
    "credits-libs",
    "playback",
    "lyrics",
    "cockpit",
    "cockpit-picker",
    "cockpit-left",
    "cockpit-glass",
    "cockpit-aurora",
    "cockpit-wrap",
    "cockpit-minimized",
    "cockpit-title",
    "cockpit-return",
    "cockpit-off",
    "on-screen",
    "keys",
    "together",
    "eq",
    "tune",
    "volume",
    "quality",
    "login",
    "dual",
    "sources",
    "create",
    "playlist-add",
    "edit-list",
    "remove-list",
    "menu",
    "devices",
    "discover",
    "chart",
    "search",
    "covers",
    "artist",
    "album",
    "playlist",
    "english",
    "minimum",
    "input-search",
    "input-submit",
    "recent",
    "input-repeat",
    "pause",
    "resume",
    "seek",
    "seek-click",
    "like",
    "unlike",
    "lyrics-click",
    "finish",
];
pub struct Smoke {
    pub root: PathBuf,
    last: Instant,
    index: usize,
    pending: bool,
    project_action: bool,
    initial_theme: AppTheme,
    player_window: liquid::PlayerWindow,
    raw: VecDeque<Vec<Event>>,
    started: Instant,
}
pub fn save_image(target: &std::path::Path, image: &ColorImage) {
    let pixels = image
        .pixels
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect::<Vec<_>>();
    image::save_buffer(
        target,
        &pixels,
        image.width() as u32,
        image.height() as u32,
        image::ColorType::Rgba8,
    )
    .unwrap();
}
// Check the actual GL framebuffer. A screenshot can exist even if its
// entire background was accidentally cleared to opaque black.
fn overlay_alpha(path: &std::path::Path, lyrics: bool) -> bool {
    let Ok(image) = image::open(path) else {
        return false;
    };
    let buf = image.to_rgba8();
    let (w, h) = buf.dimensions();
    if w < 8 || h < 8 || !buf.pixels().any(|p| p[3] > 180) {
        return false;
    }
    let alpha = |x, y| buf.get_pixel(x, y)[3];
    for x in [0, 1, w - 2, w - 1] {
        for y in [0, 1, h - 2, h - 1] {
            if alpha(x, y) != 0 {
                return false;
            }
        }
    }
    if lyrics {
        (0..w).all(|x| alpha(x, 2) == 0 && alpha(x, h - 3) == 0)
            && (0..h).all(|y| alpha(2, y) == 0 && alpha(w - 3, y) == 0)
    } else {
        // A clear window with just a rim or a solid fill also fails.
        (15..230).contains(&alpha(w / 2, h / 10))
    }
}

impl Smoke {
    pub fn new(root: PathBuf) -> Self {
        let _ = std::fs::write(root.join("checks.txt"), "AuralisMusic smoke\n");
        Self {
            root,
            last: Instant::now(),
            index: 0,
            pending: false,
            project_action: false,
            initial_theme: AppTheme::default(),
            player_window: Default::default(),
            raw: VecDeque::new(),
            started: Instant::now(),
        }
    }
    fn check(&self, ok: bool, note: &str) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(self.root.join("checks.txt"))
            .unwrap();
        writeln!(file, "{}  {}", if ok { "PASS" } else { "FAIL" }, note).unwrap()
    }
    pub fn input(&mut self, raw: &mut RawInput) {
        if raw.viewport_id != ViewportId::ROOT {
            return;
        }
        raw.events.retain(|e| matches!(e, Event::Screenshot { .. }));
        raw.focused = true;
        raw.modifiers = Modifiers::NONE;
        raw.dropped_files.clear();
        if let Some(events) = self.raw.pop_front() {
            raw.events.extend(events)
        }
    }
    // Inspect what the real buttons emitted without touching the user's browser or clipboard.
    pub fn intercept_output(&mut self, ctx: &Context) {
        let view = VIEWS.get(self.index).copied();
        ctx.output_mut(|output| {
            output.commands.retain(|command| {
                match command {
                    OutputCommand::OpenUrl(link) => {
                        self.project_action |= view == Some("project-link")
                            && link.url == env!("CARGO_PKG_REPOSITORY");
                    }
                    OutputCommand::CopyText(text) => {
                        self.project_action |=
                            view == Some("copy-project") && text == env!("CARGO_PKG_REPOSITORY");
                    }
                    _ => return true,
                }
                false
            });
        });
    }
    fn click(&mut self, x: f32, y: f32) {
        let pos = pos2(x, y);
        self.raw.push_back(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.raw.push_back(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }])
        }
        self.raw
            .push_back(vec![Event::PointerMoved(pos2(2., 200.))])
    }
    fn key(&mut self, key: Key, ctrl: bool) {
        let modifiers = Modifiers {
            ctrl: ctrl && !cfg!(target_os = "macos"),
            mac_cmd: ctrl && cfg!(target_os = "macos"),
            command: ctrl,
            ..Default::default()
        };
        for pressed in [true, false] {
            self.raw.push_back(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            }])
        }
    }
    fn enter(&mut self, app: &mut Desktop, ctx: &Context, name: &str) {
        self.project_action = false;
        app.core.login = None;
        app.popup = Popup::Closed;
        match name {
            "home" => {
                app.core.prefs.volume = 0.;
                app.core.prefs.coverflow = false;
                app.core.prefs.language = "zh".into();
                app.core.import(vec![self.root.join("audio")], true)
            }
            "now" => {
                app.core.toast = None;
                app.core.prefs.floating_lyrics = true;
                app.core.prefs.song_card = true;
                app.core.prefs.island = true;
                app.core.prefs.overlay_locked = true;
                app.overlay.capture = Some(self.root.clone());
                app.go(Page::Now);
            }
            "local" => {
                app.core.prefs.island = false;
                app.core.prefs.song_card = false;
                app.core.prefs.floating_lyrics = false;
                app.overlay.capture = None;
                app.core.prefs.overlay_locked = false;
                app.rail = 3;
                app.go(Page::Lists)
            }
            "queue" => app.go(Page::Queue),
            "settings" => {
                self.initial_theme = app.core.prefs.theme;
                self.click(1134., 43.)
            }
            "theme-glass" => self.click(1140., 244.),
            #[cfg(target_os = "macos")]
            "glass-more" => self.click(1110., 293.),
            #[cfg(target_os = "macos")]
            "glass-blur" | "glass-sharp" => self.click(1188., 342.),
            #[cfg(target_os = "macos")]
            "glass-default" => self.click(1045., 293.),
            "theme-menu" => app.prompt(Popup::Sources),
            "theme-fallback" => {
                // Exercise the same path as an unavailable compositor without
                // touching the system-wide transparency preference.
                app.window_background([0, 0], 0., 1.);
                std::mem::swap(&mut self.player_window, &mut app.window);
            }
            "theme-classic" => {
                std::mem::swap(&mut self.player_window, &mut app.window);
                self.click(1000., 244.)
            }
            "theme-return" => self.click(
                if self.initial_theme == AppTheme::LiquidGlass {
                    1140.
                } else {
                    1000.
                },
                244.,
            ),
            "project-link" => self.click(1080., 472.),
            "copy-project" => self.click(1124., 596.),
            "about-en" => {
                app.core.toast = None;
                app.core.prefs.language = "en".into();
            }
            "credits" => {
                app.core.prefs.language = "zh".into();
                self.click(1124., 661.);
            }
            "credits-font" | "credits-libs" => {
                app.prompt(Popup::Licenses(0));
                self.raw.push_back(vec![]);
                self.click(if name == "credits-font" { 565. } else { 810. }, 172.);
            }
            "playback" => self.click(139., 281.),
            "lyrics" => self.click(139., 354.),
            "cockpit" => {
                app.core.toast = None;
                app.page_scroll.goal = 9999.;
                app.page_scroll.pos = 9999.;
                app.overlay.capture = Some(self.root.clone());
                // Synthetic bilingual captions over the local silent fixture.
                app.core.lines = [
                    ("薄雾浮在远山", "Mist floats above distant hills"),
                    ("沿着河堤向前走", "Follow the riverbank"),
                    ("风吹开一扇小窗", "A window opens in the breeze"),
                    ("星光落进港湾", "Starlight reaches the harbor"),
                    (
                        "小城的灯火一盏盏亮起",
                        "The town lights up one lamp at a time",
                    ),
                    ("最后一班渡船靠岸", "The last ferry comes in"),
                    ("海鸥掠过塔尖", "Gulls pass the spire"),
                    ("远处传来一声汽笛", "A horn sounds in the distance"),
                    ("夜幕安静地降临", "Night falls quietly"),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (text, translation))| crate::lyrics::Line {
                    ms: i as u64 * 4000,
                    text: text.into(),
                    translation: translation.into(),
                    ..Default::default()
                })
                .collect();
                app.core.seek(17950);
                self.raw.push_back(vec![]);
                self.click(1188., 250.);
            }
            "cockpit-picker" => {
                self.click(1000., 310.);
                self.click(1145., 427.);
            }
            "cockpit-left" => {
                app.prompt(Popup::CockpitColor);
                self.raw.push_back(vec![]);
                self.click(547., 515.);
                self.click(756., 570.);
                self.click(1040., 486.);
                app.core.seek(17700);
            }
            "cockpit-glass" => {
                self.click(1188., 546.);
                self.click(1188., 605.);
                self.click(1188., 664.);
                app.core.seek(17200);
            }
            "cockpit-aurora" => {
                self.click(1000., 369.);
                self.click(1000., 369.);
                self.click(1188., 546.);
                self.click(1194., 310.);
                app.core.seek(18200);
            }
            "cockpit-wrap" => {
                app.core.prefs.language = "en".into();
                app.core.prefs.floating_lyrics = true;
                app.core.prefs.overlay_locked = true;
                app.core.lines[4].text="这是一段用来检查驾驶舱歌词换行的长文字，超过三行时应收尾并且保留上下两句的间距，屏幕边缘也不能截断字形。".into();
                app.core.lines[4].translation="This caption should wrap to a second line. Longer annotations end with an ellipsis so that they stay clear of adjacent captions and of the vertical track.".into();
                self.click(1000., 369.);
                self.click(1000., 369.);
                app.core.seek(17300);
            }
            "cockpit-minimized" => {
                app.core.prefs.language = "zh".into();
                app.core.prefs.floating_lyrics = false;
                app.core.prefs.overlay_locked = false;
                app.core.prefs.cockpit.colors = 3;
                app.core.seek(8800);
                ctx.send_viewport_cmd(Cmd::Minimized(true));
            }
            "cockpit-title" => {
                ctx.send_viewport_cmd(Cmd::Minimized(false));
                if let Some(first) = app.core.song.clone() {
                    let next = Song::local(&self.root.join("AuralisMusic - 夜航.wav"));
                    app.core.play(vec![first, next], 1, false);
                }
                app.core.prefs.cockpit.colors = 0;
                app.core.prefs.cockpit.translation = false;
                app.core.prefs.cockpit.inertia = false;
            }
            "cockpit-return" => app.core.queue_at(0),
            "cockpit-off" => self.click(1188., 250.),
            "on-screen" => {
                app.core.prefs.cockpit = Default::default();
                app.overlay.capture = None;
                self.click(139., 427.);
            }
            "keys" => self.click(139., 500.),
            "together" => app.go(Page::Together),
            "eq" => {
                app.go(Page::Home);
                app.prompt(Popup::Eq)
            }
            "tune" => app.prompt(Popup::Tune),
            "volume" => app.prompt(Popup::Volume),
            "quality" => app.prompt(Popup::Quality),
            "login" => app.core.demo_login(Source::Netease),
            "dual" => app.core.demo_login(Source::Kugou),
            "sources" => app.prompt(Popup::Sources),
            "create" => {
                app.go(Page::Lists);
                app.prompt(Popup::NewList(None));
                app.menu_input = "窗边的午后".into()
            }
            "playlist-add" => {
                if let Some(s) = app.core.song.clone() {
                    if !app.core.lib.playlists.contains_key("窗边的午后") {
                        app.core.create_list("窗边的午后");
                    }
                    app.prompt(Popup::Add(s))
                }
            }
            "edit-list" | "remove-list" => {
                if let Some(t) = app
                    .core
                    .local_cards()
                    .into_iter()
                    .find(|v| v.kind == Kind::List)
                {
                    app.selected = Some(t.clone());
                    if name == "edit-list" {
                        app.prompt(Popup::EditList(t.clone()));
                        app.menu_input = t.name
                    } else {
                        app.prompt(Popup::DeleteList(t))
                    }
                }
            }
            "menu" => {
                if let Some(song) = app.core.song.clone() {
                    app.prompt(Popup::Menu {
                        song,
                        at: pos2(877., 331.),
                        index: Some(0),
                    })
                }
            }
            "devices" => {
                app.go(Page::Settings);
                app.setting = 1;
                app.prompt(Popup::Devices)
            }
            "discover" => app.go(Page::Discover),
            "chart" => app.go(Page::Charts),
            "search" => {
                app.search = "星空".into();
                app.search_now()
            }
            "covers" => {
                self.click(1202., 114.);
                self.key(Key::ArrowRight, false);
                self.key(Key::ArrowRight, false);
                self.key(Key::ArrowRight, false)
            }
            "artist" | "album" => {
                app.core.prefs.coverflow = false;
                if let Some(PageData::Songs(rows)) = app
                    .core
                    .data_for(&Query::Search(app.core.src(), "星空".into()))
                {
                    let dest = if name == "artist" {
                        rows.iter().find_map(|s| s.artist_ref(0)).map(Page::Artist)
                    } else {
                        rows.iter().find_map(|s| s.album_card()).map(Page::Tracks)
                    };
                    if let Some(p) = dest {
                        app.go(p)
                    }
                }
            }
            "playlist" => {
                let cards = app.core.cards(&Query::Discover(app.core.src()));
                if let Some(c) = cards.first() {
                    app.go(Page::Tracks(c.clone()))
                }
            }
            "english" => {
                app.search.clear();
                app.core.prefs.language = "en".into();
                app.go(Page::Settings);
                app.setting = 2
            }
            "minimum" => {
                app.core.prefs.language = "zh".into();
                app.go(Page::Home);
                ctx.send_viewport_cmd(Cmd::InnerSize(vec2(820., 550.)))
            }
            "input-search" => {
                ctx.send_viewport_cmd(Cmd::InnerSize(vec2(1280., 850.)));
                self.key(Key::F, true);
                self.raw.push_back(vec![Event::Text("海边".into())])
            }
            "input-submit" => self.key(Key::Enter, false),
            "recent" => {
                app.search.clear();
                self.key(Key::F, true)
            }
            "input-repeat" => self.click(825., 168.),
            "pause" => {
                app.go(Page::Home);
                ctx.memory_mut(|m| m.stop_text_input());
                self.key(Key::Space, false)
            }
            "resume" => self.key(Key::Space, false),
            "seek" => app.core.seek(5100),
            "seek-click" => self.click(640., 663.),
            "like" | "unlike" => self.click(640., 588.),
            "lyrics-click" => {
                app.go(Page::Now);
                app.core.seek(2200);
                for _ in 0..13 {
                    self.raw.push_back(vec![])
                }
                self.click(715., 378.)
            }
            "finish" => {
                app.core.prefs.volume = 0.;
                app.go(Page::Home);
                app.core.toast = None
            }
            _ => {}
        }
    }
    fn verify(&self, app: &Desktop, ctx: &Context, name: &str) {
        let passed = match name {
            "home" => {
                app.core.playing()
                    && app
                        .core
                        .song
                        .as_ref()
                        .is_some_and(|s| s.src == Source::Local)
            }
            "now" => !app.core.lines.is_empty() && app.core.lyric_index().is_some(),
            "local" => app.selected.as_ref().is_some_and(|t| t.kind == Kind::Local),
            "settings" => app.page == Page::Settings,
            #[cfg(target_os = "macos")]
            "glass-more" | "glass-blur" | "glass-sharp" | "glass-default" => {
                let target = if name == "glass-default" { 0.58 } else { 0.75 };
                app.glass_active
                    && (app.core.prefs.player_transparency - target).abs() < 0.011
                    && app.core.prefs.system_blur == (name == "glass-blur")
                    && app.window.blur_matches(app.core.prefs.system_blur)
            }
            "theme-menu" => app.glass_active && matches!(app.popup, Popup::Sources),
            "theme-glass" | "theme-classic" | "theme-return" | "theme-fallback" => {
                let expected = match name {
                    "theme-glass" | "theme-fallback" => AppTheme::LiquidGlass,
                    "theme-classic" => AppTheme::Classic,
                    _ => self.initial_theme,
                };
                app.page == Page::Settings
                    && app.core.prefs.theme == expected
                    && app.glass_active == (expected == AppTheme::LiquidGlass)
                    && (app.glass_active || !app.frost.allocated())
                    && app.core.prefs.language == "zh"
            }
            "project-link" | "copy-project" => self.project_action,
            "about-en" => {
                app.page == Page::Settings && app.setting == 0 && app.core.prefs.language == "en"
            }
            "credits" => matches!(app.popup, Popup::Licenses(0)),
            "credits-font" => matches!(app.popup, Popup::Licenses(1)),
            "credits-libs" => matches!(app.popup, Popup::Licenses(2)),
            "playback" => app.setting == 1,
            "lyrics" => app.setting == 2,
            "cockpit" => {
                app.core.prefs.cockpit.enabled
                    && app.core.prefs.cockpit.side == 1
                    && !app.core.prefs.floating_lyrics
            }
            "cockpit-picker" => {
                matches!(app.popup, Popup::CockpitColor) && app.core.prefs.cockpit.side == 0
            }
            "cockpit-left" => {
                let p = &app.core.prefs.cockpit;
                p.enabled
                    && p.side == 0
                    && p.colors == 1
                    && p.color == [203, 136, 255]
                    && p.tint > 0.5
            }
            "cockpit-glass" => {
                let p = &app.core.prefs.cockpit;
                p.enabled && p.glass && p.inertia && p.translation
            }
            "cockpit-aurora" => {
                let p = &app.core.prefs.cockpit;
                p.enabled && p.colors == 4 && p.side == 1 && !p.glass && p.translation
            }
            "cockpit-wrap" => {
                app.core.prefs.cockpit.colors == 2
                    && app.core.prefs.floating_lyrics
                    && app.overlay.cockpit_status() == (true, false)
            }
            "cockpit-minimized" => {
                ctx.input(|i| i.viewport().minimized == Some(true))
                    && app.core.lyric_index() == Some(2)
                    && app.core.position() > 9300
                    && app.overlay.cockpit_status().0
            }
            "cockpit-title" => {
                app.core.lines.is_empty()
                    && app.core.playing()
                    && app.overlay.cockpit_status().0
                    && app.core.song.as_ref().is_some_and(|s| s.title == "夜航")
            }
            "cockpit-return" => {
                app.core.playing()
                    && app
                        .core
                        .lines
                        .first()
                        .is_some_and(|l| l.text == "界面测试第一行")
                    && app
                        .core
                        .song
                        .as_ref()
                        .is_some_and(|s| s.title == "晚风与星光")
            }
            "cockpit-off" => {
                !app.core.prefs.cockpit.enabled && app.overlay.cockpit_status() == (false, false)
            }
            "on-screen" => app.setting == 3,
            "keys" => app.setting == 4,
            "search" => {
                matches!(app.core.data_for(&Query::Search(app.core.src(),"星空".into())),Some(PageData::Songs(v)) if !v.is_empty())
            }
            "covers" => app.core.prefs.coverflow && app.flow_target == 3,
            "artist" => matches!(app.page, Page::Artist(_)),
            "album" | "playlist" => matches!(app.page, Page::Tracks(_)),
            "minimum" => ctx.input(|i| i.screen_rect().width() < 850.),
            "input-search" => app.search == "海边",
            "input-submit" => app.page == Page::Search("海边".into()),
            "recent" => app.recent_rect.is_some(),
            "input-repeat" => app.search == "星空" && app.page == Page::Search("星空".into()),
            "pause" => app.core.paused,
            "resume" => app.core.playing(),
            "seek" => app.core.position().abs_diff(5700) < 1800,
            "seek-click" => app.core.position().abs_diff(58000) < 2000,
            "like" | "unlike" => app
                .core
                .song
                .as_ref()
                .is_some_and(|s| app.core.liked(s) == (name == "like")),
            "lyrics-click" => app.core.position().abs_diff(5400) < 1400,
            _ => true,
        };
        self.check(
            passed,
            &format!(
                "{name}  page={:?} setting={} time={}ms",
                std::mem::discriminant(&app.page),
                app.setting,
                app.core.position()
            ),
        );
        if matches!(
            name,
            "cockpit"
                | "cockpit-left"
                | "cockpit-glass"
                | "cockpit-aurora"
                | "cockpit-wrap"
                | "cockpit-minimized"
                | "cockpit-title"
                | "cockpit-return"
        ) {
            let file = format!("{name}-overlay.png");
            self.check(
                overlay_alpha(&self.root.join(&file), true),
                &format!("{file} alpha"),
            );
        }
        if name == "cockpit" {
            let flags =
                std::fs::read_to_string(self.root.join("cockpit.flags")).unwrap_or_default();
            self.check(
                flags == "ok",
                &format!("Topmost, mouse passthrough  {flags}"),
            );
        }
        if name == "cockpit-glass" {
            let (open, lens) = app.overlay.cockpit_status();
            self.check(
                open,
                &format!("Glass viewport active, native refraction={lens}"),
            );
        }
        if name == "now" {
            for i in 0..OVERLAY_COUNT {
                let file = format!("overlay-{i}.png");
                self.check(
                    overlay_alpha(&self.root.join(&file), i == 0),
                    &format!("{file} alpha"),
                )
            }
        }
    }
    pub fn step(&mut self, app: &mut Desktop, ctx: &Context) {
        ctx.request_repaint_after(Duration::from_millis(24));
        if self.started.elapsed().as_secs() > 140 {
            self.check(false, "timeout");
            ctx.send_viewport_cmd(Cmd::Close);
            return;
        }
        let Some(&name) = VIEWS.get(self.index) else {
            return;
        };
        if self.pending {
            if let Some(img) = ctx.input(|i| {
                i.events.iter().find_map(|ev| match ev {
                    Event::Screenshot {
                        viewport_id, image, ..
                    } if *viewport_id == ViewportId::ROOT => Some(image.clone()),
                    _ => None,
                })
            }) {
                save_image(&self.root.join(format!("{name}.png")), &img);
                self.verify(app, ctx, name);
                if matches!(
                    name,
                    "theme-glass"
                        | "theme-fallback"
                        | "theme-classic"
                        | "glass-more"
                        | "glass-default"
                        | "glass-blur"
                        | "glass-sharp"
                ) {
                    let w = img.width();
                    let h = img.height();
                    let clear = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)]
                        .iter()
                        .all(|&p| img[p].a() == 0);
                    // This space between the section heading and the search box
                    // is painted by the window alone, at any display scaling.
                    let px = img[(w * 45 / 100, h * 13 / 100)];
                    #[cfg(not(target_os = "macos"))]
                    let ok = match name {
                        "theme-classic" => px == BG,
                        "theme-fallback" => (160..=219).contains(&px.a()) && px.b() > px.r(),
                        _ => px.a() > 0 && px.b() > px.r(),
                    };
                    #[cfg(target_os = "macos")]
                    let (clear, ok) = if !app.window.can_blend() {
                        (!clear, px.a() == 255)
                    } else if name == "theme-classic" {
                        (clear, px == BG)
                    } else {
                        // Sample the surface itself, before AppKit blends it.
                        let transmission = app.window.transmission(&app.core.prefs);
                        let alpha = (255. * (1. - transmission)).round() as u8;
                        (
                            clear,
                            (alpha..=alpha + 19).contains(&px.a()) && px.b() > px.r(),
                        )
                    };
                    self.check(
                        clear && ok,
                        &format!("{name} corners and background {px:?}"),
                    );
                }
                self.index += 1;
                self.last = Instant::now();
                self.pending = false;
                if let Some(next) = VIEWS.get(self.index) {
                    self.enter(app, ctx, next)
                } else {
                    ctx.send_viewport_cmd(Cmd::Close)
                }
            }
            return;
        }
        let elapsed = self.last.elapsed().as_secs_f32();
        if elapsed < 0.54 || !self.raw.is_empty() {
            return;
        }
        if name == "idle" && elapsed < 12. {
            let data = app.core.cards(&Query::Discover(app.core.src())).to_vec();
            if data
                .iter()
                .take(4)
                .filter(|v| app.core.art.get(&v.cover, v.src).is_some())
                .count()
                < 4
            {
                return;
            }
        }
        if elapsed < 9. {
            if app.core.loading || app.core.importing {
                return;
            }
            let src = app.core.src();
            let q = match &app.page {
                Page::Search(text) => Some(Query::Search(src, text.clone())),
                Page::Artist(a) => Some(Query::Artist(a.clone())),
                Page::Charts => Some(Query::Charts(src)),
                Page::Tracks(c) => Some(Query::Songs(c.clone())),
                _ => None,
            };
            if let Some(q) = q {
                if matches!(app.core.state(&q), PageState::Loading) {
                    return;
                }
            }
            if matches!(
                name,
                "discover" | "search" | "chart" | "covers" | "album" | "playlist" | "artist"
            ) && elapsed < 2.3
            {
                return;
            }
        }
        if matches!(name, "home" | "now" | "input-repeat") && elapsed < 1.65 {
            return;
        }
        if name.starts_with("cockpit") && elapsed < 1.05 {
            return;
        }
        if matches!(
            name,
            "cockpit"
                | "cockpit-left"
                | "cockpit-glass"
                | "cockpit-aurora"
                | "cockpit-wrap"
                | "cockpit-minimized"
                | "cockpit-title"
                | "cockpit-return"
        ) {
            app.overlay
                .capture_cockpit(self.root.join(format!("{name}-overlay.png")));
        }
        self.pending = true;
        ctx.send_viewport_cmd(Cmd::Screenshot(UserData::default()))
    }
}
