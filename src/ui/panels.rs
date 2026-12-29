use super::*;

fn panel(c: &Canvas, b: Rect) {
    if c.liquid() {
        c.surface(b, 23., Material::Flyout, C::TRANSPARENT);
        return;
    }
    c.blur(b.translate(vec2(0., 10.)), 23., 36., black(154));
    c.fill(b, 23., C::from_rgb(36, 36, 40));
    c.stroke(b, 23., 1.15, white(32))
}
fn dim(c: &Canvas) {
    let screen = r(0., 0., c.w, c.h);
    #[cfg(windows)]
    if c.liquid() {
        let max = c.ui.input(|i| i.viewport().maximized.unwrap_or(false));
        c.fill(
            screen,
            if max { 0. } else { liquid::WINDOW_RADIUS },
            alpha(C::from_rgb(3, 10, 27), 117),
        );
        return;
    }
    c.fill(screen, 18., black(144));
}
fn outside(c: &Canvas, b: Rect) -> bool {
    c.enabled && c.ui.input(|i| i.pointer.any_click()) && !b.contains(c.mouse)
}
fn dismiss(c: &Canvas, b: Rect) -> bool {
    c.btn(
        "close-panel",
        square(b.right() - 33., b.top() + 32., 34.),
        Icon::X,
        16.,
        c.t("关闭", "Close"),
    )
    .click
        || outside(c, b)
}
fn section(c: &Canvas, b: Rect, title: &str) {
    c.left(title, b.left() + 24., b.top() + 33., 20., BOLD, FG)
}
fn cell(c: &Canvas, id: impl Hash, b: Rect, title: &str, icon: Icon, accent: bool) -> bool {
    let h = c.hit(id, b);
    if h.hover > 0. {
        c.fill(b, 11., white((19. * h.hover) as u8))
    }
    let col = if accent {
        ACCENT
    } else {
        mix(SOFT, FG, h.hover)
    };
    c.icon(icon, pos2(b.left() + 22., b.center().y), 18.5, col);
    c.fit(
        title,
        r(b.left() + 44., b.top(), b.width() - 54., b.height()),
        16.,
        MED,
        if accent { col } else { FG },
        false,
    );
    h.click
}
const PRESETS: [(&str, &str, [i8; 10]); 11] = [
    ("平直", "Flat", [0; 10]),
    ("低音增强", "Bass Boost", [6, 5, 4, 2, 0, 0, 0, 0, 0, 0]),
    (
        "重低音",
        "Bass Destroyer",
        [12, 12, 10, 7, 3, 0, -2, -4, -4, -5],
    ),
    ("高音增强", "Treble Boost", [0, 0, 0, 0, 0, 0, 2, 4, 5, 6]),
    ("人声", "Vocal", [-2, -1, 0, 2, 4, 4, 3, 1, 0, -1]),
    ("摇滚", "Rock", [4, 3, 1, 0, -1, 0, 2, 3, 4, 4]),
    ("电子", "Electronic", [5, 4, 2, 0, -1, 0, 1, 3, 4, 5]),
    ("古典", "Classical", [0, 0, 0, 0, 0, 0, -2, -3, -3, -4]),
    ("响度", "Loudness", [5, 4, 1, 0, -1, 0, -1, 0, 3, 4]),
    ("V 字形", "V-Shape", [5, 3, 1, -1, -3, -3, -1, 1, 3, 5]),
    ("夜间", "Night", [-3, -2, 0, 2, 3, 3, 2, 0, -2, -4]),
];
impl Desktop {
    pub(super) fn login(&mut self, c: &mut Canvas) {
        let Some(login) = &self.core.login else {
            return;
        };
        let src = login.src;
        dim(c);
        let dual = src == Source::Kugou;
        let width = if dual { 706. } else { 413. };
        let b = center(c.w / 2., c.h / 2., width, if dual { 536. } else { 502. });
        panel(c, b);
        let title = if src == Source::Netease {
            c.t("登录网易云音乐", "Log in to NetEase").into()
        } else {
            format!(
                "{} · {}",
                c.t("登录", "Log in"),
                deck::source_label(src, c.english)
            )
        };
        c.left(&title, b.left() + 27., b.top() + 39., 24., BOLD, FG);
        let close = dismiss(c, b);
        for (i, slot) in login.slots.iter().enumerate() {
            let x = b.center().x + if dual { (i as f32 - 0.5) * 332. } else { 0. };
            let area = square(x, b.top() + 219., 274.);
            c.fill(area, 14., C::WHITE);
            if let Some(qr) = &slot.qr {
                c.image(qr, area.shrink(12.), 0., C::WHITE);
                if matches!(
                    slot.state,
                    LoginState::Scanned | LoginState::Expired | LoginState::Error(_)
                ) {
                    c.fill(area, 14., white(229));
                    let ok = matches!(slot.state, LoginState::Scanned);
                    c.dot(
                        area.center(),
                        28.,
                        if ok { C::from_rgb(32, 171, 114) } else { BG },
                    );
                    c.icon(
                        if ok { Icon::Check } else { Icon::Refresh },
                        area.center(),
                        30.,
                        FG,
                    )
                }
            } else if matches!(slot.state, LoginState::Loading) {
                c.spinner(area.center() - vec2(0., 15.), 30., ACCENT);
                c.mid(
                    c.t("正在获取二维码…", "Getting QR code..."),
                    x,
                    area.center().y + 27.,
                    15.,
                    MED,
                    FAINT,
                )
            } else {
                c.mid(
                    c.t("获取二维码失败", "QR code unavailable"),
                    x,
                    area.center().y,
                    17.,
                    BOLD,
                    BG,
                )
            }
            let hint = match src {
                Source::Netease => c.t(
                    "打开手机网易云音乐 App 扫码",
                    "Scan with the NetEase Cloud Music app",
                ),
                Source::Qq => c.t("使用 QQ 音乐 App 扫码", "Scan with the QQ Music app"),
                _ if i == 0 => c.t("使用酷狗音乐 App 扫码", "Scan with the Kugou Music app"),
                _ => c.t("使用酷狗概念版 App 扫码", "Scan with Kugou Lite"),
            };
            let (sub, color) = match &slot.state {
                LoginState::Loading | LoginState::Waiting => (hint, SOFT),
                LoginState::Scanned => (
                    c.t("已扫码，请在手机上确认登录", "Confirm login on your phone"),
                    C::from_rgb(77, 213, 152),
                ),
                LoginState::Expired => (c.t("二维码已过期", "QR code expired"), ACCENT),
                LoginState::Error(msg) => (msg.as_str(), ACCENT),
            };
            if dual {
                c.mid(
                    if i == 0 {
                        c.t("酷狗音乐", "Kugou Music")
                    } else {
                        c.t("酷狗概念版", "Kugou Lite")
                    },
                    x,
                    b.top() + 391.,
                    18.,
                    BOLD,
                    FG,
                )
            }
            let caption = center(
                x,
                area.bottom() + if dual { 69. } else { 36. },
                if dual { 315. } else { 378. },
                52.,
            );
            c.fit(sub, caption, 15.8, MED, color, true);
            if let LoginState::Error(msg) = &slot.state {
                c.hint(("login-error", i), caption, msg);
            }
        }
        let reload = c.pill(
            "login-refresh",
            center(b.center().x, b.bottom() - 49., 176., 43.),
            c.t("刷新二维码", "Refresh QR"),
            false,
        );
        if close {
            self.core.login = None
        } else if reload {
            self.core.show_login(src)
        }
    }
    pub(super) fn panels(&mut self, c: &mut Canvas) {
        match self.popup.clone() {
            Popup::Closed => {}
            Popup::Sources => self.sources(c),
            Popup::Account => self.account_panel(c),
            Popup::Logout | Popup::ClearQueue => self.confirm(c),
            Popup::NewList(s) => self.make_list(c, s, None),
            Popup::EditList(t) => self.make_list(c, None, Some(t)),
            Popup::DeleteList(t) => self.delete_list(c, t),
            Popup::Menu { song, at, index } => self.song_menu(c, song, at, index),
            Popup::Add(s) => self.add_panel(c, s),
            Popup::Volume => self.volume_panel(c),
            Popup::Quality => self.quality_panel(c),
            Popup::Tune => self.tune_panel(c),
            Popup::Eq => self.eq_panel(c),
            Popup::Devices => self.output_panel(c),
            Popup::CockpitColor => self.cockpit_color(c),
            Popup::Licenses(tab) => self.licenses(c, tab),
        }
    }
    fn cockpit_color(&mut self, c: &mut Canvas) {
        dim(c);
        let b = center(c.w / 2., c.h / 2., 456., 376.);
        panel(c, b);
        section(c, b, c.t("驾驶舱颜色", "Cockpit color"));
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        let left = b.left() + 28.;
        let right = b.right() - 28.;
        let field = c.field(
            "cockpit-rgb",
            r(left + 78., b.top() + 70., 168., 41.),
            &mut self.menu_input,
            "#8EC5FF",
            false,
            false,
        );
        let value = self.menu_input.trim();
        let mut rgb = [0; 3];
        let mut valid =
            hex::decode_to_slice(value.strip_prefix('#').unwrap_or(value), &mut rgb).is_ok();
        if !valid {
            rgb = self.core.prefs.cockpit.color;
            c.left(
                c.t("请输入 6 位色值", "Use 6 hex digits"),
                left + 260.,
                b.top() + 90.,
                14.,
                MED,
                ACCENT,
            );
        }
        let mut change = false;
        for (i, (label, tint)) in [
            ("R", C::from_rgb(255, 102, 123)),
            ("G", C::from_rgb(95, 210, 168)),
            ("B", C::from_rgb(105, 165, 255)),
        ]
        .into_iter()
        .enumerate()
        {
            let y = b.top() + 147. + i as f32 * 42.;
            c.left(label, left, y, 15., BOLD, tint);
            let mut v = rgb[i] as f32 / 255.;
            if c.slider(
                ("cockpit-rgb", i),
                r(left + 38., y - 15., 306., 30.),
                &mut v,
                tint,
            ) {
                rgb[i] = (v * 255.).round() as u8;
                change = true;
            }
            c.right(&rgb[i].to_string(), right, y, 15., MED, FG);
        }
        for (i, color) in [
            [142, 197, 255],
            [132, 117, 255],
            [203, 136, 255],
            [255, 130, 191],
            [255, 136, 103],
            [255, 212, 117],
            [134, 231, 180],
            [111, 223, 238],
            [255, 255, 255],
        ]
        .into_iter()
        .enumerate()
        {
            let dot = pos2(
                left + 15. + i as f32 * (b.width() - 86.) / 8.,
                b.top() + 278.,
            );
            let hit = c.hit(
                ("cockpit-preset", i),
                Rect::from_center_size(dot, vec2(40., 40.)),
            );
            c.dot(
                dot,
                12. + hit.hover * 2.,
                C::from_rgb(color[0], color[1], color[2]),
            );
            if color == rgb && valid {
                c.ring(dot, 16., 1.5, FG);
            }
            if hit.click {
                rgb = color;
                change = true;
            }
        }
        if change {
            self.menu_input = format!("#{}", hex::encode_upper(rgb));
            valid = true;
        }
        let sample = r(left, b.top() + 66., 55., 49.);
        c.fill(sample, 13., C::from_rgb(rgb[0], rgb[1], rgb[2]));
        c.stroke(sample, 13., 1., white(105));
        if c.pill(
            "cockpit-cancel",
            r(left, b.bottom() - 62., 116., 38.),
            c.t("取消", "Cancel"),
            false,
        ) {
            self.popup = Popup::Closed;
        }
        if (c.pill(
            "cockpit-apply",
            r(right - 168., b.bottom() - 62., 168., 38.),
            c.t("应用颜色", "Apply color"),
            valid,
        ) || field.enter)
            && valid
        {
            self.core.prefs.cockpit.color = rgb;
            self.core.prefs.cockpit.colors = 1;
            self.popup = Popup::Closed;
        }
    }
    fn licenses(&mut self, c: &mut Canvas, tab: usize) {
        use std::sync::LazyLock;
        static DOCUMENTS: LazyLock<[Vec<&'static str>; 3]> = LazyLock::new(|| {
            [
                include_str!("../../LICENSE"),
                #[cfg(not(target_os = "linux"))]
                include_str!("../../assets/fonts/Inter-LICENSE.txt"),
                #[cfg(target_os = "linux")]
                concat!(
                    include_str!("../../assets/fonts/AuralisHan-LICENSE.txt"),
                    "\n\n",
                    include_str!("../../assets/fonts/Inter-LICENSE.txt"),
                ),
                include_str!("../../THIRD-PARTY.txt"),
            ]
            .map(|s| s.lines().collect())
        });
        dim(c);
        let b = center(c.w / 2., c.h / 2., 920., 680.);
        panel(c, b);
        section(c, b, c.t("开源许可", "Licenses"));
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        for (i, label) in [
            concat!(env!("CARGO_PKG_NAME"), " · GPL-3.0"),
            #[cfg(not(target_os = "linux"))]
            "Inter · OFL 1.1",
            #[cfg(target_os = "linux")]
            c.t("字体 · OFL 1.1", "Fonts · OFL 1.1"),
            c.t("第三方组件", "Third-party software"),
        ]
        .into_iter()
        .enumerate()
        {
            if c.pill(
                ("license", i),
                r(b.left() + 24. + i as f32 * 248., b.top() + 70., 237., 36.),
                label,
                i == tab,
            ) {
                self.prompt(Popup::Licenses(i));
            }
        }
        let inner = r(
            b.left() + 24.,
            b.top() + 126.,
            b.width() - 48.,
            b.height() - 148.,
        );
        c.surface(inner, 12., Material::Inset, BG);
        let lines = &DOCUMENTS[tab];
        let font = c.font(15., TEXT);
        let rect = c.rect(inner.shrink(15.));
        let height = 19. * c.s;
        c.ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(rect);
                ScrollArea::both()
                    .id_salt(("license-scroll", tab))
                    .auto_shrink([false, false])
                    .show_rows(ui, height, lines.len(), |ui, rows| {
                        for &line in &lines[rows] {
                            ui.add(
                                Label::new(
                                    RichText::new(if line.is_empty() { " " } else { line })
                                        .line_height(Some(height))
                                        .font(font.clone())
                                        .color(FG),
                                )
                                .extend()
                                .selectable(true),
                            );
                        }
                    });
            },
        );
    }
    fn sources(&mut self, c: &Canvas) {
        let b = r(c.w - 408., 78., 232., 201.);
        panel(c, b);
        c.left(
            c.t("音乐来源", "Music source"),
            b.left() + 20.,
            b.top() + 26.,
            15.,
            BOLD,
            SOFT,
        );
        for (i, src) in Source::ONLINE.into_iter().enumerate() {
            let row = r(
                b.left() + 9.,
                b.top() + 50. + i as f32 * 47.,
                b.width() - 18.,
                43.,
            );
            let selected = self.core.src() == src;
            let h = c.hit(("source", i), row);
            if selected && c.liquid() {
                c.surface(row, 12., Material::Selected, C::TRANSPARENT);
            } else if selected || h.hover > 0. {
                c.fill(
                    row,
                    12.,
                    white(if selected { 22 } else { (h.hover * 16.) as u8 }),
                )
            }
            let name = deck::source_label(src, c.english);
            let color = [
                C::from_rgb(233, 64, 65),
                C::from_rgb(48, 195, 129),
                C::from_rgb(38, 141, 248),
            ][i];
            let icon = pos2(row.left() + 23., row.center().y);
            let avatar = self
                .core
                .account(src)
                .map(|a| a.avatar.clone())
                .and_then(|u| self.core.art.get(&u, src));
            if let Some(img) = avatar {
                c.image(&img.tex, square(icon.x, icon.y, 28.), 14., C::WHITE)
            } else {
                c.dot(icon, 13., color);
                c.icon(Icon::Note, icon, 16., C::WHITE)
            }
            c.left(name, row.left() + 49., row.center().y, 16., MED, FG);
            if selected {
                c.icon(
                    Icon::Check,
                    pos2(row.right() - 19., row.center().y),
                    17.,
                    ACCENT,
                )
            }
            if h.click {
                if selected {
                    self.popup = Popup::Closed
                } else {
                    self.source(src)
                }
            }
        }
        if outside(c, b) {
            self.popup = Popup::Closed
        }
    }
    fn account_panel(&mut self, c: &Canvas) {
        let s = self.core.src();
        let Some(account) = self.core.account(s) else {
            self.popup = Popup::Closed;
            return;
        };
        let name = account.name.clone();
        let avatar = account.avatar.clone();
        let lite = account.lite;
        let b = r(c.w - 461., 78., 283., 213.);
        panel(c, b);
        let icon = r(b.left() + 21., b.top() + 22., 52., 52.);
        let img = self.core.art.get(&avatar, s);
        c.image(
            &img.as_ref().unwrap_or(&self.core.art.logo).tex,
            icon,
            26.,
            C::WHITE,
        );
        c.fit(
            if name.is_empty() {
                c.t("已登录", "Logged in")
            } else {
                &name
            },
            r(icon.right() + 14., icon.top(), b.width() - 99., 26.),
            18.,
            BOLD,
            FG,
            false,
        );
        let label = if lite {
            c.t("酷狗概念版", "Kugou Lite")
        } else {
            deck::source_label(s, c.english)
        };
        c.left(
            label,
            icon.right() + 14.,
            icon.bottom() - 12.,
            14.,
            MED,
            SOFT,
        );
        c.line(
            pos2(b.left() + 19., b.top() + 91.),
            pos2(b.right() - 19., b.top() + 91.),
            1.,
            white(20),
        );
        if cell(
            c,
            "re-login",
            r(b.left() + 12., b.top() + 101., b.width() - 24., 43.),
            c.t("切换账号", "Switch account"),
            Icon::Swap,
            false,
        ) {
            self.popup = Popup::Closed;
            self.core.show_login(s)
        }
        if cell(
            c,
            "logout",
            r(b.left() + 12., b.top() + 148., b.width() - 24., 43.),
            c.t("退出登录", "Log out"),
            Icon::Switch,
            true,
        ) {
            self.prompt(Popup::Logout)
        }
        if outside(c, b) {
            self.popup = Popup::Closed
        }
    }
    fn confirm(&mut self, c: &Canvas) {
        let logout = matches!(self.popup, Popup::Logout);
        dim(c);
        let b = center(c.w / 2., c.h / 2., 442., 205.);
        panel(c, b);
        section(
            c,
            b,
            if logout {
                c.t("退出登录", "Log out")
            } else {
                c.t("清空播放队列", "Clear queue")
            },
        );
        let text = if logout {
            c.t(
                "移除此音源在桌面版保存的登录信息？",
                concat!("Remove this account from ", env!("CARGO_PKG_NAME"), "?"),
            )
        } else {
            c.t(
                "停止播放并清空当前队列？",
                "Stop playback and clear the queue?",
            )
        };
        c.wrap(
            text,
            r(b.left() + 24., b.top() + 72., b.width() - 48., 60.),
            17.,
            SOFT,
        );
        if dismiss(c, b)
            || c.pill(
                "confirm-cancel",
                center(b.right() - 207., b.bottom() - 44., 104., 41.),
                c.t("取消", "Cancel"),
                false,
            )
        {
            self.popup = Popup::Closed
        }
        if c.pill(
            "confirm-yes",
            center(b.right() - 85., b.bottom() - 44., 119., 41.),
            if logout {
                c.t("退出登录", "Log out")
            } else {
                c.t("清空", "Clear")
            },
            true,
        ) {
            self.popup = Popup::Closed;
            if logout {
                self.core.sign_out(self.core.src());
                self.selected = None;
                self.rail = 3;
                self.go(Page::Home)
            } else {
                self.core.clear_queue()
            }
        }
    }
    fn delete_list(&mut self, c: &Canvas, card: Card) {
        dim(c);
        let b = center(c.w / 2., c.h / 2., 477., 236.);
        panel(c, b);
        section(c, b, c.t("删除本地歌单？", "Delete local playlist?"));
        c.fit(
            &card.name,
            r(b.left() + 24., b.top() + 65., b.width() - 48., 34.),
            18.,
            BOLD,
            FG,
            false,
        );
        c.fit(
            c.t(
                "这只会移除歌单，原始音频文件会保留。",
                "All original audio files will be kept.",
            ),
            r(b.left() + 24., b.top() + 103., b.width() - 48., 40.),
            16.,
            MED,
            SOFT,
            false,
        );
        if dismiss(c, b)
            || c.pill(
                "del-list-cancel",
                center(b.right() - 210., b.bottom() - 47., 105., 41.),
                c.t("取消", "Cancel"),
                false,
            )
        {
            self.popup = Popup::Closed
        }
        if c.pill(
            "del-list-ok",
            center(b.right() - 86., b.bottom() - 47., 123., 41.),
            c.t("删除", "Delete"),
            true,
        ) {
            self.core.delete_list(&card);
            self.popup = Popup::Closed;
            self.selected = None;
            self.page_scroll.reset()
        }
    }
    fn make_list(&mut self, c: &mut Canvas, song: Option<Song>, edit: Option<Card>) {
        dim(c);
        let b = center(c.w / 2., c.h / 2., 460., 222.);
        panel(c, b);
        section(
            c,
            b,
            if edit.is_some() {
                c.t("管理歌单", "Edit playlist")
            } else {
                c.t("新建本地歌单", "New local playlist")
            },
        );
        let input = r(b.left() + 23., b.top() + 76., b.width() - 46., 46.);
        if !c.liquid() {
            c.fill(input, 23., FIELD);
        }
        let result = c.field(
            "list-name",
            input,
            &mut self.menu_input,
            c.t("歌单名称", "Playlist name"),
            false,
            false,
        );
        if dismiss(c, b) {
            self.popup = Popup::Closed
        }
        if let Some(card) = edit {
            if c.pill(
                "del-list",
                center(b.left() + 98., b.bottom() - 48., 148., 41.),
                c.t("删除歌单", "Delete playlist"),
                false,
            ) {
                self.prompt(Popup::DeleteList(card));
                return;
            }
            if result.enter
                || c.pill(
                    "edit-list-ok",
                    center(b.right() - 93., b.bottom() - 48., 134., 41.),
                    c.t("保存", "Save"),
                    true,
                )
            {
                if let Some(card) = self.core.rename_list(&card, &self.menu_input) {
                    self.selected = Some(card);
                    self.rail_filter.clear();
                    self.popup = Popup::Closed;
                }
            }
        } else if result.enter
            || c.pill(
                "new-list-ok",
                center(b.right() - 93., b.bottom() - 48., 134., 41.),
                c.t("创建", "Create"),
                true,
            )
        {
            if let Some(card) = self.core.create_list(&self.menu_input) {
                if let Some(s) = song {
                    self.core.add(s, card)
                } else {
                    self.rail = 3;
                    self.rail_filter.clear();
                    self.selected = Some(card);
                    self.page_scroll.reset();
                    self.rail_scroll.goal = f32::MAX;
                }
                self.popup = Popup::Closed;
            }
        }
    }

    fn song_menu(&mut self, c: &Canvas, song: Song, at: Pos2, index: Option<usize>) {
        let mut items = vec![(0, c.t("播放", "Play"), Icon::Play)];
        if !self.core.party.member() && !self.core.external {
            items.push((1, c.t("下一首播放", "Play next"), Icon::Next));
            if index.is_none() {
                items.push((2, c.t("添加到播放队列", "Add to play queue"), Icon::Queue))
            }
        }
        if song.album_card().is_some() {
            items.push((3, c.t("查看专辑", "Go to album"), Icon::Music))
        }
        if song.src != Source::Local && !song.artists.is_empty() {
            items.push((4, c.t("查看歌手", "Go to artist"), Icon::Account))
        }
        if !song.cloud {
            items.push((5, c.t("添加到歌单", "Add to playlist"), Icon::Add))
        }
        if share_url(&song).is_some() {
            items.push((6, c.t("复制链接", "Copy link"), Icon::Copy))
        }
        if song.src != Source::Qq && !song.cloud {
            items.push((
                7,
                if self.core.liked(&song) {
                    c.t("取消喜欢", "Unlike")
                } else {
                    c.t("喜欢", "Like")
                },
                Icon::Heart,
            ))
        }
        let local_list = self.page == Page::Lists
            && self
                .selected
                .as_ref()
                .is_some_and(|v| v.src == Source::Local);
        if index.is_some() && !self.core.party.member() || local_list {
            items.push((8, c.t("从列表移除", "Remove from list"), Icon::Minus))
        }
        let height = items.len() as f32 * 43. + 66.;
        let width = 246.;
        let b = r(
            at.x.clamp(15., c.w - 15. - width),
            at.y.clamp(16., c.h - 16. - height),
            width,
            height,
        );
        panel(c, b);
        c.fit(
            &song.title,
            r(b.left() + 19., b.top() + 9., b.width() - 38., 34.),
            15.,
            BOLD,
            SOFT,
            false,
        );
        c.line(
            pos2(b.left() + 16., b.top() + 49.),
            pos2(b.right() - 16., b.top() + 49.),
            1.,
            white(15),
        );
        for (i, (id, t, icon)) in items.into_iter().enumerate() {
            let row = r(
                b.left() + 9.,
                b.top() + 55. + i as f32 * 43.,
                b.width() - 18.,
                41.,
            );
            if cell(c, ("track-menu", i), row, t, icon, id == 8) {
                self.popup = Popup::Closed;
                match id {
                    0 => {
                        if let Some(index) = index {
                            self.core.queue_at(index)
                        } else {
                            self.core.play(vec![song.clone()], 0, false)
                        }
                    }
                    1 | 2 => self.core.enqueue(song.clone(), id == 1),
                    3 => {
                        if let Some(card) = song.album_card() {
                            self.go(Page::Tracks(card))
                        }
                    }
                    4 => {
                        if let Some(a) = song.artist_ref(0) {
                            self.go(Page::Artist(a))
                        }
                    }
                    5 => self.prompt(Popup::Add(song.clone())),
                    6 => {
                        if let Some(url) = share_url(&song) {
                            c.ctx().copy_text(url);
                            self.core.notice(c.t("已复制歌曲链接", "Link copied"))
                        }
                    }
                    7 => self.like(&song),
                    _ => {
                        if let Some(i) = index {
                            self.core.remove_queue(i)
                        } else if let Some(col) = &self.selected {
                            self.core.remove_local(col, &song)
                        }
                    }
                }
                return;
            }
            if id == 5 {
                c.icon(
                    Icon::Right,
                    pos2(row.right() - 15., row.center().y),
                    13.,
                    DIM,
                )
            }
        }
        if outside(c, b) {
            self.popup = Popup::Closed
        }
    }
    fn add_panel(&mut self, c: &mut Canvas, song: Song) {
        let b = center(c.w / 2., c.h / 2., 463., 493.);
        dim(c);
        panel(c, b);
        section(c, b, c.t("添加到歌单", "Add to playlist"));
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        let cover = r(b.left() + 24., b.top() + 66., 61., 61.);
        let art = self.art(&song);
        c.album(art.as_ref(), cover, 12.);
        c.fit(
            &song.title,
            r(cover.right() + 15., cover.top() + 3., b.width() - 118., 29.),
            18.,
            BOLD,
            FG,
            false,
        );
        c.fit(
            &song.artist(),
            r(
                cover.right() + 15.,
                cover.bottom() - 28.,
                b.width() - 118.,
                25.,
            ),
            15.,
            MED,
            SOFT,
            false,
        );
        if cell(
            c,
            "create-local-list",
            r(b.left() + 14., b.top() + 143., b.width() - 28., 42.),
            c.t("新建本地歌单", "New local playlist"),
            Icon::Plus,
            true,
        ) {
            self.prompt(Popup::NewList(Some(song)));
            return;
        }
        let logged = self.core.account(song.src).is_some();
        let mut rows: Vec<_> = self
            .core
            .local_cards()
            .into_iter()
            .filter(|v| v.kind == Kind::List)
            .collect();
        let mut note = String::new();
        if song.src != Source::Local && !song.cloud {
            if logged {
                match self.core.state(&Query::Library(song.src)) {
                    PageState::Ready(d) => {
                        if let PageData::Cards(cards) = d.as_ref() {
                            rows.extend(
                                cards
                                    .iter()
                                    .filter(|c| c.owned && c.kind == Kind::List)
                                    .cloned(),
                            )
                        }
                    }
                    PageState::Error(e) => note = e,
                    _ => note = c.t("正在载入歌单…", "Loading playlists...").into(),
                }
            } else {
                let label = format!(
                    "{} · {}",
                    c.t("登录", "Log in"),
                    deck::source_label(song.src, c.english)
                );
                if c.pill(
                    "login-for-list",
                    center(b.right() - 116., b.top() + 164., 183., 36.),
                    &label,
                    false,
                ) {
                    self.popup = Popup::Closed;
                    self.core.show_login(song.src);
                    return;
                }
            }
        }
        let list = r(
            b.left() + 15.,
            b.top() + 194.,
            b.width() - 30.,
            b.height() - 214.,
        );
        let offset = self
            .modal_scroll
            .value(c, "add-to", list, rows.len() as f32 * 54. + 42.);
        let clip = c.clip(list);
        for (i, t) in rows.iter().enumerate().skip((offset / 54.) as usize) {
            let row = r(
                list.left(),
                list.top() + i as f32 * 54. - offset,
                list.width() - 10.,
                51.,
            );
            if row.top() >= list.bottom() {
                break;
            }
            let h = c.hit(("add-target", i), row);
            c.fill(row, 13., white((17. * h.hover) as u8));
            let a = self.core.art.get(&t.cover, t.src);
            c.album(
                a.as_ref(),
                square(row.left() + 28., row.center().y, 37.),
                8.,
            );
            c.fit(
                &t.name,
                r(
                    row.left() + 57.,
                    row.top(),
                    row.width() - 158.,
                    row.height(),
                ),
                16.,
                MED,
                FG,
                false,
            );
            c.right(
                deck::source_label(t.src, c.english),
                row.right() - 14.,
                row.center().y,
                14.,
                MED,
                SOFT,
            );
            if h.click {
                self.core.add(song.clone(), t.clone());
                self.popup = Popup::Closed
            }
        }
        if rows.is_empty() && note.is_empty() {
            note = c
                .t("暂无可添加的歌单", "No playlists of your own yet")
                .into()
        }
        c.fit(
            &note,
            r(
                list.left(),
                list.top() + rows.len() as f32 * 54. - offset,
                list.width(),
                42.,
            ),
            15.,
            MED,
            DIM,
            true,
        );
        c.restore(clip)
    }
    fn volume_panel(&mut self, c: &Canvas) {
        let b = r(c.w - 354., c.h - 245., 302., 118.);
        panel(c, b);
        let vol = self.core.prefs.volume;
        section(c, b, c.t("音量", "Volume"));
        c.right(
            &format!("{}%", (vol * 100.).round()),
            b.right() - 23.,
            b.top() + 33.,
            16.,
            BOLD,
            SOFT,
        );
        if c.btn(
            "mute",
            square(b.left() + 35., b.top() + 80., 36.),
            if vol == 0. { Icon::Mute } else { Icon::Volume },
            21.,
            c.t("静音", "Mute"),
        )
        .click
        {
            if vol > 0. {
                self.muted = vol;
                self.core.prefs.volume = 0.
            } else {
                self.core.prefs.volume = self.muted.max(0.05)
            }
        }
        c.slider(
            "bar-vol",
            r(b.left() + 65., b.top() + 64., b.width() - 91., 31.),
            &mut self.core.prefs.volume,
            ACCENT,
        );
        let scroll = c.scroll(b);
        if scroll != 0. {
            self.volume(scroll * 0.0015)
        }
        if outside(c, b) {
            self.popup = Popup::Closed
        }
    }
    fn quality_panel(&mut self, c: &Canvas) {
        let b = r(c.w - 569., c.h - 428., 424., 301.);
        panel(c, b);
        let online = self
            .core
            .song
            .as_ref()
            .is_some_and(|s| s.src != Source::Local && !s.cloud)
            && !self.core.external;
        section(
            c,
            b,
            if online {
                c.t("当前歌曲音质", "Current song quality")
            } else {
                c.t("默认音质", "Default quality")
            },
        );
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        let selected = if online {
            self.core.quality_level()
        } else {
            self.core.prefs.quality
        };
        for (row, i) in [2, 1, 0].into_iter().enumerate() {
            let item = r(
                b.left() + 12.,
                b.top() + 66. + row as f32 * 72.,
                b.width() - 24.,
                67.,
            );
            let h = c.hit(("quality", i), item);
            let on = i == selected;
            if on {
                c.surface(item, 13., Material::Selected, alpha(ACCENT, 26));
            } else {
                c.fill(item, 13., white((18. * h.hover) as u8));
            }
            let tag = square(item.left() + 34., item.center().y, 39.);
            c.surface(
                tag,
                11.,
                if on {
                    Material::Primary
                } else {
                    Material::Button
                },
                if on { ACCENT } else { white(24) },
            );
            c.mid(
                ["SD", "HQ", "SQ"][i],
                tag.center().x,
                tag.center().y,
                14.,
                BOLD,
                FG,
            );
            let name = [
                c.t("标准", "Standard"),
                c.t("极高", "High"),
                c.t("无损", "Lossless"),
            ][i];
            let text = [
                c.t("128 kbps，节省流量", "128 kbps, less data"),
                c.t("最高 320 kbps", "Up to 320 kbps"),
                c.t("FLAC，可能需要会员", "FLAC, membership may be required"),
            ][i];
            c.left(name, item.left() + 70., item.top() + 21., 17., BOLD, FG);
            c.left(text, item.left() + 70., item.top() + 46., 14., TEXT, SOFT);
            if on {
                c.icon(
                    Icon::Check,
                    pos2(item.right() - 24., item.center().y),
                    19.,
                    ACCENT,
                )
            }
            if h.click {
                if online && (!on || self.core.preview) {
                    self.core.quality_override = Some(i);
                    self.core.reload_audio()
                } else if !online {
                    self.core.prefs.quality = i
                }
                self.popup = Popup::Closed
            }
        }
    }
    fn remember(&mut self, c: &Canvas, b: Rect) {
        c.line(
            pos2(b.left() + 23., b.bottom() - 81.),
            pos2(b.right() - 23., b.bottom() - 81.),
            1.,
            white(21),
        );
        let can = self.core.song.is_some() && !self.core.external;
        c.left(
            c.t("为这首歌记住", "Remember for this song"),
            b.left() + 25.,
            b.bottom() - 52.,
            16.,
            BOLD,
            if can { FG } else { DIM },
        );
        c.fit(
            c.t(
                "下次播放时沿用本次的均衡器、速度和音调",
                "Use this EQ, speed and pitch next time",
            ),
            r(b.left() + 25., b.bottom() - 41., b.width() - 110., 26.),
            13.,
            MED,
            DIM,
            false,
        );
        let mut remembered = self.core.prefs.saved_tunes.contains_key(&self.core.key());
        let toggle = center(b.right() - 48., b.bottom() - 43., 44., 25.);
        if can {
            if c.toggle("remember", toggle, &mut remembered) {
                self.core.remember_tune(remembered)
            }
        } else {
            c.surface(toggle, 13., Material::Inset, white(14));
            c.dot(toggle.left_center() + vec2(13., 0.), 9., DIM)
        }
    }
    fn tune_panel(&mut self, c: &Canvas) {
        let b = r(c.w - 494., c.h - 507., 380., 380.);
        panel(c, b);
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        let mut t = self.core.tune().clone();
        let locked = self.core.party.active();
        section(c, b, c.t("变速变调", "Sound tuning"));
        let left = b.left() + 24.;
        let right = b.right() - 24.;
        if c.pill(
            "reset-tune",
            center(right - 73., b.top() + 32., 80., 31.),
            c.t("重置", "Reset"),
            false,
        ) {
            t.speed = 1.;
            t.pitch = 0.;
            t.linked = false
        }
        let speed = if locked { 1. } else { t.speed };
        for i in 0..2 {
            let y = b.top() + 93. + i as f32 * 83.;
            c.left(
                if i == 0 {
                    c.t("速度", "Speed")
                } else {
                    c.t("音调", "Pitch")
                },
                left,
                y,
                16.,
                MED,
                SOFT,
            );
            let pitch = if t.linked {
                12. * speed.log2()
            } else {
                t.pitch
            };
            let label = if i == 0 {
                if locked {
                    c.t("一起听歌固定 1×", "Fixed at 1× in room").into()
                } else {
                    format!("{speed:.2}×")
                }
            } else {
                format!(
                    "{pitch:+.1} {}{}",
                    c.t("半音", "st"),
                    if t.linked {
                        c.t(" · 自动", " · auto")
                    } else {
                        ""
                    }
                )
            };
            c.right(&label, right, y, 15., BOLD, FG);
            let lane = r(left + 6., y + 22., b.width() - 60., 26.);
            let mut frac = if i == 0 {
                (speed - 0.5) / 1.5
            } else {
                (pitch + 12.) / 24.
            };
            if if i == 0 { locked } else { t.linked } {
                c.fill(
                    center(lane.center().x, lane.center().y, lane.width(), 4.),
                    2.,
                    white(24),
                );
                c.dot(
                    pos2(lane.left() + lane.width() * frac, lane.center().y),
                    6.,
                    DIM,
                );
            } else if c.slider(("speed", i), lane, &mut frac, ACCENT) {
                if i == 0 {
                    t.speed = ((0.5 + 1.5 * frac) * 20.).round() / 20.
                } else {
                    t.pitch = (frac * 24. - 12.).round()
                }
            }
        }
        c.left(
            c.t("音调跟随速度", "Pitch follows speed"),
            left,
            b.top() + 258.,
            16.,
            BOLD,
            FG,
        );
        c.toggle(
            "linked",
            center(right - 22., b.top() + 259., 44., 25.),
            &mut t.linked,
        );
        if &t != self.core.tune() {
            self.core.set_tune(t)
        }
        self.remember(c, b)
    }

    fn eq_panel(&mut self, c: &Canvas) {
        let height = if c.english { 579. } else { 545. };
        let b = r(c.w - 674., c.h - height - 127., 606., height);
        panel(c, b);
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        let mut t = self.core.tune().clone();
        section(c, b, c.t("均衡器", "Equalizer"));
        c.toggle(
            "eq-enable",
            center(b.left() + 175., b.top() + 34., 45., 26.),
            &mut t.eq_on,
        );
        if c.pill(
            "eq-reset",
            center(b.right() - 97., b.top() + 33., 80., 33.),
            c.t("重置", "Reset"),
            false,
        ) {
            t.eq = [0.; 10]
        }
        let on = t.eq_on;
        let up = b.top() + 105.;
        let mid = up + 86.;
        let lower = up + 172.;
        for i in 0..11 {
            let x = b.left() + 39. + i as f32 * 52.4;
            let span = r(x - 18., up - 9., 36., 190.);
            if i < 10 {
                let h = c.drag(("eq", i), span);
                if h.down || h.stopped || h.click {
                    t.eq[i] = (((mid - c.mouse.y) / 86. * 24.).round() * 0.5).clamp(-12., 12.);
                    t.eq_on = true
                }
                if h.dbl || h.right {
                    t.eq[i] = 0.
                }
                let wheel = c.scroll(span);
                if wheel.abs() > 0.3 {
                    t.eq[i] = (t.eq[i] + 0.5 * wheel.signum()).clamp(-12., 12.);
                    t.eq_on = true
                }
            }
            let val = if i < 10 {
                t.eq[i]
            } else {
                audio::preamp_db(t.eq)
            };
            let y = mid - val.clamp(-12., 12.) / 12. * 86.;
            c.fill(center(x, mid, 4., 172.), 2., white(24));
            c.line(pos2(x - 9., mid), pos2(x + 9., mid), 1.25, white(43));
            c.fill(
                r(x - 2., mid.min(y), 4., (mid - y).abs()),
                2.,
                if on && i < 10 { ACCENT } else { DIM },
            );
            c.dot(
                pos2(x, y),
                if i == 10 { 5. } else { 7. },
                if on && i < 10 { FG } else { DIM },
            );
            let tag = if val == 0. {
                "0".to_string()
            } else if val.fract() == 0. {
                format!("{val:+.0}")
            } else {
                format!("{val:+.1}")
            };
            c.mid(
                &tag,
                x,
                up - 25.,
                13.5,
                BOLD,
                if on && val.abs() > 0.01 { ACCENT } else { SOFT },
            );
            c.mid(
                if i == 10 {
                    c.t("前级", "Preamp")
                } else {
                    audio::LABELS[i]
                },
                x,
                lower + 24.,
                13.5,
                MED,
                SOFT,
            );
        }
        c.left(
            c.t("预设", "Presets"),
            b.left() + 24.,
            b.top() + 341.,
            15.,
            BOLD,
            SOFT,
        );
        let mut x = b.left() + 23.;
        let mut y = b.top() + 368.;
        for (index, (zh, en, gain)) in PRESETS.iter().enumerate() {
            let label = c.t(zh, en);
            let w = c.width(label, 15., BOLD) + 29.;
            if x + w > b.right() - 20. {
                x = b.left() + 23.;
                y += 41.
            }
            let vals = gain.map(|v| v as f32);
            if c.pill(("preset", index), r(x, y, w, 34.), label, t.eq == vals) {
                t.eq = vals;
                t.eq_on = true
            }
            x += w + 8.;
        }
        if &t != self.core.tune() {
            self.core.set_tune(t)
        }
        self.remember(c, b)
    }
    fn output_panel(&mut self, c: &mut Canvas) {
        dim(c);
        let count = self.core.devices.len() + 1;
        let b = center(
            c.w / 2.,
            c.h / 2.,
            551.,
            (count as f32 * 57. + 96.).min(590.),
        );
        panel(c, b);
        section(c, b, c.t("音频输出设备", "Output device"));
        if dismiss(c, b) {
            self.popup = Popup::Closed;
            return;
        }
        if c.btn(
            "refresh-devices",
            square(b.right() - 88., b.top() + 33., 33.),
            Icon::Refresh,
            18.,
            c.t("重新检测", "Refresh"),
        )
        .click
        {
            self.core.read_devices()
        }
        let area = b.shrink2(vec2(14., 0.));
        let area = r(
            area.left(),
            area.top() + 73.,
            area.width(),
            area.height() - 90.,
        );
        let scroll = self
            .modal_scroll
            .value(c, "devices", area, count as f32 * 57.);
        let clip = c.clip(area);
        for i in 0..count {
            let dev = if i == 0 {
                ""
            } else {
                &self.core.devices[i - 1]
            };
            let on = dev == self.core.prefs.device_name;
            let label = if i == 0 {
                c.t("跟随系统默认设备", "System default")
            } else {
                dev
            };
            let row = r(
                area.left(),
                area.top() + i as f32 * 57. - scroll,
                area.width() - 8.,
                54.,
            );
            if !row.intersects(area) {
                continue;
            }
            let h = c.hit(("device", i), row);
            if on {
                c.surface(row, 15., Material::Selected, white(22));
            } else {
                c.fill(row, 15., white((h.hover * 14.) as u8));
            }
            c.fit(
                label,
                r(row.left() + 17., row.top(), row.width() - 60., row.height()),
                16.,
                MED,
                FG,
                false,
            );
            if on {
                c.icon(
                    Icon::Check,
                    pos2(row.right() - 24., row.center().y),
                    19.,
                    ACCENT,
                )
            }
            if h.click {
                self.core.select_output(dev.to_owned());
                self.popup = Popup::Closed;
                break;
            }
        }
        c.restore(clip)
    }
}
