use super::*;
impl Client {
    pub(super) fn current(&self, n: u64) -> bool {
        self.generation.load(Ordering::Acquire) == n
    }
    pub fn playing(&self) -> bool {
        self.song.is_some() && !self.paused && !self.loading && self.error.is_empty()
    }
    pub fn duration(&self) -> u64 {
        self.song.as_ref().map_or(0, |s| s.ms)
    }
    pub fn position(&self) -> u64 {
        if self.external {
            return self
                .follower
                .as_ref()
                .and_then(|f| f.data.as_ref())
                .map_or(0, |d| d.position(self.prefs.media_offset));
        }
        if self.player.active() {
            self.player.position()
        } else {
            self.start_pos
        }
    }
    pub fn lyric_pos(&self) -> u64 {
        self.position()
            .saturating_add_signed(self.prefs.lyric_offset)
    }
    pub fn lyric_index(&self) -> Option<usize> {
        lyrics::active(&self.lines, self.lyric_pos())
    }
    pub fn percent(&self) -> f32 {
        self.progress.load(Ordering::Relaxed) as f32 / 1000.
    }
    pub fn key(&self) -> String {
        self.song.as_ref().map_or_else(String::new, Song::key)
    }
    pub fn tune(&self) -> &Tune {
        self.prefs
            .saved_tunes
            .get(&self.key())
            .unwrap_or(&self.prefs.tune)
    }
    pub fn set_tune(&mut self, mut t: Tune) {
        t.validate();
        let key = self.key();
        if let Some(x) = self.prefs.saved_tunes.get_mut(&key) {
            *x = t
        } else {
            self.prefs.tune = t
        }
    }
    pub fn remember_tune(&mut self, on: bool) {
        let k = self.key();
        if k.is_empty() {
            return;
        }
        if on {
            self.prefs.saved_tunes.insert(k, self.prefs.tune.clone());
        } else {
            self.prefs.saved_tunes.remove(&k);
        }
    }
    fn effective(&self) -> Tune {
        let mut t = self.tune().clone();
        if self.party.active() {
            t.speed = 1.
        }
        t
    }
    pub fn seek(&mut self, pos: u64) {
        let pos = pos.min(self.duration());
        if self.party.member() {
            self.request(Control::Seek(pos));
            return;
        }
        self.local_seek(pos)
    }
    fn local_seek(&mut self, pos: u64) {
        if self.external {
            if let Some(f) = &self.follower {
                f.send(system_media::Action::Seek(
                    pos.saturating_add_signed(-self.prefs.media_offset),
                ))
            }
        } else {
            self.start_pos = pos;
            self.player.seek(pos);
        }
    }
    pub fn stop(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.player.stop();
        self.song = None;
        self.lines.clear();
        self.loading = false;
        self.paused = true;
        self.preview = false;
        self.quality.clear();
        self.error.clear();
        self.skip_at = None;
        self.external = false;
        self.start_pos = 0;
        self.radio = false;
        self.radio_fetch = false;
    }
    fn request(&mut self, c: Control) {
        if let Err(e) = self.party.request(c) {
            self.notice(e.to_string())
        }
    }
    fn paused(&mut self, paused: bool) {
        self.paused = paused;
        self.player.pause(paused)
    }
    pub fn toggle(&mut self) {
        if self.party.member() {
            self.request(if self.paused {
                Control::Resume
            } else {
                Control::Pause
            });
            return;
        }
        if self.external {
            if let Some(f) = &self.follower {
                f.send(system_media::Action::Toggle)
            }
            return;
        }
        if self.loading || self.player.active() {
            self.paused(!self.paused)
        } else if !self.lib.queue.is_empty() {
            self.failures = 0;
            self.begin(self.lib.index, 0, false)
        } else if !self.lib.local.is_empty() {
            self.play(self.lib.local.clone(), 0, false)
        } else {
            self.pick(false)
        }
    }
    pub fn play(&mut self, mut rows: Vec<Song>, index: usize, radio: bool) {
        if rows.is_empty() || index >= rows.len() {
            return;
        }
        if self.party.member() {
            rows.rotate_left(index);
            self.request(Control::Play(rows));
            return;
        }
        if self.party.active() && (rows[index].cloud || rows[index].src == Source::Local) {
            self.notice("请先离开房间再播放本地或云盘歌曲");
            return;
        }
        let src = rows[index].src;
        if src != Source::Local && self.account(src).is_none() {
            self.show_login(src);
            self.notice("请先连接该音源的音乐库，再选择歌曲播放");
            return;
        }
        let mut index = index;
        if self.party.active() {
            let key = rows[index].key();
            rows.retain(|s| s.src != Source::Local && !s.cloud);
            index = rows.iter().position(|v| v.key() == key).unwrap_or_default()
        }
        self.lib.queue = rows;
        self.radio = radio;
        self.up_next.clear();
        self.failures = 0;
        self.begin(index, 0, false)
    }
    pub fn queue_at(&mut self, index: usize) {
        if self.party.member() {
            if let Some(s) = self.lib.queue.get(index) {
                self.request(Control::Play(vec![s.clone()]))
            }
            return;
        }
        self.failures = 0;
        self.begin(index, 0, false);
    }
    pub fn enqueue(&mut self, s: Song, next: bool) {
        if self.external {
            self.notice("请先退出跟随其他播放器模式");
            return;
        }
        if self.party.member() {
            self.notice("房间里的播放队列由房主管理");
            return;
        }
        if self.party.active() && (s.src == Source::Local || s.cloud) {
            self.notice("一起听歌仅支持公开的在线歌曲");
            return;
        }
        if self.song.is_none() || self.lib.index >= self.lib.queue.len() {
            self.play(vec![s], 0, false);
            return;
        }
        let same = |v: &Song| v.id == s.id && v.src == s.src;
        if same(&self.lib.queue[self.lib.index]) || !next && self.lib.queue.iter().any(same) {
            self.notice("歌曲已在播放队列中");
            return;
        }
        if next {
            let removed = self.lib.queue[..self.lib.index]
                .iter()
                .filter(|v| same(v))
                .count();
            self.lib.queue.retain(|v| !same(v));
            self.lib.index -= removed;
            let key = s.key();
            self.up_next.retain(|k| *k != key);
            self.up_next.push(key);
            self.lib.queue.insert(self.lib.index + 1, s);
            self.notice("已设为下一首")
        } else {
            self.lib.queue.push(s);
            self.notice("已添加到播放队列")
        }
        self.dirty()
    }
    pub fn remove_queue(&mut self, i: usize) {
        if self.party.member() || i >= self.lib.queue.len() {
            return;
        }
        let old = self.lib.index;
        let removed = self.lib.queue.remove(i).key();
        self.up_next.retain(|k| *k != removed);
        if self.lib.queue.is_empty() {
            self.lib.index = 0;
            self.stop()
        } else if i < old {
            self.lib.index -= 1
        } else if i == old {
            let index = i % self.lib.queue.len();
            self.lib.index = index;
            if self.song.is_some() && !self.external {
                self.begin(index, 0, self.paused)
            }
        }
        self.dirty()
    }
    pub fn clear_queue(&mut self) {
        if self.party.member() {
            return;
        }
        self.lib.queue.clear();
        self.lib.index = 0;
        self.up_next.clear();
        self.stop();
        self.dirty()
    }
    pub fn advance(&mut self, next: bool) {
        if self.party.member() {
            self.request(if next { Control::Next } else { Control::Prev });
            return;
        }
        if self.external {
            if let Some(f) = &self.follower {
                f.send(if next {
                    system_media::Action::Next
                } else {
                    system_media::Action::Prev
                })
            }
            return;
        }
        if !next && self.position() > 3000 && self.player.active() {
            self.local_seek(0);
            return;
        }
        self.failures = 0;
        self.step(next, false)
    }
    fn step(&mut self, next: bool, ended: bool) {
        if let Some(to) = self.next_index(next, ended) {
            self.begin(to, 0, false)
        }
    }
    pub(super) fn next_index(&self, next: bool, ended: bool) -> Option<usize> {
        let len = self.lib.queue.len();
        if len == 0 {
            return None;
        }
        let i = self.lib.index.min(len - 1);
        if !next {
            return Some((i + len - 1) % len);
        }
        if self.prefs.order == Order::Single && ended {
            return Some(i);
        }
        if self.prefs.order == Order::Shuffle && !self.radio && len > 1 {
            for forced in self.up_next.iter().rev() {
                if let Some(index) = self.lib.queue.iter().position(|s| s.key() == *forced) {
                    if index != i {
                        return Some(index);
                    }
                }
            }
            return Some((i + rand::thread_rng().gen_range(1..len)) % len);
        }
        Some((i + 1) % len)
    }
    pub fn quality_level(&self) -> usize {
        match self.quality.as_str() {
            "FLAC" => 2,
            "320K" | "256K" => 1,
            "128K" | "96K" | "192K" => 0,
            _ => self.quality_override.unwrap_or(self.prefs.quality),
        }
    }
    pub fn select_output(&mut self, device: String) {
        self.prefs.device_name = device;
        if self.player.active() {
            self.player.select_device(&self.prefs.device_name);
        } else if !self.loading && !self.error.is_empty() {
            // Startup may have failed before we could create an output.
            self.reload_audio();
        }
    }
    pub fn reload_audio(&mut self) {
        if self.external || self.song.is_none() {
            return;
        }
        self.begin(self.lib.index, self.position(), self.paused)
    }
    fn begin(&mut self, idx: usize, pos: u64, paused: bool) {
        let Some(song) = self.lib.queue.get(idx).cloned() else {
            return;
        };
        let key = song.key();
        self.up_next.retain(|s| *s != key);
        if key != self.key() {
            self.quality_override = None
        }
        if self.party.active() && (song.cloud || song.src == Source::Local) {
            self.notice("本地和云盘歌曲不能在房间中分享");
            return;
        }
        self.player.stop();
        self.error.clear();
        self.skip_at = None;
        self.preview = false;
        self.quality.clear();
        self.start_pos = pos;
        self.loading = true;
        self.paused = paused;
        self.external = false;
        self.song = Some(song.clone());
        self.lines.clear();
        self.lib.index = idx;
        self.dirty();
        self.radio_fetch = false;
        let n = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.progress = Arc::new(AtomicUsize::new(0));
        let progress = self.progress.clone();
        let gen = self.generation.clone();
        let api = self.api(song.src);
        let lyric_api = api.clone();
        let t = song.clone();
        let root = self.data.root.join("covers");
        let quality = self.quality_override.unwrap_or(self.prefs.quality);
        self.submit(true, move || {
            let active = || gen.load(Ordering::Acquire) == n;
            let load = || -> Result<Box<audio::Prepared>> {
                anyhow::ensure!(active(), "已取消");
                let media = if song.src == Source::Local {
                    None
                } else {
                    let stream = api.stream(&song, quality)?;
                    anyhow::ensure!(active(), "已取消");
                    let bytes = api
                        .http
                        .download(&stream.url, song.src, false, |len, all| {
                            progress.store(
                                (len * 1000).checked_div(all).unwrap_or(0).min(1000),
                                Ordering::Relaxed,
                            );
                            active()
                        })?;
                    Some((stream, bytes))
                };
                anyhow::ensure!(active(), "已取消");
                Ok(Box::new(audio::prepare(song, media, &root, active)?))
            };
            Msg::Track(n, load().map_err(|e| e.to_string()))
        });
        let current = self.generation.clone();
        self.submit(false, move || {
            let lines = if current.load(Ordering::Acquire) == n {
                lyric_api.lyrics(&t).unwrap_or_default()
            } else {
                vec![]
            };
            Msg::Lyrics(n, lines)
        });
    }
    pub(super) fn ready(&mut self, data: Reply<Box<audio::Prepared>>) {
        self.loading = false;
        let mut t = match data {
            Ok(v) => *v,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        self.preview = t.preview;
        self.quality = t.quality.clone();
        if self.lines.is_empty() {
            self.lines = std::mem::take(&mut t.embedded)
        }
        if self.party.member() {
            if let Some((s, at)) = &self.party.remote {
                self.start_pos = s.position(*at);
                self.paused = !s.playing;
            }
        }
        if t.song.ms > 0 && self.start_pos >= t.song.ms {
            self.start_pos = 0
        }
        let song = t.song.clone();
        self.song = Some(song.clone());
        if let Err(e) = self.player.start(
            t,
            &self.prefs,
            &self.effective(),
            self.start_pos,
            self.paused,
        ) {
            self.loading = false;
            self.error = e.to_string();
            self.paused = true;
            self.notice(e.to_string());
            self.party.report(true);
            return;
        }
        self.failures = 0;
        self.party.report(self.preview);
        if !self.preview {
            if let Some(t) = self.lib.queue.get_mut(self.lib.index) {
                *t = song.clone()
            }
        }
        let key = song.key();
        self.lib.history.retain(|v| v.key() != key);
        if !song.cloud {
            self.lib.history.insert(
                0,
                self.lib.queue.get(self.lib.index).cloned().unwrap_or(song),
            );
            self.lib.history.truncate(300)
        }
        self.local_changed();
        if self.preview {
            self.notice("当前音源仅提供试听片段")
        }
    }
    fn fail(&mut self, e: String) {
        self.player.stop();
        self.loading = false;
        self.paused = true;
        self.error = e.clone();
        self.failures += 1;
        self.party.report(true);
        if !self.party.member()
            && self.failures < self.lib.queue.len().min(4)
            && self.prefs.order != Order::Single
        {
            self.skip_at = Some(Instant::now() + Duration::from_millis(2600));
            self.notice(format!("{e} · 即将播放下一首"))
        } else {
            self.notice(e)
        }
    }
    pub(super) fn tick_player(&mut self) {
        if let Some(message) = self.player.device_notice() {
            self.notice(message);
        }
        if let Some(e) = self.player.error() {
            self.fail(e);
            return;
        }
        if self.skip_at.is_some_and(|t| t < Instant::now()) && self.login.is_none() {
            self.skip_at = None;
            self.step(true, false)
        }
        if self.player.ended() {
            if self.party.member() {
                self.paused(true)
            } else {
                self.step(true, true)
            }
        }
        if self.radio
            && self.player.active()
            && !self.radio_fetch
            && self.lib.index + 2 >= self.lib.queue.len()
        {
            let api = self.api(Source::Netease);
            let n = self.generation.load(Ordering::Relaxed);
            self.radio_fetch = true;
            self.submit(false, move || {
                let q = Query::Songs(Card::special(Source::Netease, Kind::Fm, "私人 FM"));
                Msg::Radio(
                    n,
                    if let Ok(PageData::Songs(rows)) = api.query(&q) {
                        rows
                    } else {
                        vec![]
                    },
                )
            })
        }
        if self.player.active() {
            self.player
                .update(self.prefs.volume, self.prefs.normalize, &self.effective());
            self.bands = if self.prefs.visualizer {
                self.player.spectrum()
            } else {
                [0.; audio::BANDS]
            };
        } else {
            self.bands.fill(0.)
        }
    }
    pub(super) fn tick_media(&mut self) {
        if !self.prefs.system_media {
            self.follower = None;
            if self.external {
                self.stop()
            }
            return;
        }
        let follower = self.follower.get_or_insert_with(Follower::start);
        let changed = match follower.poll() {
            Ok(c) => c,
            Err(()) => {
                self.prefs.system_media = false;
                self.notice("当前系统无法读取媒体会话");
                return;
            }
        };
        if !self.external && self.song.is_some() || self.party.active() {
            return;
        }
        let Some(info) = follower.data.clone() else {
            if self.external {
                self.stop()
            }
            return;
        };
        self.paused = !info.playing;
        if !changed && self.external {
            return;
        }
        self.external = true;
        self.system_id += 1;
        let src = self.src();
        self.song = Some(Song {
            src,
            id: format!("smtc:{}", self.system_id),
            title: info.title.clone(),
            artists: vec![info.artist.clone()],
            ms: info.duration,
            ..Default::default()
        });
        self.lines.clear();
        let api = self.api(src);
        let n = self.system_id;
        self.submit(false, move || {
            let search = Query::Search(
                src,
                format!("{} {}", info.title, info.artist)
                    .chars()
                    .take(150)
                    .collect(),
            );
            let mut found = if let Ok(PageData::Songs(rows) | PageData::Suggestions(rows)) =
                api.query(&search)
            {
                system_media::best_match(&info, rows)
            } else {
                None
            };
            let lines = if let Some(s) = &mut found {
                if info.duration > 0 {
                    s.ms = info.duration
                }
                api.lyrics(s).unwrap_or_default()
            } else {
                vec![]
            };
            Msg::External(n, found, lines)
        });
    }
    pub fn resync(&mut self) {
        self.sync_at = Instant::now() - Duration::from_secs(2);
        if self.party.member() {
            self.stop()
        }
    }
    pub(super) fn tick_party(&mut self) {
        let controls = self.party.poll();
        if self.last_party != self.party.role {
            if self.party.active() && self.before_room.is_none() {
                self.before_room = Some((self.lib.queue.clone(), self.lib.index));
                self.radio = false;
                self.radio_fetch = false;
                if self.party.member() {
                    self.stop();
                    self.lib.queue.clear();
                    self.lib.index = 0
                } else {
                    if self.external
                        || self
                            .song
                            .as_ref()
                            .is_some_and(|s| s.src == Source::Local || s.cloud)
                    {
                        self.stop()
                    }
                    let key = self.key();
                    self.lib
                        .queue
                        .retain(|s| s.src != Source::Local && !s.cloud);
                    self.lib.index = self
                        .lib
                        .queue
                        .iter()
                        .position(|s| s.key() == key)
                        .unwrap_or(0);
                }
            } else if !self.party.active() {
                if let Some((queue, index)) = self.before_room.take() {
                    let key = self.key();
                    let same = queue.iter().position(|s| s.key() == key);
                    if self.last_party == Role::Member || same.is_none() {
                        self.stop()
                    }
                    self.lib.queue = queue;
                    self.lib.index = if self.last_party == Role::Host {
                        same.unwrap_or(index)
                    } else {
                        index
                    };
                }
            }
            self.up_next.clear();
            self.dirty();
            self.last_party = self.party.role;
        }
        if self.party.role == Role::Host {
            for c in controls {
                match c {
                    Control::Play(list) => self.play(list, 0, false),
                    Control::Next => self.advance(true),
                    Control::Prev => self.advance(false),
                    Control::Seek(ms) => self.seek(ms),
                    Control::Pause => self.paused(true),
                    Control::Resume => self.paused(false),
                }
            }
            self.party
                .sync(self.song.as_ref(), self.position(), self.playing())
        } else if self.party.member() && self.sync_at.elapsed() > Duration::from_millis(250) {
            self.sync_at = Instant::now();
            if let Some((remote, at)) = self.party.remote.clone() {
                let pos = remote.position(at);
                let Some(song) = remote.song else {
                    if self.song.is_some() {
                        self.stop()
                    }
                    return;
                };
                if self.key() != song.key() {
                    self.lib.queue = vec![song];
                    self.lib.index = 0;
                    self.begin(0, pos, !remote.playing)
                } else if self.player.active() {
                    if self.preview && pos >= self.duration() {
                        self.paused(true);
                        return;
                    }
                    if self.position().abs_diff(pos) > 650 {
                        self.local_seek(if self.duration() > 0 {
                            pos.min(self.duration())
                        } else {
                            pos
                        })
                    }
                    if self.paused == remote.playing {
                        self.paused(!remote.playing)
                    }
                }
            }
        }
    }
}
