use super::*;
const ROW: f32 = 65.;
const COCKPIT_ROW: f32 = 59.;
const COCKPIT_ITEMS: usize = 8;

struct Form<'a, 'b> {
    c: &'a mut Canvas<'b>,
    x: f32,
    y: f32,
    width: f32,
    num: usize,
    row_height: f32,
}
impl Form<'_, '_> {
    fn group(&mut self, rows: usize, name: &str, sub: &str) {
        let b = r(
            self.x,
            self.y,
            self.width,
            rows as f32 * self.row_height + 64.,
        );
        self.c.surface(b, 20., Material::Pane, PANEL);
        let x = b.left() + 20.;
        self.c.left(name, x, self.y + 27., 17., BOLD, FG);
        self.c.left(
            sub,
            x + self.c.width(name, 17., BOLD) + 14.,
            self.y + 28.,
            13.5,
            MED,
            DIM,
        );
        self.y += 54.;
    }
    fn end(&mut self) {
        self.y += 30.
    }
    fn row(&mut self, name: &str, sub: &str, w: f32) -> Rect {
        let b = r(self.x + 20., self.y, self.width - 40., self.row_height);
        let top = b.center().y - ROW * 0.5;
        self.y += self.row_height;
        self.num += 1;
        let c = &self.c;
        if c.p.clip_rect().intersects(c.rect(b)) {
            c.line(
                b.left_top(),
                b.right_top(),
                1.,
                white(if c.liquid() { 26 } else { 13 }),
            );
            let line_w = b.width() - w - 22.;
            c.fit(
                name,
                r(
                    b.left(),
                    top + if sub.is_empty() { 17. } else { 8. },
                    line_w,
                    28.,
                ),
                16.5,
                MED,
                FG,
                false,
            );
            if !sub.is_empty() {
                c.fit(
                    sub,
                    r(b.left(), top + 34., line_w, 23.),
                    13.5,
                    TEXT,
                    DIM,
                    false,
                )
            }
        }
        r(b.right() - w, b.top(), w, self.row_height)
    }
    fn stepper(&mut self, name: &str, desc: &str, options: &[&str], selected: &mut usize) {
        let b = self.row(name, desc, 228.);
        for (i, icon) in [Icon::Left, Icon::Right].into_iter().enumerate() {
            let x = if i == 0 {
                b.left() + 17.
            } else {
                b.right() - 17.
            };
            let key = square(x, b.center().y, 34.);
            let hit = self.c.hit(("step", self.num, i), key);
            self.c.surface(
                key,
                10.,
                Material::Button,
                white((13. + hit.hover * 17.) as u8),
            );
            self.c.icon(icon, key.center(), 16., FG);
            if hit.click {
                let step = if i == 0 { options.len() - 1 } else { 1 };
                *selected = (*selected + step) % options.len();
            }
        }
        self.c.fit(
            options[*selected],
            b.shrink2(vec2(39., 0.)),
            16.,
            MED,
            FG,
            true,
        );
    }
    fn desktop_toggle(&mut self, name: &str, desc: &str, v: &mut bool) {
        #[cfg(target_os = "linux")]
        if !crate::linux::x11() {
            let note = self.c.t(
                "需要 X11 或 XWayland，请在兼容模式下启动",
                "Requires an X11 or XWayland session",
            );
            self.row(name, note, 0.);
            return;
        }
        self.toggle(name, desc, v);
    }
    fn toggle(&mut self, name: &str, desc: &str, v: &mut bool) -> bool {
        let item = self.row(name, desc, 46.);
        self.c.toggle(
            ("toggle", self.num),
            center(item.center().x, item.center().y, 45., 26.),
            v,
        )
    }
    fn slider(
        &mut self,
        name: &str,
        desc: &str,
        v: &mut f32,
        (lo, hi): (f32, f32),
        step: f32,
        label: &str,
    ) -> bool {
        let item = self.row(name, desc, 296.);
        let mut x = (*v - lo) / (hi - lo);
        let cy = item.center().y;
        let changed = self.c.slider(
            ("settings", self.num),
            r(item.left() + 6., cy - 15., 207., 30.),
            &mut x,
            ACCENT,
        );
        if changed {
            *v = (((lo + (hi - lo) * x) / step).round() * step).clamp(lo, hi)
        }
        self.c.right(label, item.right(), cy, 15., MED, SOFT);
        changed
    }
    fn choice(&mut self, name: &str, desc: &str, labels: &[&str], idx: &mut usize) -> bool {
        let item = self.row(name, desc, 279.);
        let cy = item.center().y;
        let b = center(item.center().x, cy, item.width(), 34.);
        self.c.surface(b, 17., Material::Inset, white(12));
        let original = *idx;
        let w = b.width() / labels.len() as f32;
        for (i, label) in labels.iter().enumerate() {
            let option = r(b.left() + i as f32 * w, b.top(), w, b.height());
            let h = self.c.hit(("choice", self.num, i), option);
            if i == *idx {
                self.c.surface(option, 17., Material::Primary, ACCENT)
            } else if h.hover > 0. {
                self.c.fill(option, 17., white((12. * h.hover) as u8))
            }
            self.c.mid(
                label,
                option.center().x,
                cy,
                14.5,
                MED,
                if i == *idx { FG } else { SOFT },
            );
            if h.click {
                *idx = i
            }
        }
        *idx != original
    }
    fn action(&mut self, label: &str, desc: &str, value: &str) -> bool {
        let b = self.row(label, desc, 302.);
        let button = center(b.center().x, b.center().y, 302., 38.);
        let h = self.c.hint(("action", self.num), button, value);
        self.c.surface(
            button,
            13.,
            Material::Button,
            white((14. + 11. * h.hover) as u8),
        );
        self.c.fit(
            value,
            r(b.left() + 16., b.top(), b.width() - 52., b.height()),
            14.5,
            MED,
            FG,
            false,
        );
        self.c
            .icon(Icon::Right, pos2(b.right() - 20., b.center().y), 14., SOFT);
        h.click
    }
}
fn pc(v: f32) -> String {
    format!("{}%", (v * 100.).round() as i32)
}
impl Desktop {
    pub(super) fn settings(&mut self, c: &mut Canvas, b: Rect) {
        let en = c.english;
        let sections = if en {
            [
                ("General", "Theme, language and window"),
                ("Playback", "Volume, sound and quality"),
                ("Lyrics", "Timed, desktop and cockpit"),
                ("On-screen", "Song card and Dynamic Island"),
                ("Hotkeys", "Keyboard controls"),
            ]
        } else {
            [
                ("通用", "主题、语言和窗口"),
                ("播放设置", "音量、音质和音效"),
                ("歌词", "逐字、桌面和驾驶舱歌词"),
                ("屏幕显示", "歌曲卡片、灵动岛"),
                ("快捷键", "控制播放器"),
            ]
        };
        c.left(
            c.t("设置", "Settings"),
            b.left(),
            b.top() + 17.,
            30.,
            DISPLAY,
            FG,
        );
        c.left(
            c.t(
                "修改立即生效并自动保存",
                "Changes apply instantly and are saved automatically",
            ),
            b.left(),
            b.top() + 49.,
            15.,
            MED,
            SOFT,
        );
        let rail = r(b.left(), b.top() + 77., 282., b.height() - 77.);
        c.surface(rail, 22., Material::Pane, PANEL);
        for (i, (name, desc)) in sections.iter().enumerate() {
            let item = r(
                rail.left() + 8.,
                rail.top() + 9. + 73. * i as f32,
                rail.width() - 16.,
                68.,
            );
            let h = c.hit(("settings-nav", i), item);
            let selected = self.setting == i;
            if selected {
                c.surface(item, 15., Material::Selected, white(24));
            } else {
                c.fill(item, 15., white((h.hover * 14.) as u8));
            }
            c.left(
                name,
                item.left() + 16.,
                item.top() + 22.,
                17.,
                BOLD,
                if selected { FG } else { white(208) },
            );
            c.fit(
                desc,
                r(item.left() + 16., item.top() + 35., item.width() - 24., 24.),
                13.5,
                MED,
                if selected { SOFT } else { DIM },
                false,
            );
            if h.click {
                self.setting = i;
                self.binding = None;
                self.page_scroll.reset()
            }
        }
        let area = r(
            rail.right() + 24.,
            rail.top(),
            b.width() - rail.width() - 24.,
            rail.height(),
        );
        let glass_options =
            cfg!(target_os = "macos") && self.core.prefs.theme == AppTheme::LiquidGlass;
        let heights = if self.setting == 0 {
            [3, 3, 0]
        } else if self.setting == 1 {
            [5, 2, 0]
        } else if matches!(self.setting, 2 | 3) {
            [4, 5, 0]
        } else {
            [9, 0, 0]
        };
        let mut total: f32 = heights
            .iter()
            .filter(|v| **v > 0)
            .map(|n| *n as f32 * ROW + 84.)
            .sum();
        if self.setting == 2 {
            total += COCKPIT_ITEMS as f32 * COCKPIT_ROW + 84.;
        }
        if self.setting == 0 && glass_options {
            total += 2. * ROW * 0.75;
        }
        let shift = self.page_scroll.value(c, "settings", area, total);
        let clip = c.clip(area);
        let mut f = Form {
            c,
            x: area.left(),
            y: area.top() - shift,
            width: (area.width() - 17.).min(1100.),
            num: 0,
            row_height: ROW,
        };
        let prefs = &mut self.core.prefs;
        macro_rules! t {
            ($zh:expr,$en:expr) => {
                if en {
                    $en
                } else {
                    $zh
                }
            };
        }
        let mut popup = None;
        match self.setting {
            0 => {
                // Keep the About group reachable at the original window height.
                f.row_height = ROW * 0.75;
                f.group(
                    if glass_options { 6 } else { 4 },
                    t!("界面", "Interface"),
                    t!("主题、语言和窗口", "Theme, language and window"),
                );
                {
                    let mut theme = usize::from(prefs.theme == AppTheme::LiquidGlass);
                    if f.choice(
                        t!("主题", "Theme"),
                        t!(
                            "切换播放器和桌面小组件的外观",
                            "Style the player and desktop widgets"
                        ),
                        &[
                            t!("经典黑", "Classic Black"),
                            t!("液态玻璃", "Liquid Glass"),
                        ],
                        &mut theme,
                    ) {
                        prefs.theme = if theme == 1 {
                            AppTheme::LiquidGlass
                        } else {
                            AppTheme::Classic
                        };
                        f.c.ctx().request_repaint();
                    }
                }
                #[cfg(target_os = "macos")]
                if glass_options {
                    let tag = pc(prefs.player_transparency);
                    let hint = if crate::macos::reduce_transparency() {
                        t!(
                            "系统已开启「降低透明度」",
                            "Reduce Transparency is enabled in macOS"
                        )
                    } else if crate::macos::increase_contrast() {
                        t!(
                            "系统已开启「增强对比度」，实际透明度最高为 35%",
                            "Increase Contrast limits transparency to 35%"
                        )
                    } else {
                        t!(
                            "只调整主窗口背景，文字和封面保持清晰",
                            "Keep text and artwork fully visible"
                        )
                    };
                    f.slider(
                        t!("背景透明度", "Background transparency"),
                        hint,
                        &mut prefs.player_transparency,
                        GLASS_RANGE,
                        0.01,
                        &tag,
                    );
                    f.toggle(
                        t!("系统模糊", "System blur"),
                        t!(
                            "柔化主窗口、歌曲卡片和灵动岛背后的画面",
                            "Soften the desktop behind the player and widgets"
                        ),
                        &mut prefs.system_blur,
                    );
                }
                let mut lang = usize::from(en);
                if f.choice(
                    t!("语言", "Language"),
                    t!("选择播放器界面语言", "Choose the player interface language"),
                    &["简体中文", "English"],
                    &mut lang,
                ) {
                    prefs.language = if lang == 1 { "en" } else { "zh" }.into()
                }
                f.desktop_toggle(
                    t!("窗口置顶", "Always on top"),
                    t!(
                        "让播放器保持在其他窗口上方",
                        "Keep the main player above other windows"
                    ),
                    &mut prefs.always_on_top,
                );
                f.toggle(
                    t!("封面取色", "Cover colors"),
                    t!(
                        "播放页背景跟随专辑封面的颜色",
                        "Tint the playing view with colors from the cover"
                    ),
                    &mut prefs.accent_from_cover,
                );
                f.end();
                f.row_height = ROW;
                const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
                const AUTHOR: &str = concat!(
                    env!("CARGO_PKG_AUTHORS"),
                    "/",
                    env!("CARGO_PKG_NAME"),
                    " · GPL-3.0"
                );
                f.group(3, t!("关于", "About"), crate::APP_NAME);
                let right = f.x + f.width - 20.;
                let y = f.y - 26.;
                let w = f.c.width(PROJECT, 13.5, MED);
                let link = f.c.hint(
                    "open-repo",
                    r(right - w, y - 15., w, 30.),
                    t!("在浏览器中打开项目", "Open project in browser"),
                );
                f.c.right(PROJECT, right, y, 13.5, MED, mix(SOFT, FG, link.hover));
                if link.click {
                    f.c.ctx().open_url(egui::OpenUrl::new_tab(PROJECT));
                }
                let b = f.row(
                    t!("桌面版", "Desktop edition"),
                    if cfg!(target_os = "linux") {
                        match std::env::consts::ARCH {
                            "x86_64" => "Rust · Linux x64",
                            "aarch64" => "Rust · Linux ARM64",
                            _ => "Rust · Linux",
                        }
                    } else if cfg!(target_os = "macos") {
                        if cfg!(target_arch = "aarch64") {
                            "Rust · macOS Apple Silicon"
                        } else {
                            "Rust · macOS Intel"
                        }
                    } else {
                        "Rust · Windows x64"
                    },
                    260.,
                );
                f.c.right(
                    env!("CARGO_PKG_VERSION"),
                    b.right(),
                    b.center().y,
                    16.,
                    BOLD,
                    SOFT,
                );
                let b = f.row(t!("作者", "Author"), AUTHOR, 174.);
                if f.c.pill(
                    "copy-repo",
                    center(b.right() - 87., b.center().y, 174., 36.),
                    t!("复制项目链接", "Copy project link"),
                    false,
                ) {
                    f.c.ctx().copy_text(PROJECT.into());
                    self.core.notice(t!("已复制项目链接", "Link copied"))
                }
                let b = f.row(
                    t!("开源许可", "Licenses"),
                    t!(
                        "播放器、字体和第三方组件",
                        "Player, fonts and third-party components"
                    ),
                    260.,
                );
                if f.c.pill(
                    "view-credits",
                    center(b.right() - 87., b.center().y, 174., 36.),
                    t!("查看许可", "View licenses"),
                    false,
                ) {
                    popup = Some(Popup::Licenses(0))
                }
            }
            1 => {
                f.group(
                    5,
                    t!("播放器", "Player"),
                    t!("音量和音质", "Volume and quality"),
                );
                let tag = pc(prefs.volume);
                f.slider(
                    t!("音量", "Volume"),
                    t!("播放音量", "Playback volume"),
                    &mut prefs.volume,
                    (0., 1.),
                    0.01,
                    &tag,
                );
                let levels = if en {
                    ["Standard", "High", "Lossless"]
                } else {
                    ["标准", "极高", "无损"]
                };
                f.choice(
                    t!("默认音质", "Default quality"),
                    t!(
                        "每首歌曲开始播放时使用的音质",
                        "Quality used at the start of each song"
                    ),
                    &levels,
                    &mut prefs.quality,
                );
                f.toggle(
                    t!("音量均衡", "Volume normalization"),
                    t!(
                        "让每首歌曲保持相近的响度",
                        "Keep songs at a similar loudness"
                    ),
                    &mut prefs.normalize,
                );
                let current = if prefs.device_name.is_empty() {
                    t!("系统默认设备", "System default")
                } else {
                    &prefs.device_name
                };
                if f.action(
                    t!("音频输出", "Output device"),
                    t!("选择音乐播放设备", "Choose where music is played"),
                    current,
                ) {
                    popup = Some(Popup::Devices)
                }
                f.toggle(
                    t!("动态频谱", "Audio spectrum"),
                    t!(
                        "根据音乐实时绘制频谱和波形",
                        "Show a live spectrum and waveform"
                    ),
                    &mut prefs.visualizer,
                );
                f.end();
                f.group(
                    2,
                    t!("其他播放器", "Other players"),
                    if cfg!(target_os = "linux") {
                        t!("系统媒体 · MPRIS", "System media · MPRIS")
                    } else if cfg!(target_os = "macos") {
                        t!(
                            "音乐 / Spotify · 需允许自动化",
                            "Music / Spotify · Automation permission"
                        )
                    } else {
                        t!("Windows 媒体", "Windows media")
                    },
                );
                f.toggle(
                    t!("显示其他播放器", "Show other players"),
                    t!(
                        "空闲时，使用系统媒体的歌曲名和歌手在当前音源匹配歌词",
                        "Find lyrics using the active song title and artist"
                    ),
                    &mut prefs.system_media,
                );
                let mut offset = prefs.media_offset as f32;
                if f.slider(
                    t!("其他播放器歌词偏移", "Media lyrics offset"),
                    t!("微调系统媒体的歌词位置", "Adjust timing for system media"),
                    &mut offset,
                    (-3000., 3000.),
                    50.,
                    &format!("{offset_val} ms", offset_val = prefs.media_offset),
                ) {
                    prefs.media_offset = offset as i64
                }
            }
            2 => {
                f.group(4, t!("歌词显示", "Lyrics"), t!("正在播放", "Now playing"));
                f.toggle(
                    t!("逐字高亮", "Word highlighting"),
                    t!(
                        "有逐字时间信息时跟随演唱进度",
                        "Highlight words when timings are available"
                    ),
                    &mut prefs.words,
                );
                f.toggle(
                    t!("翻译", "Translation"),
                    t!("在歌词下方显示译文", "Show translations below each line"),
                    &mut prefs.translation,
                );
                let mut offset = prefs.lyric_offset as f32;
                if f.slider(
                    t!("歌词偏移", "Lyrics offset"),
                    t!(
                        "正值提前显示，负值延后显示",
                        "Positive values show lyrics earlier"
                    ),
                    &mut offset,
                    (-10000., 10000.),
                    50.,
                    &format!("{} ms", prefs.lyric_offset),
                ) {
                    prefs.lyric_offset = offset as i64
                }
                let label = format!("{:.0} px", prefs.font_size);
                f.slider(
                    t!("字号", "Font size"),
                    t!("正在播放页面的歌词大小", "Lyric size in the playing view"),
                    &mut prefs.font_size,
                    (16., 50.),
                    1.,
                    &label,
                );
                f.end();
                f.group(
                    5,
                    t!("桌面歌词", "Desktop lyrics"),
                    t!("悬浮显示", "Overlay"),
                );
                f.desktop_toggle(
                    t!("显示桌面歌词", "Show desktop lyrics"),
                    t!(
                        "背景全透明，未锁定时可拖动歌词",
                        "Transparent background, draggable when unlocked"
                    ),
                    &mut prefs.floating_lyrics,
                );
                let align = if en {
                    ["Left", "Right", "Bottom"]
                } else {
                    ["左侧", "右侧", "底部"]
                };
                if f.choice(
                    t!("默认位置", "Position"),
                    t!(
                        "更改后重置悬浮歌词的位置",
                        "Changing this resets the saved position"
                    ),
                    &align,
                    &mut prefs.lyric_side,
                ) {
                    prefs.overlay_pos[0] = None;
                    self.overlay.reset(0)
                }
                let scale = format!("{:.2}×", prefs.lyric_size);
                f.slider(
                    t!("大小", "Size"),
                    t!("缩放桌面歌词", "Scale the lyric window"),
                    &mut prefs.lyric_size,
                    (0.6, 1.8),
                    0.05,
                    &scale,
                );
                let colors = if en {
                    ["Cover", "White", "Rose", "Blue", "Rainbow", "Aurora"]
                } else {
                    ["封面取色", "纯白", "玫红", "天蓝", "彩虹", "极光"]
                };
                if f.action(
                    t!("歌词配色", "Lyric colors"),
                    t!("点击切换颜色", "Click to cycle through colors"),
                    colors[prefs.lyric_color],
                ) {
                    prefs.lyric_color = (prefs.lyric_color + 1) % colors.len()
                }
                let label = pc(prefs.lyric_tint);
                f.slider(
                    t!("文字着色", "Letter tint"),
                    t!("调整歌词着色程度", "How much color goes into each letter"),
                    &mut prefs.lyric_tint,
                    (0., 1.),
                    0.01,
                    &label,
                );
                f.end();
                f.row_height = COCKPIT_ROW;
                let cockpit = &mut prefs.cockpit;
                f.group(
                    COCKPIT_ITEMS,
                    t!("驾驶舱歌词", "Cockpit lyrics"),
                    t!("贴在屏幕一侧", "Along the screen edge"),
                );
                f.desktop_toggle(
                    t!("驾驶舱歌词", "Cockpit lyrics"),
                    t!(
                        "在屏幕一侧显示发光歌词，鼠标可穿透",
                        "Show glowing lyrics at the screen edge. Clicks pass through."
                    ),
                    &mut cockpit.enabled,
                );
                f.stepper(
                    t!("驾驶舱位置", "Cockpit side"),
                    t!("选择歌词贴靠的屏幕边缘", "Choose the side of the screen"),
                    &if en {
                        ["Left", "Right"]
                    } else {
                        ["左侧", "右侧"]
                    },
                    &mut cockpit.side,
                );
                f.stepper(
                    t!("驾驶舱配色", "Cockpit colors"),
                    t!(
                        "可跟随封面主色、使用自定义颜色，或选择渐变、彩虹和极光",
                        "Use the cover, a custom color, a gradient, rainbow or aurora"
                    ),
                    &if en {
                        [
                            "Cover color",
                            "Custom color",
                            "Cover gradient",
                            "Rainbow",
                            "Aurora",
                        ]
                    } else {
                        ["封面主色", "自定义颜色", "封面渐变", "彩虹", "极光"]
                    },
                    &mut cockpit.colors,
                );
                let b = f.row(
                    t!("驾驶舱颜色", "Cockpit color"),
                    t!(
                        "选取颜色后自动切换到自定义配色",
                        "Picking a color switches to Custom color"
                    ),
                    150.,
                );
                let [red, green, blue] = cockpit.color;
                let swatch = square(b.left() + 19., b.center().y, 30.);
                let h = f.c.hit("cockpit-color", b);
                f.c.fill(swatch, 9., C::from_rgb(red, green, blue));
                f.c.stroke(swatch, 9., 1., white(96));
                f.c.left(
                    &format!("#{red:02X}{green:02X}{blue:02X}"),
                    b.left() + 46.,
                    b.center().y,
                    16.,
                    BOLD,
                    mix(SOFT, FG, h.hover),
                );
                if h.click {
                    popup = Some(Popup::CockpitColor);
                }
                let tint = pc(cockpit.tint);
                f.slider(
                    t!("文字染色", "Text tint"),
                    t!(
                        "0% 为白字配彩色光晕，数值越大文字颜色越浓",
                        "At 0%, the letters stay white and only the glow is colored"
                    ),
                    &mut cockpit.tint,
                    (0., 1.),
                    0.01,
                    &tint,
                );
                f.toggle(
                    t!("玻璃字", "Glass text"),
                    if cfg!(unix) {
                        t!(
                            "半透明字形搭配玻璃高光和光晕",
                            "Translucent letters with glass highlights and glow"
                        )
                    } else {
                        t!(
                            "让字形透出并轻微折射背景，边缘带有玻璃高光",
                            "Refract the background through translucent letters"
                        )
                    },
                    &mut cockpit.glass,
                );
                f.toggle(
                    t!("惯性", "Inertia"),
                    t!(
                        "移动鼠标时歌词轻微滞后，停下后回弹",
                        "Lyrics drift slightly as the pointer moves, then spring back"
                    ),
                    &mut cockpit.inertia,
                );
                f.toggle(
                    t!("歌词翻译", "Lyric translation"),
                    t!(
                        "歌曲有翻译时，在每句歌词下方显示译文",
                        "Show a translation below each line when available"
                    ),
                    &mut cockpit.translation,
                );
            }
            3 => {
                f.group(
                    4,
                    t!("歌曲卡片", "Song card"),
                    t!("液态玻璃", "Liquid glass"),
                );
                f.desktop_toggle(
                    t!("显示歌曲卡片", "Show song card"),
                    t!(
                        "显示专辑封面、歌曲和播放进度",
                        "Show the cover, track and progress"
                    ),
                    &mut prefs.song_card,
                );
                let scale = format!("{:.1}×", prefs.overlay_scale);
                f.slider(
                    t!("缩放", "Scale"),
                    t!("歌曲卡片大小", "Card size"),
                    &mut prefs.overlay_scale,
                    (0.6, 2.),
                    0.1,
                    &scale,
                );
                f.toggle(
                    t!("暂停时显示", "Show when paused"),
                    t!(
                        "暂停播放时保持卡片可见",
                        "Keep the card visible when paused"
                    ),
                    &mut prefs.card_paused,
                );
                let transparency = pc(prefs.card_transparency);
                f.slider(
                    t!("玻璃透明度", "Glass transparency"),
                    t!(
                        "调节歌曲卡片背景的透明程度",
                        "How much of the desktop shows through"
                    ),
                    &mut prefs.card_transparency,
                    (0.2, 0.9),
                    0.01,
                    &transparency,
                );
                f.end();
                f.group(
                    5,
                    t!("灵动岛", "Dynamic Island"),
                    t!("液态玻璃", "Liquid glass"),
                );
                f.desktop_toggle(
                    t!("显示灵动岛", "Show Dynamic Island"),
                    t!(
                        "在屏幕顶部显示正在播放的歌曲",
                        "Show playback at the top of the screen"
                    ),
                    &mut prefs.island,
                );
                let transparency = pc(prefs.island_transparency);
                f.slider(
                    t!("玻璃透明度", "Glass transparency"),
                    t!(
                        "调节灵动岛背景的透明程度",
                        "How much of the desktop shows through"
                    ),
                    &mut prefs.island_transparency,
                    (0.2, 0.9),
                    0.01,
                    &transparency,
                );
                f.toggle(
                    t!("歌曲通知", "Song notification"),
                    t!("切歌或暂停时展开", "Expand on song changes and pauses"),
                    &mut prefs.island_expand,
                );
                let scale = format!("{:.2}×", prefs.island_scale);
                f.slider(
                    t!("缩放", "Scale"),
                    t!("灵动岛大小", "Island size"),
                    &mut prefs.island_scale,
                    (0.6, 1.6),
                    0.05,
                    &scale,
                );
                let dur = format!("{:.1} s", prefs.island_time);
                f.slider(
                    t!("通知时间", "Notification time"),
                    t!("展开状态的持续时间", "How long notifications stay expanded"),
                    &mut prefs.island_time,
                    (1., 8.),
                    0.1,
                    &dur,
                );
            }
            _ => {
                f.group(
                    9,
                    t!("快捷键", "Hotkeys"),
                    t!(
                        "点击后按键设置，退格键清除，Esc 取消",
                        "Click and press a key · Backspace clears · Esc cancels"
                    ),
                );
                f.desktop_toggle(
                    t!("全局快捷键", "Global shortcuts"),
                    if cfg!(target_os = "macos") {
                        t!(
                            "使用 Cmd、Ctrl 或 Option 组合键，保留 Cmd+F 等应用快捷键",
                            "Use Cmd, Ctrl or Option combinations. App shortcuts stay local."
                        )
                    } else {
                        t!(
                            "仅含 Ctrl 或 Alt 的组合键可在窗口外使用，保留 Ctrl+F",
                            "Ctrl or Alt combinations, except Ctrl+F"
                        )
                    },
                    &mut prefs.desktop_keys,
                );
                let names = if en {
                    [
                        "Play / pause",
                        "Previous",
                        "Next",
                        "Volume up",
                        "Volume down",
                        "Toggle lyrics",
                        "Search",
                        "Show player",
                    ]
                } else {
                    [
                        "播放 / 暂停",
                        "上一首",
                        "下一首",
                        "增大音量",
                        "减小音量",
                        "开关桌面歌词",
                        "搜索歌曲",
                        "显示播放器",
                    ]
                };
                for (i, name) in names.iter().enumerate() {
                    let b = f.row(name, "", 230.);
                    let key = &prefs.hotkeys[i];
                    let binding = self.binding == Some(i);
                    let label = if binding {
                        t!("请按键", "Press a key")
                    } else if key.is_empty() {
                        t!("未绑定", "None")
                    } else {
                        key
                    };
                    if f.c.pill(
                        ("bind", i),
                        center(b.center().x, b.center().y, 228., 36.),
                        label,
                        binding,
                    ) {
                        self.binding = if binding { None } else { Some(i) }
                    }
                }
            }
        }
        if let Some(p) = popup {
            self.prompt(p)
        }
        c.restore(clip);
        if self.setting == 2 || self.setting == 3 {
            let y = b.top() + 31.;
            if c.pill(
                "reset-overlays",
                center(b.right() - 270., y, 200., 38.),
                t!("重置悬浮窗位置", "Reset positions"),
                false,
            ) {
                self.core.prefs.overlay_pos = [None; OVERLAY_COUNT];
                for i in 0..OVERLAY_COUNT {
                    self.overlay.reset(i)
                }
            }
            let lock = self.core.prefs.overlay_locked;
            if c.pill(
                "lock-overlays",
                center(b.right() - 78., y, 151., 38.),
                if lock {
                    t!("解除锁定", "Unlock overlays")
                } else {
                    t!("锁定悬浮窗", "Lock overlays")
                },
                lock,
            ) {
                self.core.prefs.overlay_locked = !lock
            }
        } else if self.setting == 4
            && c.pill(
                "keys-default",
                center(b.right() - 88., b.top() + 31., 175., 38.),
                t!("恢复默认", "Reset hotkeys"),
                false,
            )
        {
            self.core.prefs.hotkeys = Settings::default().hotkeys;
            self.binding = None
        }
    }

