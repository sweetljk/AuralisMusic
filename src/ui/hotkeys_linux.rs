//! Opt-in passive X11 grabs. Only the configured key combinations are
//! delivered to us. Dropping the connection releases all grabs immediately.
use super::*;
use std::collections::HashMap;
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{ConnectionExt, GrabMode, ModMask},
        Event as XEvent,
    },
    rust_connection::RustConnection,
};

fn combo(s: &str) -> Option<(ModMask, u32)> {
    if s == "Ctrl+F" {
        return None;
    }
    let mut mods = ModMask::default();
    let mut pieces = s.split('+');
    let key = pieces.next_back()?;
    for m in pieces {
        mods |= match m {
            "Ctrl" => ModMask::CONTROL,
            "Alt" => ModMask::M1,
            "Shift" => ModMask::SHIFT,
            _ => return None,
        };
    }
    if !mods.intersects(ModMask::CONTROL | ModMask::M1) {
        return None;
    }
    let symbol = match key {
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "Space" => 0x20,
        "Enter" => 0xff0d,
        "Tab" => 0xff09,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "End" => 0xff57,
        "Home" => 0xff50,
        "Insert" => 0xff63,
        "Comma" => 0x2c,
        "Period" => 0x2e,
        "Minus" => 0x2d,
        "Equals" | "Plus" => 0x3d,
        "Slash" => 0x2f,
        "OpenBracket" => 0x5b,
        "CloseBracket" => 0x5d,
        "Backslash" => 0x5c,
        "Semicolon" => 0x3b,
        "Quote" => 0x27,
        "Backtick" => 0x60,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
            u32::from(k.as_bytes()[0].to_ascii_lowercase())
        }
        k if k.starts_with('F') => {
            0xffbd
                + k[1..]
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=24).contains(n))?
        }
        _ => return None,
    };
    Some((mods, symbol))
}

struct Grabs {
    conn: RustConnection,
    actions: HashMap<(u8, u16), usize>,
    last_release: Option<(u8, u32)>,
}
impl Grabs {
    fn register(binds: &[String], failed: &mut Vec<String>) -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let setup = conn.setup();
        let root = setup.roots.get(screen)?.root;
        let low = setup.min_keycode;
        let map = conn
            .get_keyboard_mapping(low, setup.max_keycode - low + 1)
            .ok()?
            .reply()
            .ok()?;
        let stride = usize::from(map.keysyms_per_keycode).max(1);
        let mut actions = HashMap::new();
        for (i, s) in binds.iter().enumerate() {
            if s == "Ctrl+F" || (!s.contains("Ctrl+") && !s.contains("Alt+")) {
                continue;
            }
            let Some((mods, key)) = combo(s).and_then(|(mods, sym)| {
                let index = map
                    .keysyms
                    .chunks_exact(stride)
                    .position(|keys| keys[0] == sym)?;
                Some((mods, low + index as u8))
            }) else {
                failed.push(s.clone());
                continue;
            };
            let id = (key, u16::from(mods));
            if actions.contains_key(&id) {
                failed.push(s.clone());
                continue;
            }
            let mut acquired = Vec::new();
            for extra in [
                ModMask::default(),
                ModMask::LOCK,
                ModMask::M2,
                ModMask::LOCK | ModMask::M2,
            ] {
                let mask = mods | extra;
                if conn
                    .grab_key(false, root, mask, key, GrabMode::ASYNC, GrabMode::ASYNC)
                    .ok()?
                    .check()
                    .is_err()
                {
                    break;
                }
                acquired.push(mask);
            }
            if acquired.len() == 4 {
                actions.insert(id, i);
            } else {
                for mask in acquired {
                    let _ = conn.ungrab_key(key, root, mask);
                }
                failed.push(s.clone());
            }
        }
        conn.flush().ok()?;
        Some(Self {
            conn,
            actions,
            last_release: None,
        })
    }
    fn poll(&mut self, events: &Sender<Event>, ctx: &Context) -> anyhow::Result<()> {
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                XEvent::KeyRelease(e) => self.last_release = Some((e.detail, e.time)),
                XEvent::KeyPress(e) => {
                    if self.last_release.take() == Some((e.detail, e.time)) {
                        continue;
                    }
                    let mask = u16::from(e.state)
                        & u16::from(ModMask::CONTROL | ModMask::M1 | ModMask::SHIFT);
                    if let Some(&i) = self.actions.get(&(e.detail, mask)) {
                        let _ = events.send(Event::Action(i));
                        ctx.request_repaint();
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Worker {
    pub(super) fn start(ctx: Context) -> Self {
        let (tx, commands) = unbounded::<Vec<String>>();
        let (events, rx) = unbounded();
        let handle = thread::spawn(move || {
            let mut grabs = None;
            loop {
                match commands.recv_timeout(Duration::from_millis(28)) {
                    Ok(mut binds) => {
                        for b in commands.try_iter() {
                            binds = b;
                        }
                        drop(grabs.take());
                        let mut failed = Vec::new();
                        grabs = Grabs::register(&binds, &mut failed);
                        if grabs.is_none() {
                            failed = binds;
                        }
                        if !failed.is_empty() {
                            let _ = events.send(Event::Unavailable(failed.join("、")));
                            ctx.request_repaint();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if grabs
                    .as_mut()
                    .is_some_and(|g| g.poll(&events, &ctx).is_err())
                {
                    grabs = None;
                    let _ = events.send(Event::Unavailable("X11".into()));
                    ctx.request_repaint();
                }
            }
        });
        Self {
            tx: Some(tx),
            rx,
            handle: Some(handle),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_requires_modifiers() {
        for s in ["Space", "Shift+A", "Ctrl+F", "Ctrl+F26"] {
            assert!(combo(s).is_none());
        }
        assert_eq!(
            combo("Ctrl+Alt+M"),
            Some((ModMask::CONTROL | ModMask::M1, 0x6d))
        );
        assert_eq!(combo("Ctrl+F9").unwrap().1, 0xffc6);
        assert_eq!(combo("Alt+Left").unwrap().1, 0xff51);
    }

    #[test]
    #[ignore = "Requires a private Xvfb display and xdotool"]
    fn linux_hotkeys() {
        assert_eq!(
            std::env::var("AURALISMUSIC_TEST_X11").unwrap(),
            std::env::var("DISPLAY").unwrap()
        );
        let binds = ["Space", "Ctrl+F", "Ctrl+Alt+M", "Ctrl+Right"].map(String::from);
        let mut failed = Vec::new();
        let mut keys = Grabs::register(&binds, &mut failed).unwrap();
        assert!(failed.is_empty() && keys.actions.len() == 2);
        // A second client cannot take over already registered combinations.
        let other = Grabs::register(&binds, &mut failed).unwrap();
        assert!(other.actions.is_empty() && failed == binds[2..]);
        drop(other);
        let (tx, rx) = unbounded();
        let ctx = Context::default();
        for (key, expected) in [("ctrl+alt+m", 2), ("ctrl+Right", 3)] {
            assert!(std::process::Command::new("xdotool")
                .args(["key", key])
                .status()
                .unwrap()
                .success());
            let until = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                keys.poll(&tx, &ctx).unwrap();
                if let Ok(event) = rx.try_recv() {
                    assert!(matches!(event,Event::Action(index) if index==expected));
                    break;
                }
                assert!(std::time::Instant::now() < until, "{key}");
                thread::sleep(Duration::from_millis(20));
            }
        }
        drop(keys);
        failed.clear();
        let rebound = Grabs::register(&binds, &mut failed).unwrap();
        assert!(failed.is_empty() && rebound.actions.len() == 2);
    }
}
