//! Optional Music and Spotify automation. Only poll running apps. Metadata is
//! read from JSON and never interpolated into executable script source.
#[cfg(target_os = "macos")]
use super::{Action, Duration, Receiver, RecvTimeoutError, Sender};
use super::{Instant, Snapshot};
#[cfg(target_os = "macos")]
use objc2_app_kit::NSRunningApplication;
#[cfg(target_os = "macos")]
use objc2_foundation::NSString;
#[cfg(target_os = "macos")]
use std::process::Command;

const PLAYERS: [&str; 2] = ["com.apple.Music", "com.spotify.client"];
#[cfg(target_os = "macos")]
const SCRIPT: &str = include_str!("macos.js");

#[derive(serde::Deserialize)]
struct Track {
    bundle: String,
    title: String,
    artist: String,
    duration: u64,
    pos: u64,
    playing: bool,
}

impl Track {
    fn snapshot(self) -> Option<Snapshot> {
        if !PLAYERS.contains(&self.bundle.as_str()) || self.title.trim().is_empty() {
            return None;
        }
        Some(Snapshot {
            title: self.title,
            artist: self.artist,
            duration: self.duration,
            playing: self.playing,
            pos: self.pos,
            taken: Instant::now(),
            speed: 1.,
        })
    }
}

#[cfg(target_os = "macos")]
fn query(previous: &str, action: Option<Action>) -> Option<Track> {
    let running: Vec<_> = objc2::rc::autoreleasepool(|_| {
        PLAYERS
            .into_iter()
            .filter(|id| {
                !NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
                    id,
                ))
                .is_empty()
            })
            .collect()
    });
    if running.is_empty() {
        return None;
    }
    let command = match action {
        None => "read".into(),
        Some(Action::Next) => "next".into(),
        Some(Action::Prev) => "prev".into(),
        Some(Action::Toggle) => "toggle".into(),
        Some(Action::Seek(ms)) => format!("seek:{}", ms as f64 / 1000.),
    };
    let out = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", SCRIPT, previous, &command])
        .args(running)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

#[cfg(target_os = "macos")]
pub(super) fn run(controls: Receiver<Action>, updates: Sender<Option<Snapshot>>) {
    let mut action = None;
    let mut current = String::new();
    loop {
        let track = query(&current, action.take());
        current = track.as_ref().map(|t| t.bundle.clone()).unwrap_or_default();
        if updates.send(track.and_then(Track::snapshot)).is_err() {
            break;
        }
        match controls.recv_timeout(Duration::from_millis(1200)) {
            Ok(a) => action = Some(a),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_metadata_only_and_clamped_position() {
        let payload = r#"{"bundle":"com.apple.Music","title":"本地测试","artist":"A","duration":12500,"pos":12100,"playing":false}"#;
        let track: Track = serde_json::from_str(payload).unwrap();
        let snapshot = track.snapshot().unwrap();
        assert_eq!(snapshot.position(900), 12500);
        assert_eq!(snapshot.position(-20000), 0);
        for invalid in [
            payload.replace("本地测试", " "),
            payload.replace("com.apple.Music", "unrelated"),
        ] {
            assert!(serde_json::from_str::<Track>(&invalid)
                .unwrap()
                .snapshot()
                .is_none());
        }
    }
}
