//! Standalone "Listen Together". Every member fetches each song using their
//! own provider session. The room carries only public catalogue metadata,
//! player position and controls. Local files and cloud uploads stay private.
mod lan;
use crate::{
    model::{Song, Source},
    provider::safe_media,
};
use anyhow::{bail, Result};
use crossbeam_channel::{unbounded, Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::{
    net::Ipv4Addr,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Offline,
    Connecting,
    Host,
    Member,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Control {
    Play(Vec<Song>),
    Next,
    Prev,
    Pause,
    Resume,
    Seek(u64),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub song: Option<Song>,
    pub pos: u64,
    pub playing: bool,
}
impl State {
    pub fn position(&self, since: Instant) -> u64 {
        let raw = if self.playing {
            self.pos.saturating_add(since.elapsed().as_millis() as u64)
        } else {
            self.pos
        };
        if let Some(s) = &self.song {
            if s.ms > 0 {
                return raw.min(s.ms);
            }
        }
        raw.min(86400000)
    }
    fn clean(&mut self) {
        self.song = self.song.as_ref().and_then(public_song);
        self.pos = self.pos.min(86400000);
        self.playing &= self.song.is_some();
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub failed: bool,
    pub host: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct View {
    members: Vec<Member>,
    allow: bool,
    state: State,
}
enum Command {
    Publish(Box<State>),
    Request(Control),
    Permission(bool),
    Report(bool),
    Quit,
}
enum Notice {
    Ready(Role, String),
    View(Box<View>),
    Request(Control),
    Left(String),
}
#[derive(Default)]
pub struct Party {
    pub role: Role,
    pub code: String,
    pub members: Vec<Member>,
    pub allow: bool,
    pub remote: Option<(State, Instant)>,
    pub error: String,
    commands: Option<Sender<Command>>,
    events: Option<Receiver<Notice>>,
    last: Option<(State, Instant)>,
    failed: bool,
}
impl Party {
    pub fn active(&self) -> bool {
        matches!(self.role, Role::Member | Role::Host)
    }
    pub fn member(&self) -> bool {
        self.role == Role::Member
    }
    pub fn create(&mut self, ip: Ipv4Addr, name: &str) {
        self.begin(name, move |name, rx, tx| lan::host(ip, name, rx, tx))
    }
    pub fn join(&mut self, code: &str, name: &str) {
        let code = code.trim().to_owned();
        self.begin(name, move |name, rx, tx| lan::join(code, name, rx, tx))
    }
    fn begin(
        &mut self,
        name: &str,
        job: impl FnOnce(String, Receiver<Command>, Sender<Notice>) -> Result<()> + Send + 'static,
    ) {
        self.leave();
        let name = clean_name(name);
        let (cmd, rx) = unbounded();
        let (tx, events) = unbounded();
        self.role = Role::Connecting;
        self.commands = Some(cmd);
        self.events = Some(events);
        std::thread::spawn(move || {
            if let Err(e) = job(name, rx, tx.clone()) {
                let _ = tx.send(Notice::Left(e.to_string()));
            }
        });
    }
    pub fn ips() -> Vec<Ipv4Addr> {
        lan::ips()
    }
    pub fn leave(&mut self) {
        self.send(Command::Quit);
        self.commands = None;
        self.events = None;
        self.role = Role::Offline;
        self.remote = None;
        self.last = None;
        self.members.clear();
        self.code.clear();
        self.error.clear();
        self.failed = false;
        self.allow = false;
    }
    fn send(&self, c: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(c);
        }
    }
    pub fn allow_control(&mut self, yes: bool) {
        if self.role == Role::Host {
            self.send(Command::Permission(yes));
            self.allow = yes
        }
    }
    pub fn report(&mut self, failed: bool) {
        if self.active() && self.failed != failed {
            self.send(Command::Report(failed));
            self.failed = failed
        }
    }
    pub fn request(&self, control: Control) -> Result<()> {
        if !self.member() || !self.allow {
            bail!("房主已关闭成员控制")
        }
        let Some(c) = clean_control(control) else {
            bail!("一起听歌仅支持公开的在线歌曲")
        };
        self.send(Command::Request(c));
        Ok(())
    }
    pub fn sync(&mut self, song: Option<&Song>, pos: u64, playing: bool) {
        if self.role != Role::Host {
            return;
        }
        let song = song.and_then(public_song);
        if let Some((s, at)) = &self.last {
            if s.song == song
                && s.playing == playing
                && at.elapsed() < Duration::from_millis(700)
                && s.position(*at).abs_diff(pos) < 220
            {
                return;
            }
        }
        let state = State { song, pos, playing };
        self.send(Command::Publish(Box::new(state.clone())));
        self.last = Some((state, Instant::now()));
    }
    pub fn poll(&mut self) -> Vec<Control> {
        let mut controls = vec![];
        let Some(rx) = self.events.clone() else {
            return controls;
        };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Notice::Ready(role, code) => {
                    self.code = code;
                    self.role = role
                }
                Notice::View(mut view) => {
                    self.members = view.members;
                    self.allow = view.allow;
                    if self.member() {
                        view.state.clean();
                        self.remote = Some((view.state, Instant::now()))
                    }
                }
                Notice::Request(c) if self.role == Role::Host && self.allow => {
                    if let Some(c) = clean_control(c) {
                        controls.push(c)
                    }
                }
                Notice::Left(e) => {
                    self.leave();
                    self.error = e;
                    break;
                }
                _ => {}
            }
        }
        controls
    }
}
impl Drop for Party {
    fn drop(&mut self) {
        self.send(Command::Quit)
    }
}
fn clean_name(s: &str) -> String {
    let name = s
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(28)
        .collect::<String>();
    if name.is_empty() {
        "听众".into()
    } else {
        name
    }
}
fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn public_song(s: &Song) -> Option<Song> {
    if s.cloud
        || !match s.src {
            Source::Local => false,
            Source::Netease => s.id.parse::<u64>().is_ok_and(|v| v > 0),
            Source::Qq => valid_id(&s.id),
            Source::Kugou => s.id.len() == 32 && s.id.bytes().all(|c| c.is_ascii_hexdigit()),
        }
    {
        return None;
    }
    let cover = if s.cover.len() < 2048
        && Url::parse(&s.cover)
            .is_ok_and(|v| safe_media(&v) && v.scheme() == "https" && v.query().is_none())
    {
        s.cover.clone()
    } else {
        String::new()
    };
    Some(Song {
        src: s.src,
        id: s.id.clone(),
        title: s.title.chars().take(200).collect(),
        cover,
        artists: s
            .artists
            .iter()
            .take(10)
            .map(|s| s.chars().take(64).collect())
            .collect(),
        album: s.album.chars().take(180).collect(),
        album_id: if valid_id(&s.album_id) {
            s.album_id.clone()
        } else {
            String::new()
        },
        media: if valid_id(&s.media) && matches!(s.src, Source::Kugou | Source::Qq) {
            s.media.clone()
        } else {
            String::new()
        },
        ms: s.ms.min(86400000),
        ..Default::default()
    })
}
fn clean_control(c: Control) -> Option<Control> {
    Some(match c {
        Control::Play(items) => {
            let mut clean = Vec::new();
            let mut size = 0;
            for v in items.iter().take(200) {
                let Some(s) = public_song(v) else {
                    if clean.is_empty() {
                        return None;
                    } else {
                        continue;
                    }
                };
                size += serde_json::to_vec(&s).ok()?.len() + 1;
                if size > 15000 {
                    break;
                }
                clean.push(s);
            }
            if clean.is_empty() {
                return None;
            }
            Control::Play(clean)
        }
        Control::Seek(ms) => Control::Seek(ms.min(86400000)),
        other => other,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_and_untrusted_data_stays_out() {
        let mut s = Song {
            src: Source::Local,
            id: "C:/secret/music.mp3".into(),
            ..Default::default()
        };
        assert!(public_song(&s).is_none());
        s.src = Source::Qq;
        assert!(public_song(&s).is_none());
        s.id = "abc123".into();
        s.cloud = true;
        assert!(public_song(&s).is_none());
        s.cloud = false;
        s.extra = "secret".into();
        s.cover = "https://127.0.0.1:9000/secret".into();
        assert!(!serde_json::to_string(&public_song(&s).unwrap())
            .unwrap()
            .contains("secret"));
    }
}