    pub(super) fn together(&mut self, c: &mut Canvas, b: Rect) {
        let x = b.left();
        let y = b.top();
        let role = self.core.party.role;
        if c.liquid() {
            let height = if matches!(role, Role::Offline | Role::Connecting) {
                392.
            } else {
                b.height() - 82.
            };
            c.surface(
                r(x - 16., y + 81., 710., height),
                25.,
                Material::Pane,
                C::TRANSPARENT,
            );
        }
        c.left(
            c.t("一起听歌", "Listen Together"),
            x,
            y + 16.,
            30.,
            DISPLAY,
            FG,
        );
        let note = match role {
            Role::Offline => c.t(
                "和使用桌面版的朋友在同一局域网同步听歌",
                "Listen in sync with other desktop users on the same local network",
            ),
            Role::Connecting => c.t("正在连接…", "Connecting..."),
            Role::Host if self.core.party.allow => c.t(
                "你是房主，房间里的人都能切歌和控制播放",
                "You are the host · everyone can control playback",
            ),
            Role::Host => c.t(
                "你是房主，房间里的人会跟着你播放",
                "You are the host · everyone follows your music",
            ),
            Role::Member if self.core.party.allow => c.t(
                "正在跟随房主，你也可以选歌和控制播放",
                "Following the host · you can also control playback",
            ),
            Role::Member => c.t(
                "正在跟随房主，房主关闭了成员控制",
                "Following the host · the host controls playback",
            ),
        };
        c.left(note, x, y + 52., 15.5, MED, SOFT);
        let label = |c: &Canvas, t: &str, cy: f32| c.left(t, x, cy, 14., BOLD, DIM);
        if role == Role::Offline || role == Role::Connecting {
            label(c, c.t("房间昵称", "DISPLAY NAME"), y + 114.);
            c.field(
                "party-name",
                r(x, y + 135., 291., 44.),
                &mut self.core.prefs.party_name,
                c.t("听众", "Guest"),
                false,
                false,
            );
            let name = self.core.prefs.party_name.trim().to_string();
            let name = if name.is_empty() {
                c.t("听众", "Guest")
            } else {
                &name
            };
            label(c, c.t("创建局域网房间", "HOST A LAN ROOM"), y + 226.);
            let addr = self.addresses.get(self.address).copied();
            let text = addr
                .map(|v| v.to_string())
                .unwrap_or_else(|| "127.0.0.1".into());
            let addr_rect = r(x, y + 247., 291., 48.);
            c.surface(addr_rect, 24., Material::Input, PANEL);
            if self.addresses.len() > 1 {
                if c.btn(
                    "ip-prev",
                    square(addr_rect.left() + 25., addr_rect.center().y, 33.),
                    Icon::Left,
                    15.,
                    "",
                )
                .click
                {
                    self.address = (self.address + self.addresses.len() - 1) % self.addresses.len()
                }
                if c.btn(
                    "ip-next",
                    square(addr_rect.right() - 25., addr_rect.center().y, 33.),
                    Icon::Right,
                    15.,
                    "",
                )
                .click
                {
                    self.address = (self.address + 1) % self.addresses.len()
                }
            }
            c.mid(
                &text,
                addr_rect.center().x,
                addr_rect.center().y,
                16.,
                MED,
                FG,
            );
            if c.pill(
                "create-party",
                r(x + 307., y + 247., 193., 48.),
                if role == Role::Offline {
                    c.t("创建房间", "Create a room")
                } else {
                    c.t("取消", "Cancel")
                },
                true,
            ) {
                if role == Role::Connecting {
                    self.core.party.leave()
                } else if self
                    .core
                    .song
                    .as_ref()
                    .is_some_and(|s| s.cloud || s.src == Source::Local)
                {
                    self.core.notice(c.t(
                        "先切换到在线歌曲，再创建房间",
                        "Select a public online song first",
                    ))
                } else if let Some(ip) = addr {
                    self.core.party.create(ip, name)
                }
            }
            if c.btn(
                "ip-refresh",
                square(x + 534., y + 271., 41.),
                Icon::Refresh,
                19.,
                c.t("重新检测", "Refresh"),
            )
            .click
            {
                self.addresses = Party::ips();
                self.address = 0
            }
            if addr.is_some_and(|a| a.is_loopback()) {
                c.left(
                    c.t(
                        "没有检测到局域网地址，当前只支持本机连接",
                        "Only this computer can connect to this address",
                    ),
                    x,
                    y + 318.,
                    14.,
                    MED,
                    SOFT,
                )
            }
            label(
                c,
                c.t("或使用邀请码加入", "OR JOIN WITH AN INVITE"),
                y + 363.,
            );
            let result = c.field(
                "party-code",
                r(x, y + 385., 515., 49.),
                &mut self.invite,
                c.t("粘贴房主发来的邀请码", "Paste the host’s invitation"),
                false,
                false,
            );
            if (c.pill(
                "join-lan",
                r(x + 531., y + 385., 143., 49.),
                c.t("加入", "Join"),
                false,
            ) || result.enter)
                && role == Role::Offline
            {
                self.core.party.join(&self.invite, name)
            }
            if !self.core.party.error.is_empty() {
                c.left(&self.core.party.error, x, y + 474., 16., MED, ACCENT)
            }
        } else {
            let hosting = role == Role::Host;
            label(c, c.t("局域网邀请码", "LAN INVITATION"), y + 106.);
            let code = &self.core.party.code;
            let token = if code.len() > 18 {
                format!("{}••••••{}", &code[..13], &code[code.len() - 6..])
            } else {
                code.to_owned()
            };
            c.left(&token, x, y + 149., 24., BOLD, FG);
            if c.pill(
                "copy-room",
                r(x + 405., y + 126., 188., 44.),
                c.t("复制邀请码", "Copy invite"),
                false,
            ) {
                c.ctx().copy_text(code.clone());
                self.core.notice(c.t(
                    "已复制，请只分享给受邀者",
                    "Copied. Share only with invited members.",
                ))
            }
            label(
                c,
                &format!(
                    "{} · {}",
                    c.t("房间内", "IN THIS ROOM"),
                    self.core.party.members.len()
                ),
                y + 213.,
            );
            let area = r(x, y + 240., 665., (b.height() - 407.).clamp(150., 330.));
            let offset = self.page_scroll.value(
                c,
                "guests",
                area,
                self.core.party.members.len() as f32 * 61.,
            );
            let clip = c.clip(area);
            for (i, v) in self.core.party.members.iter().enumerate() {
                let cy = area.top() + 31. + 61. * i as f32 - offset;
                let icon = square(x + 24., cy, 45.);
                c.surface(
                    icon,
                    23.,
                    if v.host {
                        Material::Primary
                    } else {
                        Material::Button
                    },
                    if v.host { ACCENT } else { FIELD },
                );
                c.mid(
                    &v.name.chars().next().unwrap_or('?').to_string(),
                    icon.center().x,
                    cy,
                    18.,
                    BOLD,
                    FG,
                );
                c.fit(
                    &v.name,
                    r(x + 66., cy - 19., 302., 38.),
                    17.,
                    BOLD,
                    FG,
                    false,
                );
                if v.host {
                    c.left(c.t("房主", "HOST"), x + 370., cy, 14., MED, ACCENT)
                }
                if v.failed {
                    c.right(
                        c.t("无法完整播放此歌曲", "Unable to play this song"),
                        area.right() - 18.,
                        cy,
                        14.,
                        MED,
                        ACCENT,
                    )
                }
            }
            c.restore(clip);
            let cy = area.bottom() + 42.;
            if c.pill(
                "leave-party",
                center(x + 94., cy, 188., 45.),
                if hosting {
                    c.t("关闭房间", "Close room")
                } else {
                    c.t("离开房间", "Leave room")
                },
                false,
            ) {
                self.core.party.leave();
                self.invite.clear()
            }
            if hosting {
                let mut on = self.core.party.allow;
                if c.toggle("allow-guests", center(x + 250., cy, 46., 26.), &mut on) {
                    self.core.party.allow_control(on)
                }
                c.left(
                    c.t("允许成员切歌和控制播放", "Let members control playback"),
                    x + 290.,
                    cy,
                    16.,
                    MED,
                    FG,
                );
            } else if c.pill(
                "rejoin",
                center(x + 307., cy, 170., 45.),
                c.t("重新同步", "Resync"),
                false,
            ) {
                self.core.resync()
            }
        }
        c.left(c.t("每个人使用自己的音乐账号播放，会员和地区权限分别生效。","Each member streams from their own account. Membership and region restrictions apply."),x,b.bottom()-49.,14.5,MED,SOFT);
        c.left(c.t("仅同步公开歌曲和播放状态。本地音乐、私人云盘不参与共享。","Rooms share public track details and playback state. Local and private cloud files stay private."),x,b.bottom()-20.,14.,TEXT,DIM)
    }
}
