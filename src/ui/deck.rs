use super::*;
use crate::model::Order;
use chrono::Timelike;

pub(super) fn source_label(src: Source, en: bool) -> &'static str {
    if !en {
        return src.label();
    }
    match src {
        Source::Netease => "NetEase",
        Source::Qq => "QQ Music",
        Source::Kugou => "Kugou",
        Source::Local => "Local",
    }
}
pub(super) fn quality_label(i: usize, en: bool) -> &'static str {
    if en {
        ["Std", "High", "FLAC"][i.min(2)]
    } else {
        ["标准", "极高", "无损"][i.min(2)]
    }
}
impl Desktop {
    pub(super) fn resize(&self, c: &Canvas) {
        if !c.enabled {
            return;
        }
        use ResizeDirection::*;
        let (x, y) = (c.mouse.x, c.mouse.y);
        if x < 0. || x > c.w || y < 0. || y > c.h {
            return;
        }
        let margin = (6. / c.s).max(5.);
        let dir = match (x < margin, x > c.w - margin, y < margin, y > c.h - margin) {
            (true, _, true, _) => NorthWest,
            (_, true, true, _) => NorthEast,
            (_, true, _, true) => SouthEast,
            (true, _, _, true) => SouthWest,
            (true, _, _, _) => West,
            (_, true, _, _) => East,
            (_, _, true, _) => North,
            (_, _, _, true) => South,
            _ => return,
        };
        let icon = match dir {
            NorthWest | SouthEast => CursorIcon::ResizeNwSe,
            NorthEast | SouthWest => CursorIcon::ResizeNeSw,
            North | South => CursorIcon::ResizeVertical,
            _ => CursorIcon::ResizeHorizontal,
        };
        c.ctx().set_cursor_icon(icon);
        if c.ui.input(|i| i.pointer.primary_pressed()) {
            c.ctx().send_viewport_cmd(Cmd::BeginResize(dir))
        }
    }
    fn drag_area(&self, c: &Canvas, b: Rect, id: &str) {
        if b.width() < 1. || !c.enabled {
            return;
        }
        let resp =
            c.ui.interact(c.rect(b), Id::new(id), Sense::click_and_drag());
        if resp.double_clicked() {
            c.ctx().send_viewport_cmd(Cmd::Maximized(
                !c.ui.input(|i| i.viewport().maximized.unwrap_or(false)),
            ))
        } else if resp.drag_started() {
            c.ctx().send_viewport_cmd(Cmd::StartDrag)
        }
    }
    fn system_buttons(&self, c: &Canvas) {
        let max = c.ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let x = c.w - 93.;
        for (i, (icon, cmd)) in [
            (Icon::Minus, Cmd::Minimized(true)),
            (
                if max { Icon::Restore } else { Icon::Maximize },
                Cmd::Maximized(!max),
            ),
            (Icon::X, Cmd::Close),
        ]
        .into_iter()
        .enumerate()
        {
            let b = square(x + i as f32 * 32., 43., 30.);
            let h = c.hit(("window", i), b);
            if h.hover > 0. {
                c.fill(
                    b,
                    15.,
                    if i == 2 {
                        alpha(ACCENT, (h.hover * 220.) as u8)
                    } else {
                        white((h.hover * 25.) as u8)
                    },
                )
            }
            c.icon(
                icon,
                b.center(),
                if i == 2 { 15. } else { 14. },
                mix(SOFT, C::WHITE, h.hover),
            );
            if h.click {
                c.ctx().send_viewport_cmd(cmd)
            }
        }
    }
    pub(super) fn topbar(&mut self, c: &mut Canvas) {
        let beat = self.core.bands[1..6].iter().copied().fold(0., f32::max);
        c.blur(
            square(37., 43., 17. + beat * 10.),
            14.,
            18.,
            alpha(ACCENT, 88),
        );
        c.dot(pos2(37., 43.), 6.25 + beat * 2., ACCENT);
        let origin = if matches!(self.page, Page::Tracks(_) | Page::Artist(_)) {
            self.history
                .iter()
                .rev()
                .find(|p| !matches!(p, Page::Tracks(_) | Page::Artist(_)))
                .cloned()
                .unwrap_or(Page::Home)
        } else {
            self.page.clone()
        };
        let mut x = 60.;
        let together = if self.core.party.active() {
            format!(
                "{} · {}",
                c.t("一起听歌", "Together"),
                self.core.party.members.len()
            )
        } else {
            c.t("一起听歌", "Listen Together").to_string()
        };
        for (i, (to, title)) in [
            (Page::Home, c.t("首页", "Home")),
            (Page::Discover, c.t("推荐", "Recommended")),
            (Page::Charts, c.t("排行榜", "Charts")),
            (Page::Lists, c.t("歌单", "Playlists")),
            (Page::Together, &together),
        ]
        .into_iter()
        .enumerate()
        {
            let active = to == origin;
            let size = if c.english { 16. } else { 17. };
            let b = r(
                x,
                21.,
                c.width(title, size, BOLD) + if c.english { 28. } else { 38. },
                44.,
            );
            let h = c.hit(("tab", i), b);
            let f = c.anim(("tabactive", i), active);
            if active && c.liquid() {
                c.surface(b, 22., Material::Selected, C::TRANSPARENT);
            } else {
                c.fill(b, 22., white((f * 26. + h.hover * 12.) as u8));
                if f > 0.1 {
                    c.stroke(b, 22., 1., white((f * 10.) as u8))
                }
            }
            c.mid(
                title,
                b.center().x,
                43.,
                size,
                BOLD,
                mix(SOFT, FG, f.max(h.hover * 0.75)),
            );
            x = b.right() + 4.;
            if h.click {
                self.go(to)
            }
        }
        self.system_buttons(c);
        let gear = square(c.w - 146., 43., 42.);
        let h = c.hint("settings", gear, c.t("设置", "Settings"));
        c.surface(gear, 21., Material::Button, mix(PANEL, FIELD, h.hover));
        c.icon(
            Icon::Gear,
            gear.center(),
            21.,
            if self.page == Page::Settings {
                ACCENT
            } else {
                mix(SOFT, FG, h.hover)
            },
        );
        if h.click {
            if self.page == Page::Settings {
                self.back()
            } else {
                self.go(Page::Settings)
            }
        }
        let src = self.core.src();
        let (logged, name, url) = if let Some(a) = self.core.account(src) {
            (
                true,
                if a.name.is_empty() {
                    c.t("已登录", "Logged in").into()
                } else if a.lite {
                    format!("{} · {}", a.name, c.t("概念版", "Lite"))
                } else {
                    a.name.clone()
                },
                a.avatar.clone(),
            )
        } else {
            (false, c.t("登录", "Log in").into(), String::new())
        };
        let label = source_label(src, c.english);
        let chip_width = c.width(label, 13.5, MED) + 35.;
        let name_width = if !logged || c.w > 1400. {
            c.width(&name, 15., BOLD).min(116.) + 15.
        } else {
            0.
        };
        let width = chip_width + 52. + name_width;
        let account = r(gear.left() - 12. - width, 22., width, 42.);
        c.surface(account, 21., Material::Input, PANEL);
        let chip = r(account.right() - chip_width - 6., 28., chip_width, 30.);
        let h = c.hint(
            "sources",
            chip,
            c.t("切换音乐来源", "Switch music provider"),
        );
        c.surface(
            chip,
            15.,
            Material::Button,
            mix(FIELD, C::from_gray(64), h.hover),
        );
        c.left(
            label,
            chip.left() + 10.,
            43.,
            13.5,
            MED,
            mix(SOFT, FG, h.hover),
        );
        c.icon(Icon::Swap, pos2(chip.right() - 13., 43.), 13., SOFT);
        if h.click {
            self.prompt(Popup::Sources)
        }
        let who = r(account.left(), 22., chip.left() - account.left() - 3., 42.);
        let h = c.hint("account", who, &name);
        let av = square(who.left() + 21., 43., 32.);
        if logged {
            let img = self.core.art.get(&url, src);
            let logo = &self.core.art.logo;
            c.image(&img.as_ref().unwrap_or(logo).tex, av, 16., C::WHITE);
        } else {
            c.surface(av, 16., Material::Button, FIELD);
            c.icon(Icon::Account, av.center(), 18., SOFT)
        }
        if name_width > 0. {
            c.fit(
                &name,
                r(av.right() + 7., 22., name_width - 10., 42.),
                15.,
                if logged { TEXT } else { BOLD },
                mix(FG, C::WHITE, h.hover),
                false,
            )
        }
        if h.click {
            if logged {
                self.prompt(Popup::Account)
            } else {
                self.core.show_login(src)
            }
        }
        let focused = c
            .ctx()
            .memory(|m| m.has_focus(Id::new(("field", "search"))));
        let f = c.anim("search-grow", focused);
        let amount = (230. + 100. * f).min((account.left() - x - 25.).max(100.));
        let search = r(account.left() - 12. - amount, 22., amount, 42.);
        let res = c.field(
            "search",
            search,
            &mut self.search,
            c.t("搜索歌曲…", "Search songs..."),
            true,
            self.focus_search,
        );
        self.focus_search = false;
        let menu = self.recent_rect.take();
        let over_recent = menu.is_some_and(|m| {
            r(
                m.left(),
                m.bottom(),
                m.width(),
                (self.core.lib.recent_searches.len().min(7) * 38 + 68) as f32,
            )
            .contains(c.mouse)
        });
        if res.enter {
            self.search_now()
        } else if (res.focus || over_recent)
            && self.search.is_empty()
            && !self.core.lib.recent_searches.is_empty()
            && c.enabled
        {
            self.recent_rect = if res.focus { Some(search) } else { menu }
        }
        self.drag_area(c, r(x, 8., search.left() - x - 4., 70.), "drag-mid");
        self.drag_area(c, r(10., 6., c.w - 20., 13.), "drag-top");
    }
    fn backdrop(&self, c: &Canvas, b: Rect) {
        if !c.liquid() {
            let faces = [
                "UwU",
                "-_-",
                "(x_x)",
                "^_^",
                ";_;",
                "XD",
                "(^_^) ",
                ">w<",
                "(x_x)",
                "=w=",
                "(x_x)",
                ":3",
                "^w^",
                "x_x",
                "o.O",
                "(>w<)",
                ">_<",
                "^_^",
                "=w=",
                "(x_x)",
                crate::APP_NAME,
                "OwO",
                crate::APP_NAME,
            ];
            let spots = [
                (0.09, 0.09, 59, 14),
                (0.38, 0.10, 21, 22),
                (0.85, 0.21, 49, 26),
                (0.25, 0.30, 45, 24),
                (0.39, 0.30, 37, 17),
                (0.94, 0.35, 38, 32),
                (0.07, 0.48, 29, 29),
                (0.21, 0.47, 30, 29),
                (0.32, 0.49, 56, 19),
                (0.72, 0.49, 26, 25),
                (0.95, 0.56, 43, 14),
                (0.10, 0.65, 50, 25),
                (0.28, 0.71, 32, 34),
                (0.38, 0.75, 27, 26),
                (0.61, 0.73, 32, 30),
                (0.85, 0.74, 25, 24),
                (0.90, 0.61, 34, 27),
                (0.95, 0.70, 31, 24),
                (0.87, 0.84, 56, 21),
                (0.73, 0.61, 20, 20),
                (0.14, 0.87, 15, 13),
                (0.56, 0.18, 24, 18),
                (0.48, 0.44, 16, 18),
            ];
            let motion = c.time as f32;
            for (i, (x, y, size, a)) in spots.into_iter().enumerate() {
                let time = motion * 0.29 + i as f32 * 13.1;
                let p = pos2(
                    c.w * x + time.sin() * 11.,
                    b.top() + y * b.height() + (time * 1.1).cos() * 8.,
                );
                let color = if [3, 6, 17, 21].contains(&i) {
                    alpha(ACCENT, a)
                } else {
                    white(a)
                };
                let offset = (p - c.mouse).normalized()
                    * (1. - p.distance(c.mouse) / 155.).clamp(0., 1.)
                    * 20.;
                c.text(
                    faces[i],
                    p + offset,
                    Align2::CENTER_CENTER,
                    size as f32,
                    BOLD,
                    color,
                )
            }
        }
        if let Some(i) = self.core.lyric_index() {
            let line = &self.core.lines[i];
            let space = (c.w / 2. - 215.).max(110.);
            let cx = if i % 2 == 0 {
                space / 2. + 25.
            } else {
                c.w - space / 2. - 25.
            };
            let y = c.h * (0.33 + (i % 4) as f32 * 0.1);
            let dt = self.core.lyric_pos().saturating_sub(line.ms) as f32 / 1000.;
            let a = (dt * 3.).min(1.) * (1. - (dt - 6.) * 0.4).clamp(0., 1.);
            let size = (space * 0.90 / (line.text.chars().count().max(1) as f32)).clamp(19., 43.);
            c.fit(
                &line.text,
                center(cx, y + 12. * (1. - a), space - 15., 58.),
                size,
                BOLD,
                white((a * 106.) as u8),
                true,
            );
            if self.core.prefs.translation {
                c.fit(
                    &line.translation,
                    center(cx, y + 49., space - 18., 34.),
                    17.,
                    MED,
                    white((a * 75.) as u8),
                    true,
                )
            }
        }
    }
    pub(super) fn home(&mut self, c: &mut Canvas, b: Rect) {
        let old = c.clip(r(0., 78., c.w, c.h - 81.));
        self.backdrop(c, b);
        if self.core.song.is_none() {
            self.idle(c, b)
        } else {
            self.deck(c, b)
        }
        c.restore(old)
    }
    fn idle(&mut self, c: &mut Canvas, b: Rect) {
        let src = self.core.src();
        let cx = c.w / 2.;
        let size = (b.height() - 292.).clamp(235., 430.);
        let top = b.center().y - (size + 260.) / 2. - 2.;
        let who = self
            .core
            .account(src)
            .map(|a| a.name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("USERNAME").ok())
            .unwrap_or_default();
        let greeting = match chrono::Local::now().hour() {
            0..=4 => c.t("夜深了", "Up late"),
            5..=11 => c.t("早上好", "Good morning"),
            12..=17 => c.t("下午好", "Good afternoon"),
            _ => c.t("晚上好", "Good evening"),
        };
        let line = if who.is_empty() {
            greeting.into()
        } else {
            format!("{greeting}{}{who}", c.t("，", ", "))
        };
        c.mid(
            c.t("选点什么来听", "Pick something to play"),
            cx,
            top + 11.,
            16.,
            BOLD,
            SOFT,
        );
        c.fit(
            &line,
            center(cx, top + 62., c.w.min(885.), 75.),
            (c.w * 0.037).min(58.),
            MED,
            FG,
            true,
        );
        let cover = square(cx, top + 124. + size / 2., size);
        if c.liquid() {
            c.surface(cover, 27., Material::Pane, C::TRANSPARENT);
        } else {
            c.blur(cover.shrink(24.), 55., 115., alpha(ACCENT, 63));
            c.blur(cover.translate(vec2(0., 16.)), 28., 42., black(110));
            c.fill(cover, 27., white(13));
            c.stroke(cover, 27., 1.3, white(27));
        }
        let rows: Vec<_> = self
            .core
            .cards(&Query::Discover(src))
            .iter()
            .chain(self.core.cards(&Query::Library(src)))
            .filter(|t| !t.cover.is_empty())
            .take(4)
            .cloned()
            .collect();
        let tile = (size - 24.) / 2.;
        for i in 0..4 {
            let tb = r(
                cover.left() + 8. + (i % 2) as f32 * (tile + 8.),
                cover.top() + 8. + (i / 2) as f32 * (tile + 8.),
                tile,
                tile,
            );
            let card = rows.get(i);
            let pic = card.and_then(|v| self.core.art.get(&v.cover, v.src));
            let h = c.hint(("recommend", i), tb, card.map_or("", |c| &c.name));
            let tb = tb.shrink(if h.down { 3. } else { 0. }).expand(2. * h.hover);
            if let Some(pic) = &pic {
                c.album(Some(pic), tb, 19.)
            } else {
                self.placeholder(c, tb, i)
            }
            c.stroke(tb, 19., 1., white((12. + h.hover * 100.) as u8));
            if h.click {
                if let Some(card) = card {
                    self.go(Page::Tracks(card.clone()))
                } else {
                    self.go(Page::Discover)
                }
            }
        }
        let favorite = self
            .core
            .cards(&Query::Library(src))
            .iter()
            .find(|v| v.kind == Kind::Liked)
            .cloned();
        let label = if favorite.is_some() {
            c.t("播放我喜欢的", "Play liked songs")
        } else {
            c.t("看看推荐", "Browse recommendations")
        };
        let pb = center(
            cx,
            cover.bottom() + 76.,
            c.width(label, 20., BOLD) + 112.,
            72.,
        );
        let h = c.hit("start", pb);
        if c.liquid() {
            c.surface(pb, 36., Material::Selected, C::TRANSPARENT);
        } else {
            c.fill(pb, 36., white((33. + h.hover * 17.) as u8));
            c.stroke(pb, 36., 1.3, white((64. + h.hover * 40.) as u8));
        }
        let p = pos2(pb.left() + 36., pb.center().y);
        c.dot(p, 27., FG);
        if self.waiting.is_some() {
            c.spinner(p, 24., BG)
        } else {
            c.icon(Icon::Play, p + vec2(1.5, 0.), 21., BG)
        }
        c.left(label, pb.left() + 79., pb.center().y, 20., BOLD, FG);
        if h.click {
            if let Some(t) = favorite {
                self.waiting = Some(t)
            } else {
                self.go(Page::Discover)
            }
        }
        if let Some(t) = self.waiting.clone() {
            match self.core.state(&Query::Songs(t)) {
                PageState::Ready(d) => {
                    self.waiting = None;
                    if let PageData::Songs(v) = d.as_ref() {
                        if v.is_empty() {
                            self.core.notice("歌单还是空的")
                        } else {
                            self.core.play(v.clone(), 0, false)
                        }
                    }
                }
                PageState::Error(e) => {
                    self.waiting = None;
                    self.core.notice(e)
                }
                _ => {}
            }
        }
        let local = center(cx, pb.bottom() + 28., 195., 32.);
        let hit = c.hint(
            "import-idle",
            local,
            if cfg!(target_os = "macos") {
                "Cmd+O"
            } else {
                "Ctrl+O"
            },
        );
        c.mid(
            if self.core.importing {
                c.t("正在导入…", "Importing...")
            } else {
                c.t("打开本地音乐", "Open local music")
            },
            cx,
            local.center().y,
            14.,
            MED,
            mix(DIM, FG, hit.hover),
        );
        if hit.click {
            self.core.pick(false)
        }
    }
    fn placeholder(&self, c: &Canvas, tb: Rect, i: usize) {
        let palette = [
            C::from_rgb(94, 49, 74),
            C::from_rgb(56, 64, 90),
            C::from_rgb(42, 75, 79),
            C::from_rgb(94, 71, 61),
        ];
        let color = palette[i % 4];
        c.fill(tb, 19., if c.liquid() { alpha(color, 131) } else { color });
        let size = tb.width();
        let p = tb.center();
        c.dot(p, size * 0.38, black(87));
        c.ring(p, size * 0.37, 1., white(27));
        for j in 0..7 {
            c.ring(p, size * (0.19 + j as f32 * 0.023), 1., white(14))
        }
        c.dot(p, size * 0.155, mix(color, FG, 0.4));
        c.dot(p, size * 0.037, BG);
        if i == 0 {
            c.image(
                &self.core.art.logo.tex,
                tb.shrink(size * 0.23),
                size * 0.27,
                C::WHITE,
            )
        }
    }

