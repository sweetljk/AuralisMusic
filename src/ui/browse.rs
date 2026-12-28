use super::*;
use rand::Rng;
use std::sync::{Arc, Weak};

/// The same collection can be painted many times a second during playback.
/// Keep one list of matching indices until the page data or filter changes.
#[derive(Default)]
pub(super) struct VisibleSongs {
    owner: Weak<PageData>,
    needle: String,
    shown: Arc<[usize]>,
    current: String,
    location: Option<(usize, Option<usize>)>,
}
impl VisibleSongs {
    fn update(
        &mut self,
        page: &PageState,
        songs: &[Song],
        needle: &str,
        current: Option<&Song>,
    ) -> Arc<[usize]> {
        let PageState::Ready(data) = page else {
            self.location = None;
            self.current.clear();
            return Arc::default();
        };
        let changed = self.owner.as_ptr() != Arc::as_ptr(data) || self.needle != needle;
        if changed {
            self.owner = Arc::downgrade(data);
            self.needle = needle.to_string();
            self.shown = songs
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    (needle.is_empty()
                        || norm(&s.title).contains(needle)
                        || norm(&s.album).contains(needle)
                        || s.artists.iter().any(|t| norm(t).contains(needle)))
                    .then_some(i)
                })
                .collect::<Vec<_>>()
                .into();
        }
        let key = current.map_or_else(String::new, Song::key);
        if changed || self.current != key {
            self.current = key;
            self.location = current
                .and_then(|t| songs.iter().position(|s| s.id == t.id && s.src == t.src))
                .map(|idx| (idx, self.shown.binary_search(&idx).ok()));
        }
        self.shown.clone()
    }
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}
fn title(c: &Canvas, card: &Card) -> String {
    if !c.english {
        return card.name.clone();
    }
    match card.kind {
        Kind::Cloud => "Cloud drive",
        Kind::Daily => "Daily mix",
        Kind::Fm => "Personal FM",
        Kind::History => "Recently played",
        Kind::Local => "Local music",
        Kind::Liked if card.src == Source::Local => "Liked songs",
        _ => return card.name.clone(),
    }
    .into()
}
fn badge(c: &Canvas, kind: Kind, b: Rect) {
    c.icon(
        match kind {
            Kind::Cloud => Icon::Cloud,
            Kind::Liked => Icon::Heart,
            Kind::Local => Icon::Folder,
            Kind::History => Icon::Clock,
            Kind::Album => Icon::Music,
            _ => Icon::Note,
        },
        b.center(),
        b.width() * 0.59,
        if kind == Kind::Liked { ACCENT } else { SOFT },
    )
}
impl Desktop {
    pub(super) fn recent(&mut self, c: &mut Canvas, field: Rect) {
        let rows = self.core.lib.recent_searches.clone();
        if rows.is_empty() {
            return;
        }
        let b = r(
            field.left(),
            field.bottom() + 10.,
            field.width(),
            (rows.len().min(7) * 38 + 57) as f32,
        );
        if c.liquid() {
            c.surface(b, 18., Material::Flyout, C::TRANSPARENT);
        } else {
            c.blur(b.translate(vec2(0., 8.)), 18., 23., black(126));
            c.fill(b, 18., PANEL);
            c.stroke(b, 18., 1., white(22));
        }
        c.left(
            c.t("最近搜索", "Recent searches"),
            b.left() + 16.,
            b.top() + 23.,
            15.,
            BOLD,
            FG,
        );
        if c.btn(
            "clear-search",
            square(b.right() - 22., b.top() + 23., 26.),
            Icon::X,
            14.,
            c.t("清空记录", "Clear history"),
        )
        .click
        {
            self.core.lib.recent_searches.clear();
            self.core.dirty()
        }
        for (i, v) in rows.iter().take(7).enumerate() {
            let item = r(
                b.left() + 8.,
                b.top() + 45. + i as f32 * 38.,
                b.width() - 16.,
                35.,
            );
            let h = c.hit(("recent", i), item);
            c.fill(item, 11., white((h.hover * 18.) as u8));
            c.icon(
                Icon::Clock,
                pos2(item.left() + 16., item.center().y),
                16.,
                DIM,
            );
            c.fit(
                v,
                r(
                    item.left() + 34.,
                    item.top(),
                    item.width() - 42.,
                    item.height(),
                ),
                15.,
                MED,
                mix(SOFT, FG, h.hover),
                false,
            );
            if h.click {
                self.search = v.clone();
                self.search_now()
            }
        }
    }
    fn message(&mut self, c: &Canvas, b: Rect, note: &str, busy: bool, retry: Option<Query>) {
        let p = b.center();
        if busy {
            c.spinner(p - vec2(0., 34.), 28., ACCENT)
        }
        c.fit(
            note,
            center(p.x, p.y, b.width() - 64., 36.),
            17.,
            MED,
            SOFT,
            true,
        );
        if let Some(q) = retry {
            if c.pill(
                "retry",
                center(p.x, p.y + 57., 123., 39.),
                c.t("重新加载", "Retry"),
                false,
            ) {
                self.core.refresh(q)
            }
        }
    }
    pub(super) fn grid(&mut self, c: &mut Canvas, b: Rect) {
        let chart = self.page == Page::Charts;
        let src = self.core.src();
        let (q, name) = if chart {
            (Query::Charts(src), c.t("排行榜", "Charts"))
        } else {
            (
                Query::Discover(src),
                c.t("推荐歌单", "Recommended playlists"),
            )
        };
        c.left(name, b.left(), b.top() + 17., 29., DISPLAY, FG);
        let state = self.core.state(&q);
        let sub = if chart {
            c.t("发现热门音乐", "Explore popular music")
        } else {
            c.t("为你精选", "Picked for you")
        };
        c.left(
            &format!("{} · {}", deck::source_label(src, c.english), sub),
            b.left(),
            b.top() + 49.,
            15.,
            MED,
            SOFT,
        );
        if c.btn(
            "grid-refresh",
            square(b.right() - 22., b.top() + 29., 40.),
            Icon::Refresh,
            19.,
            c.t("刷新", "Refresh"),
        )
        .click
        {
            self.core.refresh(q.clone())
        }
        let area = r(b.left(), b.top() + 79., b.width(), b.height() - 79.);
        match state {
            PageState::Ready(data) => {
                if let PageData::Cards(rows) = data.as_ref() {
                    if rows.is_empty() {
                        self.message(c, area, c.t("暂无内容", "Nothing here yet"), false, Some(q))
                    } else {
                        self.cover_grid(c, area, rows)
                    }
                }
            }
            PageState::Error(e) => self.message(c, area, &e, false, Some(q)),
            _ => self.message(c, area, c.t("加载中…", "Loading..."), true, None),
        }
        if let Some(card) = self.waiting.clone() {
            match self.core.state(&Query::Songs(card.clone())) {
                PageState::Ready(d) => {
                    self.waiting = None;
                    if let PageData::Songs(s) = d.as_ref() {
                        self.play_list(s, card.kind == Kind::Fm)
                    }
                }
                PageState::Error(e) => {
                    self.waiting = None;
                    self.core.notice(e)
                }
                _ => {}
            }
        }
    }
    fn cover_grid(&mut self, c: &mut Canvas, b: Rect, rows: &[Card]) {
        let gap = 26.;
        let avail = b.width() - 20.;
        let cols = (((avail + gap) / (211. + gap)) as usize).max(2);
        let size = (avail + gap) / cols as f32 - gap;
        let stride = size + 72.;
        let total = rows.len().div_ceil(cols) as f32 * stride;
        let scroll = self.page_scroll.value(c, "grid", b, total);
        let clip = c.clip(b.expand2(vec2(6., 4.)));
        let start = (scroll / stride) as usize * cols;
        for (i, item) in rows.iter().enumerate().skip(start) {
            let y = b.top() + (i / cols) as f32 * stride - scroll;
            if y > b.bottom() {
                break;
            }
            let x = b.left() + (i % cols) as f32 * (size + gap);
            let cell = r(x, y, size, stride - 13.);
            let h = c.hit(("grid", i), cell);
            if c.liquid() {
                c.surface(cell.expand(4.), 21., Material::Pane, C::TRANSPARENT);
            }
            c.fill(cell.expand(6.), 19., white((h.hover * 18.) as u8));
            let cover = r(x, y, size, size);
            let art = self.core.art.get(&item.cover, item.src);
            c.album(art.as_ref(), cover, 17.);
            let pb = square(cover.right() - 33., cover.bottom() - 33., 40.);
            if self.waiting.as_ref() == Some(item) {
                c.dot(pb.center(), 20., c.ink(ACCENT));
                c.spinner(pb.center(), 17., FG)
            } else if h.hover > 0.02 {
                if c.liquid() {
                    c.surface(pb, 20., Material::Dock, C::TRANSPARENT);
                } else {
                    c.dot(pb.center(), 20. * h.hover, ACCENT);
                }
                c.icon(Icon::Play, pb.center() + vec2(0.9, 0.), 16. * h.hover, FG);
            }
            let name = title(c, item);
            let padding = if c.liquid() { 7. } else { 2. };
            let text_width = (size - 2. * padding - 1.) * c.s;
            let job = text::LayoutJob {
                wrap: text::TextWrapping {
                    max_width: text_width,
                    max_rows: 2,
                    break_anywhere: false,
                    ..Default::default()
                },
                ..text::LayoutJob::simple(name, c.font(16.5, MED), c.ink(FG), text_width)
            };
            let text = c.p.layout_job(job);
            c.label(
                c.point(pos2(x + padding, cover.bottom() + 9.)),
                text,
                c.ink(FG),
            );
            if h.click {
                if c.inside(pb) && (self.page == Page::Discover || self.page == Page::Charts) {
                    self.waiting = Some(item.clone());
                    self.core.fetch(Query::Songs(item.clone()))
                } else {
                    self.go(Page::Tracks(item.clone()))
                }
            }
        }
        c.restore(clip)
    }
    fn play_list(&mut self, rows: &[Song], radio: bool) {
        if rows.is_empty() {
            self.core.notice("歌单里还没有歌曲");
            return;
        }
        let index = if !radio && self.core.prefs.order == crate::model::Order::Shuffle {
            rand::thread_rng().gen_range(0..rows.len())
        } else {
            0
        };
        self.core.play(rows.to_vec(), index, radio)
    }
    fn pick_list(&mut self, card: Card) {
        self.selected = Some(card);
        self.filter.clear();
        self.page_scroll.reset();
        self.flow = 0.;
        self.flow_target = 0;
    }
    fn rail_items(&mut self, c: &mut Canvas, b: Rect, rows: &[Card]) {
        let filter = norm(&self.rail_filter);
        let entries = rows
            .iter()
            .filter(|t| filter.is_empty() || norm(&title(c, t)).contains(&filter))
            .collect::<Vec<_>>();
        let y = self
            .rail_scroll
            .value(c, "rail", b, entries.len() as f32 * 48.);
        let clip = c.clip(b);
        for (i, card) in entries.into_iter().enumerate().skip((y / 48.) as usize) {
            let cell = r(
                b.left() + 1.,
                b.top() + i as f32 * 48. - y,
                b.width() - 7.,
                45.,
            );
            if cell.top() > b.bottom() {
                break;
            }
            let h = c.hit(("rail", i), cell);
            let selected = self
                .selected
                .as_ref()
                .is_some_and(|v| v.key() == card.key());
            if selected {
                c.surface(cell, 15., Material::Selected, white(27));
            } else {
                c.fill(cell, 15., white((h.hover * 15.) as u8));
            }
            let cover = square(cell.left() + 26., cell.center().y, 31.);
            if card.src == Source::Local || matches!(card.kind, Kind::Liked | Kind::Cloud) {
                badge(c, card.kind, cover)
            } else {
                let art = self.core.art.get(&card.cover, card.src);
                c.album(art.as_ref(), cover, 9.)
            }
            c.fit(
                &title(c, card),
                r(
                    cell.left() + 55.,
                    cell.top(),
                    cell.width() - 66.,
                    cell.height(),
                ),
                16.5,
                if selected { BOLD } else { TEXT },
                if selected { FG } else { white(203) },
                false,
            );
            if h.click {
                self.pick_list((*card).clone())
            }
            if h.right && card.src == Source::Local && card.kind == Kind::List {
                self.pick_list((*card).clone());
                self.prompt(Popup::EditList((*card).clone()));
                self.menu_input = card.name.clone();
            }
        }
        if rows.is_empty()
            || !filter.is_empty() && rows.iter().all(|v| !norm(&title(c, v)).contains(&filter))
        {
            c.mid(
                c.t("暂无歌单", "No playlists"),
                b.center().x,
                b.top() + 37.,
                15.,
                MED,
                DIM,
            )
        }
        c.restore(clip)
    }
    pub(super) fn lists(&mut self, c: &mut Canvas, b: Rect) {
        let src = self.core.src();
        let rail = r(b.left(), b.top(), 301., b.height());
        c.surface(rail, 24., Material::Pane, PANEL);
        let nav = rail.shrink(11.);
        let sw = nav.width() / 4.;
        c.surface(
            r(nav.left(), nav.top(), nav.width(), 37.),
            13.,
            Material::Inset,
            white(13),
        );
        for (i, name) in [
            c.t("创建", "Mine"),
            c.t("收藏", "Saved"),
            c.t("专辑", "Albums"),
            c.t("本地", "Local"),
        ]
        .into_iter()
        .enumerate()
        {
            let item = r(
                nav.left() + i as f32 * sw + 1.,
                nav.top() + 1.,
                sw - 2.,
                35.,
            );
            let h = c.hit(("category", i), item);
            let on = i == self.rail;
            let active = c.anim(("cat", i), on);
            if on && c.liquid() {
                c.surface(item, 12., Material::Selected, C::TRANSPARENT);
            } else {
                c.fill(item, 12., white((active * 30. + h.hover * 12.) as u8));
            }
            c.mid(
                name,
                item.center().x,
                item.center().y,
                if c.english { 13.5 } else { 15. },
                BOLD,
                mix(SOFT, FG, active),
            );
            if h.click && !on {
                self.rail = i;
                self.rail_filter.clear();
                self.rail_scroll.reset();
                self.selected = None;
                self.filter.clear();
                self.page_scroll.reset()
            }
        }
        let local = self.rail == 3;
        let field = r(
            nav.left(),
            nav.top() + 49.,
            nav.width() - if local { 42. } else { 0. },
            36.,
        );
        c.fill(field, 18., white(15));
        if c.field(
            "rail-search",
            field,
            &mut self.rail_filter,
            if self.rail == 2 {
                c.t("筛选专辑…", "Filter albums...")
            } else {
                c.t("筛选歌单…", "Filter playlists...")
            },
            true,
            false,
        )
        .changed
        {
            self.rail_scroll.reset()
        }
        if local
            && c.btn(
                "make-list",
                square(nav.right() - 18., field.center().y, 34.),
                Icon::Plus,
                19.,
                c.t("新建本地歌单", "New local playlist"),
            )
            .click
        {
            self.prompt(Popup::NewList(None))
        }
        let list = r(
            rail.left() + 4.,
            rail.top() + 106.,
            rail.width() - 8.,
            rail.height() - 121.,
        );
        let area = r(
            rail.right() + 25.,
            b.top(),
            b.width() - rail.width() - 25.,
            b.height(),
        );
        if !local && self.core.account(src).is_none() {
            let av = square(area.center().x, area.center().y - 84., 107.);
            c.image(&self.core.art.logo.tex, av, 24., C::WHITE);
            c.mid(
                c.t("登录后查看你的歌单", "Log in to see your playlists"),
                area.center().x,
                area.center().y + 10.,
                21.,
                BOLD,
                FG,
            );
            let button = center(area.center().x, area.center().y + 80., 180., 46.);
            if c.pill(
                "login-library",
                button,
                &format!(
                    "{} · {}",
                    c.t("登录", "Log in"),
                    deck::source_label(src, c.english)
                ),
                true,
            ) {
                self.core.show_login(src)
            }
            return;
        }
        let q = if local {
            Query::Library(Source::Local)
        } else if self.rail == 2 {
            Query::Albums(src)
        } else {
            Query::Library(src)
        };
        let rows = match self.core.state(&q) {
            PageState::Ready(d) => {
                if let PageData::Cards(cards) = d.as_ref() {
                    let mut v = cards
                        .iter()
                        .filter(|t| match self.rail {
                            0 => t.owned || matches!(t.kind, Kind::Cloud | Kind::Liked),
                            1 => !t.owned && !matches!(t.kind, Kind::Cloud | Kind::Liked),
                            _ => true,
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    if self.rail == 0 {
                        v.sort_by_key(|t| {
                            if t.kind == Kind::Cloud {
                                0
                            } else if t.kind == Kind::Liked {
                                1
                            } else {
                                2
                            }
                        })
                    }
                    v
                } else {
                    vec![]
                }
            }
            PageState::Error(e) => {
                self.message(c, area, &e, false, Some(q));
                return;
            }
            _ => {
                self.message(
                    c,
                    area,
                    c.t("正在载入歌单…", "Loading playlists..."),
                    true,
                    None,
                );
                return;
            }
        };
        if self
            .selected
            .as_ref()
            .is_none_or(|item| !rows.iter().any(|v| v.key() == item.key()))
        {
            if let Some(first) = rows
                .iter()
                .find(|v| v.kind == Kind::Liked && !local)
                .or_else(|| rows.first())
            {
                self.pick_list(first.clone())
            } else {
                self.selected = None
            }
        }
        self.rail_items(c, list, &rows);
        if let Some(mut selected) = self.selected.clone() {
            if let Some(card) = rows.iter().find(|v| v.key() == selected.key()) {
                selected = card.clone()
            }
            self.collection(c, area, Some(selected), false)
        } else {
            self.message(
                c,
                area,
                c.t("暂无内容", "No playlists here"),
                false,
                Some(q),
            )
        }
    }

    pub(super) fn tracks(&mut self, c: &mut Canvas, b: Rect) {
        let card = if let Page::Tracks(t) = &self.page {
            Some(t.clone())
        } else {
            None
        };
        self.collection(c, b, card, true)
    }
    fn collection(&mut self, c: &mut Canvas, b: Rect, card: Option<Card>, back: bool) {
        let queue = self.page == Page::Queue;
        let (name, q) = match (&self.page, &card) {
            (Page::Search(text), _) => (
                if c.english {
                    format!("Search “{text}”")
                } else {
                    format!("搜索「{text}」")
                },
                Some(Query::Search(self.core.src(), text.clone())),
            ),
            (_, Some(t)) => (title(c, t), Some(Query::Songs(t.clone()))),
            _ => (c.t("播放队列", "Now playing").to_owned(), None),
        };
        let state = if let Some(q) = &q {
            self.core.state(q)
        } else {
            if self
                .queue_cache
                .as_ref()
                .is_none_or(|(rev, _)| *rev != self.core.revision)
            {
                self.queue_cache = Some((
                    self.core.revision,
                    std::sync::Arc::new(PageData::Songs(self.core.lib.queue.clone())),
                ))
            }
            PageState::Ready(self.queue_cache.as_ref().unwrap().1.clone())
        };
        let songs = match &state {
            PageState::Ready(data) => {
                if let PageData::Songs(rows) | PageData::Suggestions(rows) = data.as_ref() {
                    rows.as_slice()
                } else {
                    &[]
                }
            }
            _ => &[],
        };
        let mut x = b.left();
        let top = b.top();
        if back {
            let btn = square(x + 18., top + 22., 38.);
            c.surface(btn, 19., Material::Button, PANEL);
            if c.btn("back-list", btn, Icon::Left, 18., c.t("返回", "Back"))
                .click
            {
                self.back();
                return;
            }
            x += 53.
        }
        let local = card
            .as_ref()
            .is_some_and(|t| t.src == Source::Local && t.kind == Kind::Local);
        let radio = card.as_ref().is_some_and(|t| t.kind == Kind::Fm);
        let header_h = if card.is_some() { 140. } else { 118. };
        if let Some(t) = &card {
            let cover = r(x, top, 129., 129.);
            let art = self
                .core
                .art
                .get(&t.cover, t.src)
                .or_else(|| songs.first().and_then(|s| self.art(s)));
            if art.is_none() && t.src == Source::Local {
                c.surface(cover, 16., Material::Pane, PANEL);
                badge(c, t.kind, cover.shrink(14.))
            } else {
                c.album(art.as_ref(), cover, 14.)
            }
            x += 154.
        }
        let sw = if c.english { 188. } else { 176. };
        let seg = r(b.right() - sw, top + 6., sw, 34.);
        c.surface(seg, 17., Material::Inset, PANEL);
        let fw = (b.width() * 0.284).clamp(173., 290.);
        let field = r(seg.left() - 15. - fw, top + 6., fw, 34.);
        let changed = c
            .field(
                "track-search",
                field,
                &mut self.filter,
                c.t("筛选当前列表…", "Filter this list..."),
                true,
                false,
            )
            .changed;
        if changed {
            self.page_scroll.reset();
            self.flow_target = 0;
            self.flow = 0.
        }
        for (i, label) in [c.t("列表", "List"), c.t("封面墙", "Covers")]
            .into_iter()
            .enumerate()
        {
            let rect = r(seg.left() + sw / 2. * i as f32, seg.top(), sw / 2., 34.);
            let h = c.hit(("cover-mode", i), rect);
            let selected = self.core.prefs.coverflow == (i == 1);
            if selected {
                c.surface(rect, 17., Material::Primary, ACCENT)
            } else if h.hover > 0. {
                c.fill(rect, 17., white((h.hover * 13.) as u8))
            }
            c.mid(
                label,
                rect.center().x,
                rect.center().y,
                15.5,
                MED,
                if selected { C::WHITE } else { SOFT },
            );
            if h.click && !selected {
                self.core.prefs.coverflow = i == 1;
                if i == 1 {
                    self.flow_target = songs
                        .iter()
                        .position(|s| {
                            self.core
                                .song
                                .as_ref()
                                .is_some_and(|t| t.src == s.src && t.id == s.id)
                        })
                        .unwrap_or(0);
                    self.flow = self.flow_target as f32
                } else {
                    self.page_scroll.goal = (self.flow_target as f32 * 60. - 185.).max(0.)
                }
            }
        }
        let header = r(x, top - 3., field.left() - x - 24., 42.);
        c.fit(&name, header, 30., DISPLAY, FG, false);
        let count = match &state {
            PageState::Loading => c.t("加载中…", "Loading...").into(),
            PageState::Error(_) => c.t("加载失败", "Unavailable").into(),
            PageState::Ready(data) if matches!(data.as_ref(), PageData::Suggestions(_)) => {
                if c.english {
                    format!(
                        "{} search suggestions · Full search unavailable",
                        songs.len()
                    )
                } else {
                    format!("{} 条搜索建议 · 完整搜索暂不可用", songs.len())
                }
            }
            _ => {
                if c.english {
                    format!("{} songs", songs.len())
                } else {
                    format!("{} 首歌曲", songs.len())
                }
            }
        };
        c.left(&count, x, top + 51., 15., BOLD, SOFT);
        let cy = top + if card.is_some() { 99. } else { 89. };
        let play_w = if c.english { 131. } else { 121. };
        let mut next = x;
        if !songs.is_empty() {
            let button = r(x, cy - 20., play_w, 40.);
            let h = c.hit("play-all", button);
            c.surface(
                button,
                20.,
                Material::Primary,
                mix(ACCENT, C::WHITE, h.hover * 0.14),
            );
            c.icon(Icon::Play, pos2(x + 23., cy), 16., C::WHITE);
            c.left(
                c.t("播放全部", "Play all"),
                x + 40.,
                cy,
                16.,
                BOLD,
                C::WHITE,
            );
            if h.click {
                self.play_list(songs, radio)
            }
            next = button.right() + 10.;
        }
        if local {
            for (i, label) in [
                c.t("添加音乐", "Add music"),
                c.t("导入文件夹", "Import folder"),
            ]
            .into_iter()
            .enumerate()
            {
                let w = c.width(label, 15., MED) + 34.;
                if c.pill(
                    ("local-import", i),
                    r(next, cy - 19., w, 38.),
                    label,
                    songs.is_empty() && i == 0,
                ) {
                    self.core.pick(i == 1)
                }
                next += w + 10.
            }
        } else if let Some(card) = card
            .as_ref()
            .filter(|c| c.src == Source::Local && c.kind == Kind::List)
        {
            if c.pill(
                "edit-local-list",
                r(next, cy - 19., 138., 38.),
                c.t("管理歌单", "Edit playlist"),
                false,
            ) {
                self.prompt(Popup::EditList(card.clone()));
                self.menu_input = card.name.clone();
            }
        } else if queue
            && !songs.is_empty()
            && !self.core.party.member()
            && c.pill(
                "clear-queue",
                r(next, cy - 19., 110., 38.),
                c.t("清空队列", "Clear"),
                false,
            )
        {
            self.prompt(Popup::ClearQueue)
        }
        let area = r(
            b.left(),
            b.top() + header_h,
            b.width(),
            b.height() - header_h,
        );
        let needle = norm(&self.filter);
        let mut indices =
            self.visible_songs
                .update(&state, songs, &needle, self.core.song.as_ref());
        if let Some((original, visible)) = self.visible_songs.location {
            let locate = r(b.right() - 100., cy - 17., 100., 34.);
            if c.pill("locate", locate, c.t("定位", "Locate"), false) {
                if visible.is_none() {
                    self.filter.clear();
                    indices = self
                        .visible_songs
                        .update(&state, songs, "", self.core.song.as_ref());
                }
                let idx = visible.unwrap_or(original);
                self.flow_target = idx;
                self.page_scroll.goal = (idx as f32 * 60. - area.height() * 0.38).max(0.)
            }
        }
        match state {
            PageState::Loading => {
                self.message(
                    c,
                    area,
                    c.t("正在载入歌曲…", "Loading songs..."),
                    true,
                    None,
                );
                return;
            }
            PageState::Error(ref e) => {
                self.message(c, area, e, false, q);
                return;
            }
            _ => {}
        }
        if indices.is_empty() {
            if local && songs.is_empty() {
                c.icon(Icon::Folder, area.center() - vec2(0., 45.), 58., DIM);
                c.mid(
                    c.t(
                        "拖放音频文件或文件夹到这里",
                        "Drop audio files or a folder here",
                    ),
                    area.center().x,
                    area.center().y + 20.,
                    20.,
                    BOLD,
                    FG,
                );
                c.mid(
                    "MP3  ·  FLAC  ·  WAV  ·  OGG  ·  M4A  ·  AAC",
                    area.center().x,
                    area.center().y + 58.,
                    14.,
                    TEXT,
                    DIM,
                )
            } else {
                self.message(
                    c,
                    area,
                    if queue && songs.is_empty() {
                        c.t("播放队列还是空的", "Nothing in the queue yet")
                    } else if needle.is_empty() && card.is_some() {
                        c.t("歌单里还没有歌曲", "No songs in this playlist")
                    } else {
                        c.t("没有找到相关歌曲", "No results")
                    },
                    false,
                    None,
                )
            }
            return;
        }
        if self.core.prefs.coverflow {
            self.coverflow(c, area, songs, &indices, radio)
        } else {
            self.table(
                c,
                area,
                songs,
                &indices,
                radio,
                card.as_ref().is_some_and(|t| t.kind == Kind::Album),
            )
        }
    }
    fn play_row(&mut self, rows: &[Song], i: usize, radio: bool) {
        if self.page == Page::Queue {
            self.core.queue_at(i)
        } else {
            self.core.play(rows.to_vec(), i, radio)
        }
    }
    fn table(
        &mut self,
        c: &mut Canvas,
        b: Rect,
        rows: &[Song],
        indices: &[usize],
        radio: bool,
        album_page: bool,
    ) {
        if c.liquid() {
            c.surface(b.expand(7.), 22., Material::Pane, C::TRANSPARENT);
        }
        let row_h = 60.;
        let head = 35.;
        let left = b.left();
        let header = b.top() + 15.;
        let show_album = !album_page && b.width() > 728.;
        let album_x = left + (b.width() - 20.) * 0.60;
        let title_x = left + 120.;
        let end = b.right() - 37.;
        c.left("#", left + 16., header, 14., BOLD, DIM);
        c.left(c.t("歌曲", "Song"), title_x - 8., header, 13.5, BOLD, DIM);
        if show_album {
            c.left(c.t("专辑", "Album"), album_x, header, 13.5, BOLD, DIM)
        }
        c.right(c.t("时长", "Time"), end, header, 13.5, BOLD, DIM);
        c.line(
            pos2(left, b.top() + 33.),
            pos2(b.right() - 20., b.top() + 33.),
            1.,
            white(13),
        );
        let area = r(left, b.top() + head, b.width(), b.height() - head);
        let offset = self
            .page_scroll
            .value(c, "songs", area, indices.len() as f32 * row_h + 8.);
        let clip = c.clip(area);
        let start = (offset / row_h).floor() as usize;
        for (j, &idx) in indices.iter().enumerate().skip(start) {
            let song = &rows[idx];
            let y = area.top() + 6. + j as f32 * row_h - offset;
            if y > area.bottom() {
                break;
            }
            let row = r(left, y, area.width() - 17., row_h - 4.);
            let selected = self
                .core
                .song
                .as_ref()
                .is_some_and(|t| t.src == song.src && t.id == song.id);
            let h = c.hit(("song", j), row);
            if selected {
                c.surface(row, 12., Material::Selected, alpha(ACCENT, 27));
                c.fill(r(left + 1., y + 14., 3., 28.), 1.5, c.ink(ACCENT))
            } else if h.hover > 0. {
                c.fill(row, 12., white((h.hover * 15.) as u8))
            }
            let cy = row.center().y;
            if h.over {
                c.icon(Icon::Play, pos2(left + 23., cy), 16., FG)
            } else if selected {
                for i in 0..4 {
                    let bar = if self.core.playing() {
                        7. + self.core.bands[i * 4] * 12.
                            + (c.time as f32 * 7. + i as f32 * 3.).sin() * 3.
                    } else {
                        6.
                    };
                    c.fill(
                        center(left + 15. + 5. * i as f32, cy, 2.8, bar),
                        1.4,
                        ACCENT,
                    )
                }
            } else {
                c.mid(&(j + 1).to_string(), left + 23., cy, 14., TEXT, DIM)
            }
            let cover = square(left + 83., cy, 43.);
            let art = self.art(song);
            c.album(art.as_ref(), cover, 8.);
            let title_w = if show_album {
                album_x - title_x - 24.
            } else {
                end - title_x - 83.
            };
            let by = r(title_x, cy + 1., title_w, 23.);
            let artist = song.artists.join(" / ");
            let name_rect = r(title_x, cy - 23., title_w, 25.);
            let artist_hit = song.src != Source::Local
                && !artist.is_empty()
                && c.inside(by)
                && c.mouse.x < title_x + c.width(&artist, 15., TEXT);
            c.fit(
                &song.title,
                name_rect,
                17.5,
                if selected { MED } else { TEXT },
                if selected { ACCENT } else { white(224) },
                false,
            );
            c.fit(
                if artist.is_empty() {
                    c.t("未知歌手", "Unknown artist")
                } else {
                    &artist
                },
                by,
                15.,
                TEXT,
                if artist_hit { FG } else { SOFT },
                false,
            );
            let album = r(album_x, cy - 16., (end - album_x - 108.).max(0.), 32.);
            let album_hit = show_album
                && c.inside(album)
                && !song.album.is_empty()
                && song.album_card().is_some();
            if show_album {
                c.fit(
                    if song.album.is_empty() {
                        "—"
                    } else {
                        &song.album
                    },
                    album,
                    16.,
                    TEXT,
                    if album_hit { FG } else { SOFT },
                    false,
                )
            }
            let more = square(end - 14., cy, 33.);
            if h.over {
                c.icon(Icon::More, more.center(), 19., FG)
            } else if song.ms == 0 {
                c.right("—", end, cy, 14., TEXT, DIM)
            } else {
                c.right(&fmt_ms(song.ms), end, cy, 14., TEXT, DIM)
            }
            if h.right || (h.click && c.inside(more)) {
                self.prompt(Popup::Menu {
                    song: song.clone(),
                    at: c.mouse,
                    index: (self.page == Page::Queue).then_some(idx),
                });
            } else if h.click {
                if artist_hit {
                    let mut cursor = title_x;
                    let mut index = 0;
                    for (n, name) in song.artists.iter().enumerate() {
                        cursor += c.width(name, 15., TEXT) + c.width(" / ", 15., TEXT);
                        index = n;
                        if cursor >= c.mouse.x {
                            break;
                        }
                    }
                    if let Some(artist) = song.artist_ref(index) {
                        self.go(Page::Artist(artist))
                    }
                } else if album_hit {
                    if let Some(card) = song.album_card() {
                        self.go(Page::Tracks(card))
                    }
                } else {
                    self.play_row(rows, idx, radio)
                }
            }
        }
        c.restore(clip)
    }

    fn coverflow(
        &mut self,
        c: &mut Canvas,
        b: Rect,
        rows: &[Song],
        indices: &[usize],
        radio: bool,
    ) {
        let cx = b.center().x;
        let size = (b.height() - 149.).min(b.width() * 0.36).clamp(160., 380.);
        let cy = b.center().y - 42.;
        let last = indices.len().saturating_sub(1);
        self.flow_target = self.flow_target.min(last);
        let wheel = if c.inside(b) {
            c.ui.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x)
        } else {
            0.
        };
        let arrow = if c.enabled && !c.ctx().wants_keyboard_input() {
            c.ui.input(|i| {
                if !i.modifiers.is_none() {
                    0.
                } else if i.key_pressed(Key::ArrowLeft) {
                    1.
                } else if i.key_pressed(Key::ArrowRight) {
                    -1.
                } else {
                    0.
                }
            })
        } else {
            0.
        };
        let input = wheel + arrow;
        if input.abs() > 0.1 {
            self.flow_target = (self.flow_target as isize - input.signum() as isize)
                .clamp(0, last as isize) as usize
        }
        let h = c.drag("coverflow", b);
        if h.start {
            self.flow_drag = c.mouse.x + self.flow * size * 0.44
        }
        if h.dragging {
            self.flow = ((self.flow_drag - c.mouse.x) / (size * 0.44)).clamp(0., last as f32);
            self.flow_target = self.flow.round() as usize
        } else {
            let delta = self.flow_target as f32 - self.flow;
            if delta.abs() > 9. {
                self.flow = self.flow_target as f32
            } else if delta.abs() > 0.001 {
                self.flow += delta * (1. - (-c.dt * 12.).exp());
                c.ctx().request_repaint()
            } else {
                self.flow = self.flow_target as f32
            }
        }
        let clip = c.clip(b);
        let mid = self.flow.round() as usize;
        let mut order = (mid.saturating_sub(6)..=(mid + 6).min(last)).collect::<Vec<_>>();
        order.sort_by(|a, b| {
            (*b as f32 - self.flow)
                .abs()
                .total_cmp(&(*a as f32 - self.flow).abs())
        });
        let mut over = None;
        for i in order {
            let d = i as f32 - self.flow;
            let dist = d.abs();
            let x = cx + d.signum() * size * (dist.min(1.) * 0.61 + (dist - 1.).max(0.) * 0.155);
            let s = size * (1. - dist.min(5.) * 0.149);
            let cover = square(x, cy, s);
            if !cover.intersects(b) {
                continue;
            }
            let song = &rows[indices[i]];
            let art = self.art(song);
            let shade = (1. - dist * 0.27).max(0.07);
            if dist < 1. {
                c.blur(cover.translate(vec2(0., 15.)), 22., 39., black(110))
            }
            let base = if c.liquid() {
                C::from_rgb(18, 33, 59)
            } else {
                BG
            };
            c.fill(cover, 21., base);
            c.album(art.as_ref(), cover, 21.);
            c.fill(cover, 21., alpha(base, ((1. - shade) * 255.) as u8));
            c.stroke(cover, 21., 0.9, white((shade * 24.) as u8));
            if c.inside(cover) {
                over = Some(i)
            }
        }
        c.restore(clip);
        let track = &rows[indices[mid.min(last)]];
        let below = cy + size / 2. + 27.;
        c.fit(
            &track.title,
            center(cx, below, b.width() - 55., 33.),
            22.,
            BOLD,
            FG,
            true,
        );
        c.fit(
            &track.artist(),
            center(cx, below + 28., b.width() - 55., 24.),
            16.5,
            TEXT,
            SOFT,
            true,
        );
        c.mid(
            &format!("{} / {}", mid + 1, indices.len()),
            cx,
            below + 52.,
            14.5,
            TEXT,
            DIM,
        );
        if let Some(i) = over {
            if h.click {
                if i == self.flow_target {
                    self.play_row(rows, indices[i], radio)
                } else {
                    self.flow_target = i
                }
            } else if h.right {
                self.prompt(Popup::Menu {
                    song: rows[indices[i]].clone(),
                    at: c.mouse,
                    index: (self.page == Page::Queue).then_some(indices[i]),
                })
            }
        }
        if c.enabled && !c.ctx().wants_keyboard_input() && c.ui.input(|i| i.key_pressed(Key::Enter))
        {
            self.play_row(rows, indices[self.flow_target], radio)
        }
    }
    pub(super) fn artist(&mut self, c: &mut Canvas, b: Rect, a: &ArtistRef) {
        let q = Query::Artist(a.clone());
        let back = square(b.left() + 18., b.top() + 22., 37.);
        c.surface(back, 19., Material::Button, PANEL);
        if c.btn("artist-back", back, Icon::Left, 18., c.t("返回", "Back"))
            .click
        {
            self.back();
            return;
        }
        match self.core.state(&q) {
            PageState::Ready(d) => {
                if let PageData::Artist(artist) = d.as_ref() {
                    let cover = r(b.left() + 61., b.top(), 143., 143.);
                    let art = self.core.art.get(&artist.image, a.src);
                    c.album(art.as_ref(), cover, 72.);
                    let x = cover.right() + 33.;
                    let y = b.top();
                    c.fit(
                        &artist.info.name,
                        r(x, y, b.right() - x - 32., 45.),
                        32.,
                        DISPLAY,
                        FG,
                        false,
                    );
                    let intro = artist
                        .intro
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    c.wrap(&intro, r(x, y + 53., b.right() - x - 32., 46.), 15.5, SOFT);
                    let yy = y + 125.;
                    let titles = if c.english {
                        [
                            format!("Top songs · {}", artist.songs.len()),
                            format!("Albums · {}", artist.albums.len()),
                        ]
                    } else {
                        [
                            format!("热门歌曲 · {}", artist.songs.len()),
                            format!("专辑 · {}", artist.albums.len()),
                        ]
                    };
                    for (i, t) in titles.iter().enumerate() {
                        let r = center(x + 83. + i as f32 * 172., yy, 165., 39.);
                        if c.pill(("artist-page", i), r, t, self.artist_albums == (i == 1)) {
                            self.artist_albums = i == 1;
                            self.page_scroll.reset()
                        }
                    }
                    if !artist.songs.is_empty()
                        && c.pill(
                            "artist-all",
                            center(b.right() - 70., yy, 140., 40.),
                            c.t("播放全部", "Play all"),
                            false,
                        )
                    {
                        self.play_list(&artist.songs, false)
                    }
                    let area = r(b.left(), b.top() + 171., b.width(), b.height() - 171.);
                    if self.artist_albums {
                        if artist.albums.is_empty() {
                            self.message(c, area, c.t("暂无专辑", "No albums"), false, None)
                        } else {
                            self.cover_grid(c, area, &artist.albums)
                        }
                    } else {
                        let all = (0..artist.songs.len()).collect::<Vec<_>>();
                        self.table(c, area, &artist.songs, &all, false, false)
                    }
                }
            }
            PageState::Error(e) => self.message(c, b, &e, false, Some(q)),
            _ => self.message(c, b, c.t("加载中…", "Loading..."), true, None),
        }
    }
}
