//! Optional system media session follower.
//! Session metadata is requested only while the user has enabled this feature.
use crate::model::Song;
use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(windows)]
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

#[derive(Clone)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub duration: u64,
    pub playing: bool,
    pos: u64,
    taken: Instant,
    speed: f64,
}
impl Snapshot {
    pub fn position(&self, offset: i64) -> u64 {
        let elapsed = if self.playing {
            (self.taken.elapsed().as_secs_f64() * 1000. * self.speed) as u64
        } else {
            0
        };
        let ms = self
            .pos
            .saturating_add(elapsed)
            .saturating_add_signed(offset);
        if self.duration > 0 {
            ms.min(self.duration)
        } else {
            ms
        }
    }
}
pub enum Action {
    Toggle,
    Prev,
    Next,
    Seek(u64),
}
pub struct Follower {
    tx: Sender<Action>,
    rx: Receiver<Option<Snapshot>>,
    pub data: Option<Snapshot>,
}
impl Follower {
    pub fn start() -> Self {
        let (tx, controls) = unbounded();
        let (updates, rx) = unbounded();
        #[cfg(target_os = "linux")]
        std::thread::spawn(move || linux::run(controls, updates));
        #[cfg(target_os = "macos")]
        std::thread::spawn(move || macos::run(controls, updates));
        #[cfg(windows)]
        std::thread::spawn(move || {
            // RoUninitialize must run on the same thread after releasing the manager.
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                return;
            }
            if let Ok(manager) = Manager::RequestAsync().and_then(|op| op.get()) {
                loop {
                    if updates.send(snapshot(&manager).ok().flatten()).is_err() {
                        break;
                    }
                    match controls.recv_timeout(Duration::from_millis(850)) {
                        Ok(cmd) => {
                            let Ok(session) = manager.GetCurrentSession() else {
                                continue;
                            };
                            let op = match cmd {
                                Action::Next => session.TrySkipNextAsync(),
                                Action::Prev => session.TrySkipPreviousAsync(),
                                Action::Toggle => session.TryTogglePlayPauseAsync(),
                                Action::Seek(ms) => session.TryChangePlaybackPositionAsync(
                                    ms.saturating_mul(10_000) as i64,
                                ),
                            };
                            if let Ok(op) = op {
                                let _ = op.get();
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }
            }
            unsafe { RoUninitialize() }
        });
        Self { tx, rx, data: None }
    }
    pub fn send(&self, a: Action) {
        let _ = self.tx.send(a);
    }
    pub fn poll(&mut self) -> Result<bool, ()> {
        let mut changed = false;
        loop {
            match self.rx.try_recv() {
                Ok(v) => {
                    let same = match (&self.data, &v) {
                        (Some(a), Some(b)) => a.artist == b.artist && a.title == b.title,
                        (None, None) => true,
                        _ => false,
                    };
                    self.data = v;
                    changed |= !same;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => return Ok(changed),
                Err(_) => return Err(()),
            }
        }
    }
}
#[cfg(windows)]
fn snapshot(manager: &Manager) -> windows::core::Result<Option<Snapshot>> {
    let s = manager.GetCurrentSession()?;
    let info = s.GetPlaybackInfo()?;
    let state = info.PlaybackStatus()?;
    if state != Status::Playing && state != Status::Paused {
        return Ok(None);
    }
    let playing = state == Status::Playing;
    let props = s.TryGetMediaPropertiesAsync()?.get()?;
    let title = props
        .Title()?
        .to_string_lossy()
        .trim()
        .chars()
        .take(256)
        .collect::<String>();
    if title.is_empty() {
        return Ok(None);
    }
    let artist = props
        .Artist()?
        .to_string_lossy()
        .trim()
        .chars()
        .take(256)
        .collect();
    let timeline = s.GetTimelineProperties()?;
    let speed = info
        .PlaybackRate()
        .and_then(|v| v.Value())
        .unwrap_or(1.)
        .clamp(0.1, 4.);
    let duration = (timeline.EndTime()?.Duration.max(0) / 10_000) as u64;
    let pos = (timeline.Position()?.Duration.max(0) / 10_000) as u64;
    let last = timeline.LastUpdatedTime()?.UniversalTime / 10_000 - 11644473600000;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let elapsed = if playing && last > 0 && now - last < 86_400_000 {
        ((now - last).max(0) as f64 * speed) as u64
    } else {
        0
    };
    Ok(Some(Snapshot {
        title,
        artist,
        duration,
        playing,
        pos: pos.saturating_add(elapsed),
        taken: Instant::now(),
        speed,
    }))
}
pub fn best_match(info: &Snapshot, rows: Vec<Song>) -> Option<Song> {
    fn normalized(s: &str) -> String {
        s.chars()
            .take_while(|c| !"（([【".contains(*c))
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    }
    let title = normalized(&info.title);
    let artist = normalized(&info.artist);
    rows.into_iter()
        .filter(|s| normalized(&s.title) == title)
        .filter_map(|s| {
            let by = normalized(&s.artist());
            let mismatch = !artist.is_empty() && !by.contains(&artist) && !artist.contains(&by);
            let diff = if info.duration > 0 && s.ms > 0 {
                info.duration.abs_diff(s.ms)
            } else {
                0
            };
            if mismatch && diff > 3000 {
                return None;
            }
            Some((diff + if mismatch { 30000 } else { 0 }, s))
        })
        .min_by_key(|r| r.0)
        .map(|v| v.1)
}