    fn heart(&mut self, c: &Canvas, b: Rect, s: &Song, border: bool) {
        if s.src == Source::Qq || self.core.external {
            return;
        }
        let on = self.core.liked(s);
        let h = c.hint(
            "heart",
            b,
            if on {
                c.t("取消喜欢", "Unlike")
            } else {
                c.t("喜欢", "Like")
            },
        );
        let col = if on { ACCENT } else { mix(SOFT, FG, h.hover) };
        if border {
            c.stroke(
                b,
                b.height() / 2.,
                1.2,
                alpha(col, if on { 164 } else { 70 }),
            )
        }
        if h.hover > 0. {
            c.fill(b, b.height() / 2., white((24. * h.hover) as u8))
        }
        c.icon(
            if on { Icon::Heart } else { Icon::HeartOutline },
            b.center(),
            (if border { 17.5 } else { 22. }) * (1. + 0.09 * h.hover),
            col,
        );
        if h.click {
            self.like(s)
        }
    }
    fn transport(&mut self, c: &Canvas, cx: f32, cy: f32, mode: usize, space: f32) {
        let main = [86., 52., 72.][mode];
        let gap = [100., 59., 91.][mode];
        let order = self.core.prefs.order;
        let hint = if c.english {
            match order {
                Order::Loop => "Repeat all",
                Order::Single => "Repeat one",
                Order::Shuffle => "Shuffle",
            }
        } else {
            order.name()
        };
        let h = c.hint(("mode", mode), square(cx - space, cy, 44.), hint);
        if h.hover > 0. {
            c.fill(
                square(cx - space, cy, 42.),
                21.,
                white((24. * h.hover) as u8),
            )
        }
        c.icon(
            match order {
                Order::Loop => Icon::Loop,
                Order::Single => Icon::Single,
                Order::Shuffle => Icon::Shuffle,
            },
            pos2(cx - space, cy),
            22.,
            mix(FG, C::WHITE, h.hover),
        );
        if h.click {
            self.core.prefs.order = order.next();
            self.core.notice(self.core.prefs.order.name())
        }
        for (i, sign) in [-1., 0., 1.].into_iter().enumerate() {
            let primary = i == 1;
            let d = if primary {
                main
            } else if mode == 0 {
                60.
            } else {
                44.
            };
            let b = square(cx + gap * sign, cy, d);
            let hit = c.hint(
                ("transport", i, mode),
                b,
                match i {
                    0 => c.t("上一首", "Previous"),
                    2 => c.t("下一首", "Next"),
                    _ => c.t("播放 / 暂停", "Play / pause"),
                },
            );
            let b = b.expand(1.3 * hit.hover - if hit.down { 2. } else { 0. });
            if c.liquid() && (mode == 0 || primary) {
                c.surface(
                    b,
                    b.height() / 2.,
                    if primary {
                        Material::Selected
                    } else {
                        Material::Button
                    },
                    C::TRANSPARENT,
                );
            } else if mode == 0 {
                c.fill(
                    b,
                    b.height() / 2.,
                    if primary {
                        white((31. + 17. * hit.hover) as u8)
                    } else {
                        mix(C::from_rgb(17, 17, 19), FIELD, hit.hover)
                    },
                );
                c.stroke(
                    b,
                    b.height() / 2.,
                    1.3,
                    white((50. + 34. * hit.hover) as u8),
                )
            } else if primary {
                c.fill(b, b.height() / 2., mix(ACCENT, FG, hit.hover * 0.13));
            } else if hit.hover > 0. {
                c.fill(b, b.height() / 2., white((hit.hover * 22.) as u8))
            }
            if self.core.loading && primary {
                c.spinner(b.center(), main * 0.42, FG)
            } else {
                let play = primary && !self.core.playing();
                let icon = match i {
                    0 => Icon::Prev,
                    2 => Icon::Next,
                    _ if play => Icon::Play,
                    _ => Icon::Pause,
                };
                c.icon(
                    icon,
                    b.center() + vec2(if play { main / 46. } else { 0. }, 0.),
                    if primary {
                        main * 0.405
                    } else if mode == 1 {
                        18.
                    } else {
                        23.
                    },
                    C::WHITE,
                )
            }
            if hit.click {
                match i {
                    1 => self.core.toggle(),
                    _ => self.core.advance(i == 2),
                }
            }
        }
        if c.btn(
            ("queue", mode),
            square(cx + space, cy, 44.),
            Icon::Queue,
            mode_size(mode),
            c.t("播放队列", "Play queue"),
        )
        .click
        {
            if self.page == Page::Queue {
                self.back()
            } else {
                self.go(Page::Queue)
            }
        }
    }
    fn progress(&mut self, c: &mut Canvas, b: Rect, mode: usize) {
        let dur = self.core.duration();
        let offset = if mode == 0 { 26. } else { 0. };
        let h = c.drag(
            ("timeline", mode),
            b.expand2(vec2(0., if mode == 0 { 0. } else { 6. })),
        );
        let at = ((c.mouse.x - b.left() - offset) / (b.width() - offset * 2.)).clamp(0., 1.);
        if dur > 0 {
            if h.down || h.dragging {
                self.seek_preview = Some(at)
            }
            if h.click || h.stopped {
                self.core.seek((dur as f64 * at as f64) as u64);
                self.seek_preview = None
            }
        }
        if !c.ui.input(|i| i.pointer.primary_down()) && !h.down {
            self.seek_preview = None
        }
        let pos = self.core.position();
        let frac = self
            .seek_preview
            .unwrap_or((pos as f32 / dur.max(1) as f32).clamp(0., 1.));
        let pos = if self.seek_preview.is_some() {
            (dur as f32 * frac) as u64
        } else {
            pos
        };
        let cy = b.center().y;
        let cx = b.center().x;
        if mode == 0 {
            c.surface(b, 38., Material::Input, black(56));
            c.stroke(b, 38., 1.35, white((52. + h.hover * 35.) as u8));
            let left = b.left() + offset;
            let span = b.width() - 2. * offset;
            let boundary = left + span * frac;
            if frac > 0.001 {
                let clip = c.clip(r(
                    b.left(),
                    b.top(),
                    if frac > 0.999 {
                        b.width()
                    } else {
                        boundary - b.left()
                    },
                    b.height(),
                ));
                c.fill(
                    b.shrink(1.),
                    38.,
                    if c.liquid() {
                        white(34)
                    } else {
                        alpha(ACCENT, 60)
                    },
                );
                c.restore(clip)
            }
            let phase = pos as f32 / 1000.;
            for i in 0..64 {
                let x = i as f32 / 63.;
                let amp = self.core.bands[i / 2];
                let wave = ((x * 16. + phase * 2.).sin() + (x * 32. - phase * 3.).cos() + 2.) / 4.;
                let hh = if self.core.prefs.visualizer {
                    5. + (wave * 7. + amp * 12.) * if self.core.playing() { 1. } else { 0.62 }
                } else {
                    5.
                };
                let ax = left + x * span;
                c.fill(
                    center(ax, cy, 1.55, hh * 2.),
                    0.7,
                    if x < frac {
                        if c.liquid() {
                            FG
                        } else {
                            ACCENT
                        }
                    } else {
                        white(83)
                    },
                )
            }
            let a = fmt_ms(pos);
            let z = format!(" / {}", fmt_ms(dur));
            let aw = c.width(&a, 20., MED);
            let w = aw + c.width(&z, 20., MED) + 28.;
            let chip = center(cx, cy, w, 36.);
            c.fill(
                chip,
                12.,
                if c.liquid() {
                    alpha(C::from_rgb(18, 36, 68), 212)
                } else {
                    C::from_rgb(12, 12, 14)
                },
            );
            c.stroke(chip, 12., 1.2, white(60));
            c.left(&a, chip.left() + 14., cy, 20., MED, FG);
            c.left(&z, chip.left() + 14. + aw, cy, 20., MED, DIM);
        } else {
            let height = if mode == 2 { 5. } else { 3. };
            let x = b.left() + b.width() * frac;
            let t = height + h.hover * 2.;
            c.fill(center(cx, cy, b.width(), t), t * 0.5, white(34));
            if frac > 0. {
                c.fill(
                    r(b.left(), cy - t / 2., b.width() * frac, t),
                    t * 0.5,
                    if mode == 1 && !c.liquid() { ACCENT } else { FG },
                )
            }
            if h.hover > 0.03 {
                c.dot(pos2(x, cy), 6.5 * h.hover, FG)
            }
            if mode == 1 {
                c.left(
                    &format!("{} / {}", fmt_ms(pos), fmt_ms(dur)),
                    b.right() + 16.,
                    cy - 1.,
                    13.5,
                    MED,
                    SOFT,
                )
            } else {
                c.left(&fmt_ms(pos), b.left(), cy + 22., 14., BOLD, white(184));
                c.right(&fmt_ms(dur), b.right(), cy + 22., 14., BOLD, white(126))
            }
        }
        if self.core.loading {
            let loaded = self.core.percent();
            if loaded > 0. {
                c.fill(
                    r(b.left(), b.bottom() - 4., b.width() * loaded, 2.),
                    1.,
                    ACCENT,
                )
            }
        }
    }
    fn deck(&mut self, c: &mut Canvas, b: Rect) {
        let Some(s) = self.core.song.clone() else {
            return;
        };
        let cx = c.w / 2.;
        let heart = s.src != Source::Qq && !self.core.external;
        let size = (b.height() - 450. + if heart { 0. } else { 53. }).clamp(188., 284.);
        let height = 144. + size + if heart { 83. } else { 30. } + 184.;
        let y = b.center().y - height / 2.;
        let status = if self.core.loading {
            c.t("加载中", "LOADING")
        } else if !self.core.error.is_empty() {
            c.t("播放失败", "PLAYBACK FAILED")
        } else if self.core.preview {
            c.t("试听", "PREVIEW")
        } else if self.core.external {
            c.t("系统媒体", "WINDOWS MEDIA")
        } else {
            c.t("正在播放", "NOW PLAYING")
        };
        c.mid(status, cx, y + 10., 16., BOLD, SOFT);
        let title = center(cx, y + 52., c.w.min(860.), 68.);
        c.fit(&s.title, title, 45., MED, FG, true);
        let by = center(cx, y + 102., c.w.min(600.), 34.);
        if self.core.error.is_empty() {
            c.fit(
                &s.artist(),
                by,
                23.,
                MED,
                mix(SOFT, FG, if c.inside(by) { 1. } else { 0. }),
                true,
            );
            if s.src != Source::Local && c.hit("deck-artist", by).click {
                if let Some(a) = s.artist_ref(0) {
                    self.go(Page::Artist(a))
                }
            }
        } else {
            c.fit(&self.core.error, by, 16., MED, ACCENT, true);
            if c.hit("deck-error", by).click {
                if s.src != Source::Local && self.core.account(s.src).is_none() {
                    self.core.show_login(s.src)
                } else {
                    self.core.reload_audio()
                }
            }
        }
        let tb = square(cx, y + 144. + size / 2., size);
        let art = self.art(&s);
        let hit = c.hint("home-cover", tb, c.t("打开正在播放", "Open now playing"));
        let v = tb.expand(2.5 * hit.hover);
        let tint = if self.core.prefs.accent_from_cover {
            art.as_ref().map_or(ACCENT, |x| x.accent)
        } else {
            ACCENT
        };
        if c.liquid() {
            c.surface(v.expand(6.), 28., Material::Dock, C::TRANSPARENT);
        } else {
            c.blur(v.shrink(22.), 68., 120., alpha(tint, 92));
            c.blur(v.translate(vec2(0., 22.)), 27., 38., black(173));
        }
        c.album(art.as_ref(), v, 22.);
        if hit.click {
            self.go(Page::Now)
        }
        if hit.right {
            self.prompt(Popup::Menu {
                song: s.clone(),
                at: c.mouse,
                index: None,
            })
        }
        if heart {
            self.heart(c, square(cx, tb.bottom() + 45., 39.), &s, true)
        }
        let t = tb.bottom() + if heart { 83. } else { 30. };
        self.progress(
            c,
            center(cx, t + 38., (b.width() * 0.535).min(708.), 76.),
            0,
        );
        self.transport(c, cx, t + 141., 0, 178.)
    }
    pub(super) fn player_bar(&mut self, c: &mut Canvas) {
        let b = r(46., c.h - 111., c.w - 92., 92.);
        if c.liquid() {
            c.surface(b, 46., Material::Dock, C::TRANSPARENT);
        } else {
            c.blur(b.translate(vec2(0., 4.)), 46., 38., black(175));
            c.fill(b, 46., C::from_rgb(35, 35, 39));
            c.stroke(b, 46., 1.15, white(50));
        }
        let cy = b.top() + 37.;
        let cover = square(b.left() + 46., b.center().y, 65.);
        let art = self.current_art();
        c.album(art.as_ref(), cover, 33.);
        let cx = c.w / 2.;
        let left = b.left() + 95.;
        if let Some(song) = self.core.song.clone() {
            let area = r(left, b.top() + 11., cx - left - 263., 53.);
            c.fit(
                &song.title,
                r(left, cy - 25., area.width(), 27.),
                18.,
                BOLD,
                FG,
                false,
            );
            let msg = if self.core.error.is_empty() {
                song.artist()
            } else {
                self.core.error.clone()
            };
            c.fit(
                &msg,
                r(left, cy - 1., area.width(), 25.),
                15.5,
                TEXT,
                if self.core.error.is_empty() {
                    SOFT
                } else {
                    ACCENT
                },
                false,
            );
            let h = c.hint(
                "bar-cover",
                area.union(cover),
                c.t("打开正在播放", "Open now playing"),
            );
            if h.click {
                self.go(Page::Now)
            }
            if h.right {
                self.prompt(Popup::Menu {
                    song: song.clone(),
                    at: c.mouse,
                    index: None,
                })
            }
            self.heart(c, square(cx - 240., cy, 36.), &song, false);
            if !self.core.external
                && !song.cloud
                && c.btn(
                    "add-song",
                    square(cx - 197., cy, 36.),
                    Icon::Add,
                    22.,
                    c.t("添加到歌单", "Add to playlist"),
                )
                .click
            {
                self.prompt(Popup::Add(song));
            }
        } else {
            c.left(
                c.t("尚未播放", "Not playing"),
                left,
                cy - 9.,
                17.,
                BOLD,
                SOFT,
            );
            let pick = r(left, cy + 3., 190., 24.);
            c.left(
                c.t("打开本地音乐", "Open local music"),
                left,
                cy + 15.,
                14.,
                TEXT,
                if c.inside(pick) { FG } else { DIM },
            );
            if c.hit("bar-import", pick).click {
                self.core.pick(false)
            }
        }
        self.transport(c, cx, cy, 1, 133.);
        let bar_end = b.right() - 147.;
        self.progress(c, r(left, b.bottom() - 21., bar_end - left, 12.), 1);
        let right = b.right() - 41.;
        let vol = self.core.prefs.volume;
        for (i, tip) in [
            c.t("播放音质", "Audio quality"),
            c.t("变速变调", "Speed and pitch"),
            c.t("均衡器", "Equalizer"),
            c.t("音量", "Volume"),
        ]
        .into_iter()
        .enumerate()
        {
            let x = right - 21. - (3 - i) as f32 * 49. - if i == 0 { 4. } else { 0. };
            let rect = center(x, cy, if i == 0 { 50. } else { 42. }, 36.);
            let h = c.hint(("audio", i), rect, tip);
            c.surface(
                rect,
                12.,
                Material::Button,
                mix(C::from_rgb(49, 49, 54), C::from_gray(70), h.hover),
            );
            let tune = self.core.tune();
            match i {
                0 => c.mid(
                    if self.core.preview {
                        c.t("试听", "Clip")
                    } else {
                        quality_label(self.core.quality_level(), c.english)
                    },
                    x,
                    cy,
                    13.7,
                    BOLD,
                    FG,
                ),
                1 => c.icon(
                    Icon::Tune,
                    rect.center(),
                    20.,
                    if tune.speed != 1. || tune.pitch != 0. {
                        ACCENT
                    } else {
                        FG
                    },
                ),
                2 => c.icon(
                    Icon::Eq,
                    rect.center(),
                    21.,
                    if tune.eq_on { ACCENT } else { FG },
                ),
                _ => {
                    c.icon(
                        if vol > 0. { Icon::Volume } else { Icon::Mute },
                        rect.center(),
                        18.,
                        FG,
                    );
                    if h.right {
                        if vol > 0. {
                            self.muted = vol;
                            self.core.prefs.volume = 0.
                        } else {
                            self.core.prefs.volume = self.muted
                        }
                    }
                    let scroll = c.scroll(rect);
                    if scroll.abs() > 0.05 {
                        self.volume(scroll * 0.0015)
                    }
                }
            }
            if h.click {
                self.prompt(match i {
                    0 => Popup::Quality,
                    1 => Popup::Tune,
                    2 => Popup::Eq,
                    _ => Popup::Volume,
                })
            }
        }
    }

