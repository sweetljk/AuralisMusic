//! Read and control only existing MPRIS players on the user's session bus.
//! Keep bus calls off the UI thread and bound how long a stale player can block.
use super::*;
use std::collections::HashMap;
use zbus::{
    blocking::{connection::Builder, Connection, Proxy},
    zvariant::{OwnedObjectPath, OwnedValue},
};

const ROOT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
type Properties = HashMap<String, OwnedValue>;

struct Media {
    name: String,
    track: Option<OwnedObjectPath>,
    info: Snapshot,
}
fn value<T: TryFrom<OwnedValue>>(props: &mut Properties, name: &str) -> Option<T> {
    props.remove(name)?.try_into().ok()
}
fn millis(micros: Option<i64>) -> u64 {
    (micros.unwrap_or_default().max(0) / 1000) as u64
}
fn short(s: &str) -> String {
    s.trim().chars().take(256).collect()
}
fn snapshot(connection: &Connection, name: &str) -> Option<Media> {
    let proxy = Proxy::new(connection, name, ROOT, "org.freedesktop.DBus.Properties").ok()?;
    let mut props: Properties = proxy.call("GetAll", &(PLAYER,)).ok()?;
    let playing = match value::<String>(&mut props, "PlaybackStatus")?.as_str() {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    let mut metadata: Properties = value(&mut props, "Metadata")?;
    let title = short(&value::<String>(&mut metadata, "xesam:title")?);
    if title.is_empty() {
        return None;
    }
    let artist = value::<Vec<String>>(&mut metadata, "xesam:artist")
        .unwrap_or_default()
        .join(" / ");
    let position = value(&mut props, "Position").or_else(|| {
        let position: OwnedValue = proxy.call("Get", &(PLAYER, "Position")).ok()?;
        i64::try_from(position).ok()
    });
    let speed = value::<f64>(&mut props, "Rate")
        .filter(|n| n.is_finite())
        .unwrap_or(1.)
        .clamp(0.1, 4.);
    Some(Media {
        name: name.to_owned(),
        track: value(&mut metadata, "mpris:trackid"),
        info: Snapshot {
            title,
            artist: short(&artist),
            duration: millis(value(&mut metadata, "mpris:length")),
            playing,
            pos: millis(position),
            speed,
            taken: Instant::now(),
        },
    })
}
fn current(connection: &Connection, preferred: &str) -> zbus::Result<Option<Media>> {
    let bus = Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )?;
    let mut players: Vec<String> = bus.call("ListNames", &())?;
    players.retain(|s| s.starts_with("org.mpris.MediaPlayer2."));
    players.sort_by_key(|s| s != preferred);
    let mut paused = None;
    for name in players {
        if let Some(media) = snapshot(connection, &name) {
            if media.info.playing {
                return Ok(Some(media));
            }
            paused.get_or_insert(media);
        }
    }
    Ok(paused)
}
impl Media {
    fn control(&self, connection: &Connection, action: Action) -> zbus::Result<()> {
        let player = Proxy::new(connection, self.name.as_str(), ROOT, PLAYER)?;
        match action {
            Action::Toggle => player.call("PlayPause", &()),
            Action::Prev => player.call("Previous", &()),
            Action::Next => player.call("Next", &()),
            Action::Seek(ms) => {
                let micros = |n: u64| n.saturating_mul(1000).min(i64::MAX as u64) as i64;
                match self.track.as_ref() {
                    Some(track) => player.call("SetPosition", &(track, micros(ms))),
                    None => player.call("Seek", &(micros(ms) - micros(self.info.position(0)),)),
                }
            }
        }
    }
}

pub(super) fn run(controls: Receiver<Action>, updates: Sender<Option<Snapshot>>) {
    let Ok(conn) =
        Builder::session().and_then(|b| b.method_timeout(Duration::from_millis(550)).build())
    else {
        return;
    };
    let mut preferred = String::new();
    while let Ok(active) = current(&conn, &preferred) {
        if let Some(media) = &active {
            preferred.clone_from(&media.name);
        }
        if updates
            .send(active.as_ref().map(|m| m.info.clone()))
            .is_err()
        {
            return;
        }
        match controls.recv_timeout(Duration::from_millis(850)) {
            Ok(cmd) => {
                if let Some(media) = active {
                    let _ = media.control(&conn, cmd);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires the isolated MPRIS fixture in scripts/check-linux.sh"]
    fn linux_mpris() {
        assert_eq!(
            std::env::var("AURALISMUSIC_TEST_MPRIS").as_deref(),
            Ok("isolated")
        );
        let player = Follower::start();
        let next = || {
            player
                .rx
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .expect("test player")
        };
        let playing = next();
        assert_eq!(playing.title, "本地测试");
        assert_eq!(playing.artist, "Test / Artist");
        assert_eq!(playing.duration, 24000);
        assert!(playing.playing && (2400..5400).contains(&playing.position(0)));
        player.send(Action::Toggle);
        let paused = next();
        assert!(!paused.playing && paused.position(0) == 2400);
        player.send(Action::Seek(9100));
        assert_eq!(next().position(0), 9100);
        player.send(Action::Next);
        assert_eq!(next().title, "下一首");
        player.send(Action::Prev);
        assert_eq!(next().title, "本地测试");
        player.send(Action::Toggle);
        assert!(next().playing);
    }
}
