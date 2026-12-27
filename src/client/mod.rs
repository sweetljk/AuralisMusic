//! Application state. Every UI update is nonblocking. Song and library
//! requests carry generation numbers so old work cannot replace a new view.
mod library;
mod playback;
use crate::{
    art::Artwork,
    audio::{self, Player},
    lyrics::{self, Lyrics},
    model::*,
    party::{Control, Party, Role},
    provider::{Api, Http, Login, LoginEvent},
    store::Store,
    system_media::{self, Follower},
};
use anyhow::Result;
use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui::{Context, TextureHandle};
pub use library::share_url;
use rand::Rng;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

type Task = Box<dyn FnOnce() + Send>;
type Reply<T> = std::result::Result<T, String>;
enum Msg {
    Page(u64, Query, Reply<PageData>),
    Profile(u64, Source, Reply<Box<Account>>),
    Track(u64, Reply<Box<audio::Prepared>>),
    Lyrics(u64, Lyrics),
    Liked(u64, Song, bool, Reply<()>),
    Added(u64, Card, Reply<()>),
    Import(Vec<Song>, bool, usize),
    Files(Vec<PathBuf>),
    External(u64, Option<Song>, Lyrics),
    Devices(Vec<String>),
    Radio(u64, Vec<Song>),
}
pub enum LoginState {
    Loading,
    Waiting,
    Scanned,
    Expired,
    Error(String),
}
pub struct Slot {
    rx: Receiver<LoginEvent>,
    pub qr: Option<TextureHandle>,
    pub state: LoginState,
}
pub struct LoginBox {
    pub src: Source,
    pub slots: Vec<Slot>,
    cancel: Arc<AtomicBool>,
}
impl Drop for LoginBox {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
#[derive(Clone)]
pub enum PageState {
    Loading,
    Ready(Arc<PageData>),
    Error(String),
}
struct Cached {
    seq: u64,
    view: PageState,
    last: Instant,
}
pub struct Toast {
    pub text: String,
    pub start: Instant,
}
pub struct Client {
    pub prefs: Settings,
    pub lib: Library,
    pub art: Artwork,
    pub party: Party,
    pub login: Option<LoginBox>,
    pub toast: Option<Toast>,
    pub devices: Vec<String>,
    pub song: Option<Song>,
    pub lines: Lyrics,
    pub paused: bool,
    pub loading: bool,
    pub preview: bool,
    pub quality_override: Option<usize>,
    pub quality: String,
    pub error: String,
    pub bands: [f32; audio::BANDS],
    pub importing: bool,
    pub picking_files: bool,
    pub external: bool,
    pub revision: u64,
    pub data: Store,
    ctx: Context,
    http: Http,
    device: Device,
    accounts: BTreeMap<Source, Account>,
    versions: BTreeMap<Source, u64>,
    pages: HashMap<Query, Cached>,
    serial: u64,
    likes: HashSet<String>,
    pending_likes: HashSet<String>,
    jobs: Sender<Task>,
    urgent: Sender<Task>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    before_room: Option<(Vec<Song>, usize)>,
    player: Player,
    generation: Arc<AtomicU64>,
    progress: Arc<AtomicUsize>,
    start_pos: u64,
    failures: usize,
    skip_at: Option<Instant>,
    follower: Option<Follower>,
    system_id: u64,
    last_party: Role,
    sync_at: Instant,
    radio: bool,
    radio_fetch: bool,
    up_next: Vec<String>,
    saved: Settings,
    dirty: Option<Instant>,
    save_tx: Option<Sender<(Settings, Library)>>,
    saver: Option<thread::JoinHandle<()>>,
}
impl Client {
    pub fn new(ctx: &Context, data: Store, http: Http) -> Self {
        let mut prefs: Settings = data.load("settings.json");
        prefs.validate();
        let mut lib: Library = data.load("library.json");
        lib.index = lib.index.min(lib.queue.len().saturating_sub(1));
        let device = data.device();
        let accounts = Source::ONLINE
            .into_iter()
            .map(|src| {
                (
                    src,
                    data.session(src).unwrap_or_else(|| Account {
                        src,
                        ..Default::default()
                    }),
                )
            })
            .collect();
        fn workers(count: usize) -> Sender<Task> {
            let (tx, rx) = unbounded::<Task>();
            for _ in 0..count {
                let queue = rx.clone();
                thread::spawn(move || {
                    for task in queue {
                        task()
                    }
                });
            }
            tx
        }
        let jobs = workers(5);
        let urgent = workers(3);
        let (tx, rx) = unbounded();
        let (save_tx, save_rx) = unbounded::<(Settings, Library)>();
        let backing = data.clone();
        let saver = thread::spawn(move || {
            while let Ok(mut item) = save_rx.recv() {
                for latest in save_rx.try_iter() {
                    item = latest
                }
                let _ = backing.save("settings.json", &item.0);
                let _ = backing.save("library.json", &item.1);
            }
        });
        let art = Artwork::new(ctx, http.clone(), data.root.join("covers"));
        let mut app = Self {
            saved: prefs.clone(),
            prefs,
            lib,
            art,
            party: Party::default(),
            login: None,
            toast: None,
            devices: vec![],
            song: None,
            lines: vec![],
            paused: true,
            loading: false,
            preview: false,
            quality_override: None,
            quality: String::new(),
            error: String::new(),
            bands: [0.; audio::BANDS],
            importing: false,
            picking_files: false,
            external: false,
            revision: 0,
            data,
            ctx: ctx.clone(),
            http,
            device,
            accounts,
            versions: BTreeMap::new(),
            pages: HashMap::new(),
            serial: 0,
            likes: HashSet::new(),
            pending_likes: HashSet::new(),
            jobs,
            urgent,
            tx,
            rx,
            before_room: None,
            player: Player::new(),
            generation: Arc::new(AtomicU64::new(0)),
            progress: Arc::new(AtomicUsize::new(0)),
            start_pos: 0,
            failures: 0,
            skip_at: None,
            follower: None,
            system_id: 0,
            last_party: Role::Offline,
            sync_at: Instant::now(),
            radio: false,
            radio_fetch: false,
            up_next: vec![],
            dirty: None,
            save_tx: Some(save_tx),
            saver: Some(saver),
        };
        if !cfg!(test) {
            app.read_devices();
            app.activate(app.prefs.src)
        }
        app
    }
    fn submit(&self, urgent: bool, job: impl FnOnce() -> Msg + Send + 'static) {
        let ctx = self.ctx.clone();
        let tx = self.tx.clone();
        let task = move || {
            let event = job();
            let _ = tx.send(event);
            ctx.request_repaint();
        };
        let queue = if urgent { &self.urgent } else { &self.jobs };
        let _ = queue.send(Box::new(task));
    }
    pub fn read_devices(&self) {
        self.submit(false, || Msg::Devices(audio::devices()))
    }
    pub fn dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if self.dirty.is_none() {
            self.dirty = Some(Instant::now())
        }
    }
    fn saved_library(&self) -> Library {
        let mut snapshot = self.lib.clone();
        if let Some((songs, index)) = &self.before_room {
            snapshot.queue.clone_from(songs);
            snapshot.index = *index
        }
        snapshot
    }
    fn save(&mut self) {
        if let Some(tx) = &self.save_tx {
            let _ = tx.send((self.prefs.clone(), self.saved_library()));
        }
        self.dirty = None;
    }
    pub fn notice(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            start: Instant::now(),
        });
        self.ctx.request_repaint()
    }
    pub fn src(&self) -> Source {
        self.prefs.src
    }
    fn version(&self, s: Source) -> u64 {
        self.versions.get(&s).copied().unwrap_or(0)
    }
    fn api(&self, s: Source) -> Api {
        Api {
            http: self.http.clone(),
            dev: self.device.clone(),
            account: self.accounts.get(&s).cloned().unwrap_or_else(|| Account {
                src: s,
                ..Default::default()
            }),
        }
    }
    pub fn account(&self, s: Source) -> Option<&Account> {
        self.accounts.get(&s).filter(|a| a.signed_in())
    }
    pub fn activate(&mut self, s: Source) {
        if s == Source::Local {
            return;
        }
        self.prefs.src = s;
        if cfg!(test) {
            return;
        }
        self.fetch(Query::Discover(s));
        if self.account(s).is_some() {
            let api = self.api(s);
            let n = self.version(s);
            self.submit(false, move || {
                Msg::Profile(n, s, api.profile().map(Box::new).map_err(|e| e.to_string()))
            });
            self.fetch(Query::Library(s));
            if s != Source::Qq {
                self.fetch(Query::Likes(s))
            }
        }
    }
    pub fn show_login(&mut self, s: Source) {
        if s == Source::Local {
            return;
        }
        self.login = None;
        let mut slots = vec![];
        let cancel = Arc::new(AtomicBool::new(false));
        for i in 0..if s == Source::Kugou { 2 } else { 1 } {
            let (tx, rx) = unbounded();
            let login = Login::new(tx, cancel.clone());
            let api = self.api(s);
            let ctx = self.ctx.clone();
            thread::spawn(move || {
                login.run(api, i == 1);
                ctx.request_repaint();
            });
            slots.push(Slot {
                rx,
                qr: None,
                state: LoginState::Loading,
            });
        }
        self.login = Some(LoginBox {
            src: s,
            slots,
            cancel,
        });
    }
    #[cfg(debug_assertions)]
    pub fn demo_login(&mut self, src: Source) {
        let qr = crate::provider::qr_code("local://auralismusic-test/invalid").expect("example");
        let slots = (0..if src == Source::Kugou { 2 } else { 1 })
            .map(|_| Slot {
                qr: self.art.qr(&qr),
                rx: crossbeam_channel::never(),
                state: LoginState::Waiting,
            })
            .collect();
        self.login = Some(LoginBox {
            src,
            slots,
            cancel: Arc::new(AtomicBool::new(false)),
        });
    }
    fn poll_login(&mut self) {
        let Some(login) = &mut self.login else { return };
        let mut confirmed = None;
        for slot in &mut login.slots {
            for msg in slot.rx.try_iter() {
                match msg {
                    LoginEvent::Qr(b) => {
                        slot.qr = self.art.qr(&b);
                        slot.state = if slot.qr.is_some() {
                            LoginState::Waiting
                        } else {
                            LoginState::Error("二维码格式异常，请刷新".into())
                        }
                    }
                    LoginEvent::Scanned => slot.state = LoginState::Scanned,
                    LoginEvent::Success(a) if a.src == login.src && a.signed_in() => {
                        confirmed = Some(*a);
                        break;
                    }
                    LoginEvent::Success(_) => {
                        slot.state = LoginState::Error("登录信息与音源不匹配，请重试".into())
                    }
                    LoginEvent::Expired => slot.state = LoginState::Expired,
                    LoginEvent::Error(e) => slot.state = LoginState::Error(e),
                }
            }
            if confirmed.is_some() {
                break;
            }
        }
        if let Some(a) = confirmed {
            self.login = None;
            let src = a.src;
            self.reset_session(src);
            if self.data.remember(&a).is_err() {
                self.notice("已登录，但系统无法保存本次登录，下次需要重新扫码")
            } else {
                self.notice(format!(
                    "已登录 · {}",
                    if a.name.is_empty() {
                        src.label()
                    } else {
                        &a.name
                    }
                ))
            }
            self.accounts.insert(src, a);
            self.activate(src);
            if self.party.member() {
                self.resync()
            }
        }
    }
    fn reset_session(&mut self, src: Source) {
        *self.versions.entry(src).or_default() += 1;
        self.pages.retain(|q, _| q.src() != src);
        self.pending_likes.retain(|k| !k.starts_with(src.key()));
        self.likes.retain(|k| !k.starts_with(src.key()));
    }
    pub fn sign_out(&mut self, s: Source) {
        if self.data.sign_out(s).is_err() {
            self.notice("无法清除本地登录信息，请重试");
            return;
        }
        self.reset_session(s);
        self.accounts.insert(
            s,
            Account {
                src: s,
                ..Default::default()
            },
        );
        if self.song.as_ref().is_some_and(|v| v.src == s) {
            self.stop()
        }
        let retain = |v: &Song| v.src != s || !v.cloud;
        let clean = |songs: &mut Vec<Song>, index: &mut usize| {
            let removed = songs.iter().take(*index).filter(|v| !retain(v)).count();
            songs.retain(retain);
            *index = index
                .saturating_sub(removed)
                .min(songs.len().saturating_sub(1));
        };
        self.lib.history.retain(retain);
        clean(&mut self.lib.queue, &mut self.lib.index);
        if let Some((songs, index)) = &mut self.before_room {
            clean(songs, index)
        }
        self.up_next.clear();
        self.pages.retain(|q, _| q.src() != Source::Local);
        self.dirty();
        self.notice(format!("已退出{}", s.label()));
        if !cfg!(test) {
            self.fetch(Query::Discover(s))
        }
    }
    pub fn update(&mut self) {
        self.art.update();
        self.poll_login();
        for msg in self.rx.clone().try_iter().take(96) {
            match msg {
                Msg::Page(n, q, r) => self.page_result(n, q, r),
                Msg::Profile(n, s, Ok(a))
                    if n == self.version(s)
                        && a.signed_in()
                        && self.account(s).is_some_and(|old| old.id == a.id) =>
                {
                    let refreshed = self.account(s).is_some_and(|old| old.token != a.token);
                    let _ = self.data.remember(&a);
                    self.accounts.insert(s, *a);
                    if refreshed {
                        self.reset_session(s);
                        self.fetch(Query::Library(s));
                        self.fetch(Query::Discover(s));
                        if s != Source::Qq {
                            self.fetch(Query::Likes(s))
                        }
                    }
                }
                Msg::Profile(n, s, Err(e)) if n == self.version(s) && s == self.src() => {
                    self.notice(format!("{} · {e}", s.label()))
                }
                Msg::Liked(n, s, on, v) if n == self.version(s.src) => {
                    self.pending_likes.remove(&s.key());
                    match v {
                        Ok(()) => {
                            if on {
                                self.likes.insert(s.key());
                            } else {
                                self.likes.remove(&s.key());
                            }
                            self.pages.retain(|q,_|!matches!(q,Query::Songs(c) if c.src==s.src&&c.kind==Kind::Liked));
                            self.notice(if on {
                                "已添加到我喜欢"
                            } else {
                                "已取消喜欢"
                            });
                        }
                        Err(e) => self.notice(e),
                    }
                }
                Msg::Added(n, c, v) if n == self.version(c.src) => match v {
                    Ok(()) => {
                        self.pages.remove(&Query::Songs(c.clone()));
                        self.notice(format!("已添加到「{}」", c.name));
                    }
                    Err(e) => self.notice(e),
                },
                Msg::Import(rows, play, failed) => self.imported(rows, play, failed),
                Msg::Files(paths) => {
                    self.picking_files = false;
                    self.import(paths, true);
                }
                Msg::Devices(values) => self.devices = values,
                Msg::Track(n, t) if self.current(n) => self.ready(t),
                Msg::Lyrics(n, l) if self.current(n) && !l.is_empty() => self.lines = l,
                Msg::Radio(n, mut rows) if self.current(n) && self.radio => {
                    let mut have = self.lib.queue.iter().map(Song::key).collect::<HashSet<_>>();
                    rows.retain(|s| have.insert(s.key()));
                    // A duplicate or empty batch should not retrigger on every frame.
                    self.radio_fetch = rows.is_empty();
                    if !rows.is_empty() {
                        self.lib.queue.extend(rows);
                        self.dirty()
                    }
                }
                Msg::External(n, Some(song), lines) if self.external && self.system_id == n => {
                    self.song = Some(song);
                    self.lines = lines
                }
                _ => {}
            }
        }
        self.tick_media();
        self.tick_party();
        self.tick_player();
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.start.elapsed().as_secs_f32() > 3.8)
        {
            self.toast = None
        }
        if self.prefs != self.saved {
            self.saved = self.prefs.clone();
            self.dirty()
        }
        if self
            .dirty
            .is_some_and(|t| t.elapsed() > Duration::from_millis(900))
        {
            self.save()
        }
        let next = if self.playing() || self.loading || self.toast.is_some() {
            16
        } else if self.login.is_some() || self.party.active() {
            90
        } else {
            300
        };
        self.ctx.request_repaint_after(Duration::from_millis(next));
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.login = None;
        self.party.leave();
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.player.stop();
        if self.dirty.is_some() || self.prefs != self.saved {
            self.save()
        }
        self.save_tx = None;
        if let Some(saver) = self.saver.take() {
            let _ = saver.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sandbox(test: impl FnOnce(&mut Client)) {
        let path =
            std::env::temp_dir().join(format!("AuralisMusic-test-{:016x}", rand::random::<u64>()));
        let data = Store::open(Some(path.clone())).unwrap();
        let mut app = Client::new(&Context::default(), data, Http::new().unwrap());
        test(&mut app);
        drop(app);
        let _ = std::fs::remove_dir_all(path);
    }
    fn track(src: Source, id: &str) -> Song {
        Song {
            src,
            id: id.into(),
            title: format!("test-{id}"),
            ..Default::default()
        }
    }
    #[test]
    fn login_state_lifecycle_protects_tokens_cancels_other_qr_and_clears_on_logout() {
        sandbox(|app| {
            for (src, lite) in [
                (Source::Netease, false),
                (Source::Qq, false),
                (Source::Kugou, false),
                (Source::Kugou, true),
            ] {
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = unbounded();
                app.login = Some(LoginBox {
                    src,
                    cancel: cancel.clone(),
                    slots: vec![Slot {
                        rx,
                        qr: None,
                        state: LoginState::Loading,
                    }],
                });
                tx.send(LoginEvent::Qr(
                    crate::provider::qr_code("local://login-unit-test").unwrap(),
                ))
                .unwrap();
                app.poll_login();
                assert!(matches!(
                    app.login.as_ref().unwrap().slots[0].state,
                    LoginState::Waiting
                ));
                tx.send(LoginEvent::Scanned).unwrap();
                app.poll_login();
                assert!(matches!(
                    app.login.as_ref().unwrap().slots[0].state,
                    LoginState::Scanned
                ));
                let secret = "only-an-offline-fixture";
                let account = Account {
                    src,
                    lite,
                    id: "42".into(),
                    name: "unit fixture".into(),
                    token: secret.into(),
                    cookies: BTreeMap::from([("MUSIC_U".into(), secret.into())]),
                    ..Default::default()
                };
                tx.send(LoginEvent::Success(Box::new(account))).unwrap();
                app.poll_login();
                assert!(app.login.is_none() && cancel.load(Ordering::Acquire));
                assert_eq!(app.account(src).unwrap().id, "42");
                #[cfg(target_os = "linux")]
                if !app.data.secret(src).exists() {
                    // Headless builds may not have a session bus or keyring.
                    assert!(app.data.session(src).is_none());
                    assert!(app
                        .toast
                        .as_ref()
                        .is_some_and(|t| t.text.contains("无法保存")));
                    app.sign_out(src);
                    assert!(app.account(src).is_none());
                    continue;
                }
                let restored = app.data.session(src).unwrap();
                assert_eq!(restored.token, secret);
                assert_eq!(restored.lite, lite);
                let data = std::fs::read(app.data.secret(src)).unwrap();
                assert!(!data.windows(secret.len()).any(|v| v == secret.as_bytes()));
                app.sign_out(src);
                assert!(app.account(src).is_none() && app.data.session(src).is_none());
            }
        })
    }
    #[test]
    fn rooms_preserve_private_queue_and_saved_cursor() {
        sandbox(|app| {
            let queue = vec![
                track(Source::Local, "a"),
                track(Source::Qq, "b"),
                track(Source::Netease, "c"),
            ];
            app.lib.queue = queue.clone();
            app.lib.index = 2;
            for role in [Role::Host, Role::Member] {
                app.party.role = role;
                app.tick_party();
                assert!(app.lib.queue.iter().all(|s| s.src != Source::Local));
                assert_eq!(app.lib.queue.len(), if role == Role::Host { 2 } else { 0 });
                app.lib.queue = vec![track(Source::Qq, "x")];
                app.lib.index = 0;
                assert_eq!(app.saved_library().queue, queue);
                assert_eq!(app.saved_library().index, 2);
                app.party.leave();
                app.tick_party();
                assert_eq!(app.lib.queue, queue);
                assert_eq!(app.lib.index, 2);
                assert!(app.before_room.is_none());
            }
        })
    }
    #[test]
    fn local_lists_likes_and_removals_are_independent() {
        sandbox(|app| {
            let s = track(Source::Local, "song");
            app.lib.local.push(s.clone());
            let list = app.create_list("  晚上  ").unwrap();
            assert_eq!(list.name, "晚上");
            assert!(app.create_list("晚上").is_none());
            app.add(s.clone(), list.clone());
            app.add(s.clone(), list.clone());
            assert_eq!(app.lib.playlists["晚上"].len(), 1);
            app.toggle_like(s.clone());
            assert!(app.liked(&s));
            app.remove_local(&list, &s);
            assert!(app.lib.playlists["晚上"].is_empty());
            assert!(app.liked(&s));
            assert_eq!(app.lib.local.len(), 1);
            app.toggle_like(s.clone());
            assert!(!app.liked(&s));
            app.add(s.clone(), list.clone());
            let other = app.create_list("清晨").unwrap();
            assert!(app.rename_list(&list, &other.name).is_none());
            let updated = app.rename_list(&list, "夜").unwrap();
            assert!(!app.lib.playlists.contains_key("晚上"));
            assert_eq!(app.lib.playlists["夜"], vec![s]);
            app.delete_list(&updated);
            assert_eq!(app.lib.playlists.len(), 1);
            assert_eq!(app.lib.local.len(), 1);
        })
    }
    #[test]
    fn old_jobs_cannot_overwrite_a_new_page_or_playback() {
        sandbox(|app| {
            let q = Query::Search(Source::Qq, "test".into());
            app.pages.insert(
                q.clone(),
                Cached {
                    seq: 8,
                    view: PageState::Loading,
                    last: Instant::now(),
                },
            );
            app.page_result(6, q.clone(), Err("stale".into()));
            assert!(matches!(app.state(&q), PageState::Loading));
            app.page_result(
                8,
                q.clone(),
                Ok(PageData::Songs(vec![track(Source::Qq, "1")])),
            );
            assert!(matches!(app.state(&q), PageState::Ready(_)));
            app.stop();
            app.tx.send(Msg::Track(0, Err("stale".into()))).unwrap();
            app.tx
                .send(Msg::Lyrics(0, lyrics::lrc("[00:00.00]test")))
                .unwrap();
            app.update();
            assert!(app.error.is_empty() && app.lines.is_empty() && app.song.is_none());
        })
    }
    #[test]
    fn shuffled_queue_honours_manual_priority_without_duplicates() {
        sandbox(|app| {
            let songs = ["a", "b", "c", "d"].map(|s| track(Source::Local, s));
            app.lib.queue = songs.to_vec();
            app.lib.index = 2;
            app.song = Some(songs[2].clone());
            app.prefs.order = Order::Shuffle;
            app.enqueue(songs[0].clone(), true);
            app.enqueue(songs[3].clone(), true);
            app.enqueue(songs[2].clone(), true);
            app.enqueue(songs[1].clone(), false);
            assert_eq!(
                app.lib
                    .queue
                    .iter()
                    .map(|s| s.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["b", "c", "d", "a"]
            );
            assert_eq!(app.lib.index, 1);
            assert_eq!(app.next_index(true, true), Some(2));
            app.remove_queue(2);
            assert_eq!(app.next_index(true, false), Some(2));
            app.prefs.order = Order::Single;
            assert_eq!(app.next_index(true, true), Some(1));
            assert_eq!(app.next_index(true, false), Some(2));
            assert_eq!(app.next_index(false, false), Some(0));
        })
    }
    #[test]
    fn changing_tune_for_one_song_does_not_change_the_next() {
        sandbox(|app| {
            let s = track(Source::Local, "a");
            app.song = Some(s.clone());
            app.remember_tune(true);
            let mut t = app.tune().clone();
            t.speed = 1.5;
            t.pitch = -2.;
            t.eq_on = true;
            t.eq[0] = 8.;
            app.set_tune(t.clone());
            assert_eq!(app.tune(), &t);
            app.song = Some(track(Source::Local, "b"));
            assert_eq!(app.tune(), &Tune::default());
            app.song = Some(s);
            assert_eq!(app.tune(), &t);
            app.remember_tune(false);
            assert_eq!(app.tune(), &Tune::default());
        })
    }
}