    pub(super) fn now(&mut self, c: &mut Canvas) {
        let Some(s) = self.core.song.clone() else {
            self.back();
            return;
        };
        let art = self.art(&s);
        let accent = if self.core.prefs.accent_from_cover {
            art.as_ref().map_or(ACCENT, |a| a.accent)
        } else {
            ACCENT
        };
        let b = r(0., 0., c.w, c.h);
        if !c.liquid() {
            c.fill(b, 19., mix(BG, accent, 0.11));
            let t = c.time as f32;
            for (i, (x, y)) in [(0.27, 0.28), (0.73, 0.57), (0.31, 0.79)]
                .into_iter()
                .enumerate()
            {
                let k = t * 0.22 + i as f32 * 2.;
                let width = c.h * 0.56;
                let p = pos2((x + k.sin() * 0.05) * c.w, (y + k.cos() * 0.05) * c.h);
                c.blur(
                    square(p.x, p.y, width),
                    width / 2.,
                    width * 0.95,
                    alpha(
                        if i == 2 {
                            mix(ACCENT, accent, 0.75)
                        } else {
                            accent
                        },
                        if i == 0 { 62 } else { 37 },
                    ),
                )
            }
        }
        self.drag_area(c, r(92., 8., c.w - 216., 62.), "drag-now");
        self.system_buttons(c);
        let close = square(48., 43., 46.);
        c.surface(close, 23., Material::Button, white(18));
        if c.btn("close-now", close, Icon::Down, 22., c.t("收起", "Collapse"))
            .click
        {
            self.back()
        }
        let split = c.ctx().animate_bool_with_time(
            Id::new("split-view"),
            !self.core.lines.is_empty(),
            0.46,
        );
        let x = c.w * (0.5 - 0.27 * split);
        let size = (c.h - 450.).clamp(275., 510.).min(c.w * 0.395);
        let y = ((c.h - size - 255.) / 2.).max(75.);
        if c.liquid() {
            let controls = r(x - size * 0.5 - 26., y - 24., size + 52., size + 282.);
            c.surface(controls, 37., Material::Pane, C::TRANSPARENT);
        }
        if self.core.prefs.visualizer {
            for i in 0..102 {
                let idx = (i as f32 / 101. * 31.).round() as usize;
                let v = self.core.bands[idx];
                let h = 3. + v.powi(2) * y.min(92.) * 0.77;
                let w = (c.w - 46.) / 102.;
                c.fill(
                    r(23. + w * i as f32, c.h - h - 12., w * 0.64, h),
                    w * 0.27,
                    white(36),
                )
            }
        }
        let is_live = c.anim("taking-stage", self.core.playing());
        let cover = square(
            x,
            y + size / 2.,
            size * (0.88 + 0.12 * is_live + 0.015 * self.core.bands[2]),
        );
        if c.liquid() {
            c.blur(cover.translate(vec2(0., 7.)), 27., 21., black(59));
            c.stroke(cover.expand(1.), 26., 1., white(48));
        } else {
            c.blur(cover.translate(vec2(0., 22.)), 38., 58., black(110));
        }
        c.album(art.as_ref(), cover, 25.);
        if c.hit("now-cover", cover).right {
            self.prompt(Popup::Menu {
                song: s.clone(),
                at: c.mouse,
                index: None,
            })
        }
        let left = x - size / 2.;
        let ty = y + size + 30.;
        let tw = if s.src == Source::Qq {
            size
        } else {
            size - 52.
        };
        c.fit(&s.title, r(left, ty, tw, 35.), 28., DISPLAY, FG, false);
        let sub = r(left, ty + 36., tw, 30.);
        let byline = s.artist();
        c.fit(
            if self.core.error.is_empty() {
                &byline
            } else {
                &self.core.error
            },
            sub,
            17.,
            MED,
            if self.core.error.is_empty() {
                white(176)
            } else {
                ACCENT
            },
            false,
        );
        if c.hit("now-artist", sub).click && s.src != Source::Local {
            if let Some(v) = s.artist_ref(0) {
                self.go(Page::Artist(v))
            }
        }
        self.heart(c, square(left + size - 18., ty + 28., 42.), &s, false);
        self.progress(c, r(left, ty + 79., size, 12.), 2);
        self.transport(c, x, ty + 172., 2, size / 2. - 12.);
        if split > 0.03 {
            let area = r(c.w * 0.49 + 75. * (1. - split), 92., c.w * 0.46, c.h - 196.);
            if c.liquid() {
                let mut panel = area.expand(18.);
                panel.max.x = panel.right().min(c.w - 38.);
                let opacity = c.p.opacity();
                c.p.multiply_opacity(split);
                c.surface(panel, 37., Material::Pane, C::TRANSPARENT);
                c.p.set_opacity(opacity);
            }
            self.full_lyrics(c, area, split)
        }
    }
    fn full_lyrics(&mut self, c: &mut Canvas, area: Rect, split: f32) {
        let current = self.core.lyric_pos();
        let active = crate::lyrics::active(&self.core.lines, current).unwrap_or(0);
        // Snap after a seek or a long break between frames. Only normal
        // line changes should animate through intermediate text.
        if self.lyric_time.abs_diff(current) > 950 {
            self.lyric_row = active as f32;
            self.lyric_shift = 0.;
            self.lyric_at = -20.;
        }
        self.lyric_time = current;
        let clip = c.clip(area);
        let y = area.top() + area.height() * 0.34;
        let size = self.core.prefs.font_size;
        let translated = self.core.prefs.translation
            && self.core.lines.iter().any(|l| !l.translation.is_empty());
        let item_height = size * 1.42 + if translated { size * 0.90 } else { 0. } + 23.;
        let wheel = c.scroll(area);
        if wheel != 0. {
            self.lyric_shift = (self.lyric_shift - wheel / item_height).clamp(
                -(active as f32),
                self.core.lines.len().saturating_sub(active + 1) as f32,
            );
            self.lyric_at = c.time;
        } else if c.time - self.lyric_at > 3.2 {
            self.lyric_shift = 0.
        }
        let goal = active as f32 + self.lyric_shift;
        if (goal - self.lyric_row).abs() > 4. {
            self.lyric_row = goal
        }
        self.lyric_row += (goal - self.lyric_row) * (1. - (-c.dt * 9.5).exp());
        if (goal - self.lyric_row).abs() > 0.01 {
            c.ctx().request_repaint()
        }
        let idx = self.lyric_row.max(0.) as usize;
        let mut next = None;
        for i in idx.saturating_sub(9)..(idx + 19).min(self.core.lines.len()) {
            let line = &self.core.lines[i];
            let cy = y + (i as f32 - self.lyric_row) * item_height;
            let b = r(
                area.left(),
                cy - item_height * 0.45,
                area.width(),
                item_height - 5.,
            );
            if !area.intersects(b) {
                continue;
            }
            let h = c.hit(("lyric", i), b);
            if h.click {
                next = Some(line.ms.saturating_add_signed(-self.core.prefs.lyric_offset))
            }
            let scale = c.anim(("sung", i), active == i);
            let font = size * (0.86 + scale * 0.2);
            let edge = ((cy - area.top()).min(area.bottom() - cy) / 70.).clamp(0., 1.) * split;
            let x = b.left() + 9.;
            if h.hover > 0. {
                c.fill(b, 13., white((h.hover * 14.) as u8))
            }
            let text_area = r(x, cy - size * 0.72, b.width() - 20., size * 1.44);
            let strength = if c.liquid() {
                169. + scale * 86.
            } else {
                121. + scale * 124.
            };
            let color = white(((strength + h.hover * 55.).min(255.) * edge) as u8);
            let timed = active == i && self.core.prefs.words && !line.words.is_empty();
            if c.width(&line.text, font, BOLD) <= text_area.width() {
                c.left(
                    &line.text,
                    x,
                    cy,
                    font,
                    BOLD,
                    if timed {
                        white((140. * edge) as u8)
                    } else {
                        color
                    },
                );
                if timed {
                    let count = c.width(&line.text, font, BOLD) * line.progress(current);
                    if count > 0. {
                        let clip = c.clip(r(x - 2., cy - size, 2. + count, size * 2.));
                        c.left(&line.text, x, cy, font, BOLD, white((255. * edge) as u8));
                        c.restore(clip);
                    }
                }
            } else {
                let width = c.width(&line.text, font, BOLD);
                let squeeze = (text_area.width() / width).clamp(0.70, 1.);
                c.fit(&line.text, text_area, font * squeeze, BOLD, color, false);
            }
            if translated && !line.translation.is_empty() {
                c.fit(
                    &line.translation,
                    r(x, cy + size * 0.61, b.width() - 22., size * 0.91),
                    size * 0.64,
                    MED,
                    white(
                        ((if c.liquid() {
                            141. + scale * 72.
                        } else {
                            100. + scale * 90.
                        }) * edge) as u8,
                    ),
                    false,
                )
            }
        }
        c.restore(clip);
        if let Some(ms) = next {
            self.core.seek(ms);
            self.lyric_shift = 0.
        }
    }
}
fn mode_size(i: usize) -> f32 {
    if i == 1 {
        15.
    } else {
        17.
    }
}
