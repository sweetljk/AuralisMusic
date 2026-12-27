use super::*;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

fn directory_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(target_os = "linux")]
    {
        meta.is_symlink()
    }
}

impl Client {
    pub fn state(&mut self, q: &Query) -> PageState {
        self.fetch(q.clone());
        if let Some(item) = self.pages.get_mut(q) {
            item.last = Instant::now();
            item.view.clone()
        } else {
            PageState::Loading
        }
    }
    pub fn data_for(&self, q: &Query) -> Option<&PageData> {
        match &self.pages.get(q)?.view {
            PageState::Ready(p) => Some(p),
            _ => None,
        }
    }
    pub fn cards(&self, q: &Query) -> &[Card] {
        if let Some(PageData::Cards(c)) = self.data_for(q) {
            c
        } else {
            &[]
        }
    }
    pub fn refresh(&mut self, q: Query) {
        self.pages.remove(&q);
        self.fetch(q)
    }
    pub fn fetch(&mut self, q: Query) {
        if self.pages.contains_key(&q) {
            return;
        }
        if self.pages.len() > 52 {
            if let Some(item) = self
                .pages
                .iter()
                .filter(|(q, _)| {
                    matches!(q, Query::Artist(_) | Query::Songs(_) | Query::Search(..))
                })
                .min_by_key(|v| v.1.last)
                .map(|(q, _)| q.clone())
            {
                self.pages.remove(&item);
            }
        }
        self.serial += 1;
        let seq = self.serial;
        self.pages.insert(
            q.clone(),
            Cached {
                seq,
                view: PageState::Loading,
                last: Instant::now(),
            },
        );
        let src = q.src();
        if src == Source::Local {
            let d = if let Query::Songs(c) = &q {
                PageData::Songs(self.local_songs(c).to_vec())
            } else {
                PageData::Cards(self.local_cards())
            };
            return self.page_result(seq, q, Ok(d));
        }
        let api = self.api(src);
        self.submit(false, move || {
            let result = api.query(&q).map_err(|e| e.to_string());
            Msg::Page(seq, q, result)
        })
    }
    pub(super) fn page_result(&mut self, n: u64, q: Query, r: Reply<PageData>) {
        let Some(c) = self.pages.get_mut(&q) else {
            return;
        };
        if c.seq != n {
            return;
        }
        c.view = match r {
            Ok(PageData::Likes(ids)) => {
                let prefix = format!("{}:", q.src().key());
                self.likes.retain(|id| !id.starts_with(&prefix));
                self.likes
                    .extend(ids.iter().map(|id| format!("{prefix}{id}")));
                PageState::Ready(Arc::new(PageData::Likes(ids)))
            }
            Ok(d) => PageState::Ready(Arc::new(d)),
            Err(e) => PageState::Error(e),
        };
    }
    pub fn search(&mut self, s: &str) -> Option<Query> {
        let query = s.trim();
        if query.is_empty() {
            return None;
        }
        let query = query.chars().take(140).collect::<String>();
        self.lib.recent_searches.retain(|v| v != &query);
        self.lib.recent_searches.insert(0, query.clone());
        self.lib.recent_searches.truncate(12);
        self.dirty();
        let q = Query::Search(self.src(), query);
        self.refresh(q.clone());
        Some(q)
    }
    pub fn liked(&self, s: &Song) -> bool {
        if s.src == Source::Local {
            self.lib.liked.iter().any(|v| v.id == s.id)
        } else {
            self.likes.contains(&s.key())
        }
    }
    pub fn toggle_like(&mut self, s: Song) {
        let on = !self.liked(&s);
        if s.src == Source::Local {
            self.lib.liked.retain(|v| v.id != s.id);
            if on {
                self.lib.liked.insert(0, s)
            }
            self.local_changed();
        } else if s.src == Source::Qq {
            self.notice("请在 QQ 音乐中管理红心歌曲")
        } else if self.account(s.src).is_none() {
            self.show_login(s.src)
        } else if self.pending_likes.insert(s.key()) {
            let api = self.api(s.src);
            let n = self.version(s.src);
            self.submit(false, move || {
                let r = api.like(&s, on).map_err(|e| e.to_string());
                Msg::Liked(n, s, on, r)
            })
        }
    }
    pub fn add(&mut self, s: Song, c: Card) {
        if c.src == Source::Local {
            if let Some(list) = self.lib.playlists.get_mut(&c.id) {
                if list.iter().any(|v| v.key() == s.key()) {
                    self.notice("这首歌已在歌单中");
                    return;
                }
                list.push(s);
                self.notice(format!("已添加到「{}」", c.name));
                self.local_changed()
            }
        } else {
            let api = self.api(s.src);
            let n = self.version(s.src);
            self.submit(false, move || {
                let r = api.add(&s, &c).map_err(|e| e.to_string());
                Msg::Added(n, c, r)
            })
        }
    }
    pub fn local_cards(&self) -> Vec<Card> {
        let make = |kind: Kind, name: &str, id: &str, songs: &[Song]| Card {
            src: Source::Local,
            kind,
            id: id.to_owned(),
            name: name.to_owned(),
            count: songs.len(),
            cover: songs
                .iter()
                .find(|v| !v.cover.is_empty())
                .map(|s| s.cover.clone())
                .unwrap_or_default(),
            owned: true,
            ..Default::default()
        };
        let mut cards = vec![
            make(Kind::Local, "本地音乐", "files", &self.lib.local),
            make(Kind::Liked, "我喜欢", "favorites", &self.lib.liked),
            make(Kind::History, "最近播放", "history", &self.lib.history),
        ];
        for (name, items) in &self.lib.playlists {
            cards.push(make(Kind::List, name, name, items))
        }
        cards
    }
    fn local_songs(&self, c: &Card) -> &[Song] {
        match c.kind {
            Kind::Local => &self.lib.local,
            Kind::Liked => &self.lib.liked,
            Kind::History => &self.lib.history,
            Kind::List => self
                .lib
                .playlists
                .get(&c.id)
                .map(|s| s.as_slice())
                .unwrap_or_default(),
            _ => &[],
        }
    }
    pub(super) fn local_changed(&mut self) {
        self.pages.retain(|q, _| q.src() != Source::Local);
        self.dirty()
    }
    pub fn create_list(&mut self, name: &str) -> Option<Card> {
        let name = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect::<String>();
        if name.is_empty() {
            self.notice("请输入歌单名称");
            return None;
        }
        if self.lib.playlists.contains_key(&name) {
            self.notice("已有同名歌单");
            return None;
        }
        self.lib.playlists.insert(name.clone(), vec![]);
        self.local_changed();
        self.local_cards()
            .into_iter()
            .find(|c| c.kind == Kind::List && c.id == name)
    }
    pub fn rename_list(&mut self, c: &Card, name: &str) -> Option<Card> {
        if c.src != Source::Local || c.kind != Kind::List || !self.lib.playlists.contains_key(&c.id)
        {
            return None;
        }
        if c.id == name.trim() {
            return Some(c.clone());
        }
        let updated = self.create_list(name)?;
        if let Some(rows) = self.lib.playlists.remove(&c.id) {
            self.lib.playlists.insert(updated.id.clone(), rows);
        }
        self.local_changed();
        self.local_cards()
            .into_iter()
            .find(|v| v.key() == updated.key())
    }
    pub fn delete_list(&mut self, c: &Card) {
        if c.src == Source::Local
            && c.kind == Kind::List
            && self.lib.playlists.remove(&c.id).is_some()
        {
            self.local_changed();
            self.notice("已删除本地歌单，音频文件已保留");
        }
    }
    pub fn remove_local(&mut self, c: &Card, s: &Song) {
        if c.src != Source::Local {
            return;
        }
        let key = s.key();
        let keep = |v: &Song| v.key() != key;
        match c.kind {
            Kind::Local => self.lib.local.retain(keep),
            Kind::History => self.lib.history.retain(keep),
            Kind::Liked => self.lib.liked.retain(keep),
            Kind::List => {
                if let Some(a) = self.lib.playlists.get_mut(&c.id) {
                    a.retain(keep)
                }
            }
            _ => return,
        }
        self.local_changed();
        self.notice("已从列表移除")
    }
    pub fn pick(&mut self, folder: bool) {
        if self.picking_files {
            return;
        }
        self.picking_files = true;
        // Release global grabs (notably Ctrl+L) while the native file
        // chooser owns the keyboard. Cancellation returns Msg::Files too.
        self.ctx.request_repaint();
        self.submit(true, move || {
            let dialog = rfd::FileDialog::new();
            let paths = if folder {
                dialog.pick_folder().into_iter().collect()
            } else {
                dialog
                    .add_filter("音频", audio::EXTENSIONS)
                    .pick_files()
                    .unwrap_or_default()
            };
            Msg::Files(paths)
        })
    }
    pub fn import(&mut self, paths: Vec<PathBuf>, play: bool) {
        if paths.is_empty() {
            return;
        }
        if self.importing {
            self.notice("正在导入音乐，请稍候");
            return;
        }
        self.importing = true;
        let root = self.data.root.join("covers");
        self.submit(true, move || {
            fn scan(p: PathBuf, files: &mut Vec<PathBuf>, level: usize) {
                if files.len() >= 20000 || level > 24 {
                    return;
                }
                if p.is_file() {
                    if audio::supported(&p) {
                        files.push(p)
                    }
                    return;
                }
                if level > 0 && p.symlink_metadata().is_ok_and(|v| directory_link(&v)) {
                    return;
                }
                if let Ok(entries) = std::fs::read_dir(&p) {
                    let mut entries = entries.flatten().map(|e| e.path()).collect::<Vec<_>>();
                    entries.sort();
                    for v in entries {
                        scan(v, files, level + 1)
                    }
                }
            }
            let mut files = vec![];
            for p in paths {
                // Preserve command-line imports when the player is later opened
                // from a different directory. Resolve before deduplication.
                if let Ok(path) = std::path::absolute(p) {
                    scan(path, &mut files, 0)
                }
            }
            let mut seen = HashSet::new();
            let mut rows = vec![];
            let mut failed = 0;
            for file in files {
                if !seen.insert(file.clone()) {
                    continue;
                }
                match audio::inspect(&file, &root) {
                    Ok(song) => rows.push(song),
                    Err(_) => failed += 1,
                }
            }
            Msg::Import(rows, play, failed)
        })
    }
    pub(super) fn imported(&mut self, rows: Vec<Song>, play: bool, failed: usize) {
        self.importing = false;
        if rows.is_empty() {
            self.notice("未找到支持的音频文件");
            return;
        }
        let mut indices = self
            .lib
            .local
            .iter()
            .enumerate()
            .map(|(i, v)| (v.id.clone(), i))
            .collect::<HashMap<_, _>>();
        for s in &rows {
            if let Some(&index) = indices.get(&s.id) {
                self.lib.local[index] = s.clone()
            } else {
                indices.insert(s.id.clone(), self.lib.local.len());
                self.lib.local.push(s.clone())
            }
        }
        self.local_changed();
        let note = if failed == 0 {
            format!("已载入 {} 首本地音乐", rows.len())
        } else {
            format!("已载入 {} 首，跳过 {failed} 个无法解码的文件", rows.len())
        };
        self.notice(note);
        if play {
            self.play(rows, 0, false)
        }
    }
}
pub fn share_url(s: &Song) -> Option<String> {
    if s.cloud || s.id.len() > 64 || !s.id.bytes().all(|v| v.is_ascii_alphanumeric()) {
        return None;
    }
    Some(match s.src {
        Source::Netease => format!("https://music.163.com/song?id={}", s.id),
        Source::Qq => format!("https://y.qq.com/n/ryqq/songDetail/{}", s.id),
        Source::Kugou => format!("https://www.kugou.com/song/#hash={}", s.id),
        Source::Local => return None,
    })
}
