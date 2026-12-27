//! Opt-in system shortcut registration. The app never installs a global keyboard hook.
use crossbeam_channel::{unbounded, Receiver, RecvTimeoutError, Sender};
use eframe::egui::Context;
use std::{thread, time::Duration};
#[cfg(target_os = "linux")]
#[path = "hotkeys_linux.rs"]
mod linux;
#[cfg(windows)]
use std::ptr::null_mut;
#[cfg(windows)]
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    },
    WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
};

pub enum Event {
    Action(usize),
    Unavailable(String),
}
#[derive(Default)]
pub struct Global {
    current: Vec<String>,
    worker: Option<Worker>,
}
struct Worker {
    tx: Option<Sender<Vec<String>>>,
    rx: Receiver<Event>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.tx = None;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
impl Global {
    pub fn poll(&mut self, ctx: &Context, binds: &[String]) -> Vec<Event> {
        if self.current != binds {
            self.current = binds.to_vec();
            if binds.is_empty() {
                self.worker = None;
            } else {
                let worker = self
                    .worker
                    .get_or_insert_with(|| Worker::start(ctx.clone()));
                if let Some(tx) = &worker.tx {
                    let _ = tx.send(self.current.clone());
                }
            }
        }
        self.worker
            .as_ref()
            .map(|w| w.rx.try_iter().collect())
            .unwrap_or_default()
    }
}
#[cfg(windows)]
fn combo(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut pieces = s.split('+');
    let key = pieces.next_back()?;
    for m in pieces {
        mods |= match m {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            _ => return None,
        }
    }
    if mods & (MOD_CONTROL | MOD_ALT) == 0 {
        return None;
    }
    let vk = match key {
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Space" => 0x20,
        "Enter" => 0x0d,
        "Tab" => 9,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Insert" => 0x2d,
        "Comma" => 0xbc,
        "Period" => 0xbe,
        "Minus" => 0xbd,
        "Equals" | "Plus" => 0xbb,
        "Slash" => 0xbf,
        "OpenBracket" => 0xdb,
        "CloseBracket" => 0xdd,
        "Backslash" => 0xdc,
        "Semicolon" => 0xba,
        "Quote" => 0xde,
        "Backtick" => 0xc0,
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
            k.as_bytes()[0].to_ascii_uppercase() as u32
        }
        k if k.starts_with('F') => {
            (k[1..]
                .parse::<u32>()
                .ok()
                .filter(|x| (1..=24).contains(x))?)
                + 0x6f
        }
        _ => return None,
    };
    Some((mods | MOD_NOREPEAT, vk))
}
#[cfg(windows)]
impl Worker {
    fn start(ctx: Context) -> Self {
        let (tx, commands) = unbounded::<Vec<String>>();
        let (events, rx) = unbounded();
        let handle = thread::spawn(move || {
            let mut ids = Vec::new();
            loop {
                match commands.recv_timeout(Duration::from_millis(28)) {
                    Ok(mut binds) => {
                        for b in commands.try_iter() {
                            binds = b
                        }
                        for id in ids.drain(..) {
                            unsafe {
                                UnregisterHotKey(null_mut(), id);
                            }
                        }
                        let mut failed = Vec::new();
                        for (index, key) in binds.iter().enumerate() {
                            // Keep ordinary typing, navigation in text editors, and
                            // the default Find shortcut available to other apps.
                            if key == "Ctrl+F" || (!key.contains("Ctrl+") && !key.contains("Alt+"))
                            {
                                continue;
                            }
                            let id = index as i32 + 1;
                            if combo(key).is_some_and(|(mods, vk)| unsafe {
                                RegisterHotKey(null_mut(), id, mods, vk) != 0
                            }) {
                                ids.push(id)
                            } else {
                                failed.push(key.as_str())
                            }
                        }
                        if !failed.is_empty() {
                            let _ = events.send(Event::Unavailable(failed.join("、")));
                            ctx.request_repaint()
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                // Only read WM_HOTKEY messages sent to this worker.
                let mut event: MSG = unsafe { std::mem::zeroed() };
                while unsafe {
                    PeekMessageW(&mut event, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE)
                } != 0
                {
                    if event.message == WM_HOTKEY && ids.contains(&(event.wParam as i32)) {
                        let _ = events.send(Event::Action(event.wParam - 1));
                        ctx.request_repaint();
                    }
                }
            }
            for id in ids {
                unsafe {
                    UnregisterHotKey(null_mut(), id);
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
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn registration_requires_modifiers() {
        assert_eq!(combo("Space"), None);
        assert_eq!(combo("Shift+A"), None);
        assert_eq!(
            combo("Ctrl+Alt+M"),
            Some((MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 77))
        );
        assert_eq!(combo("Ctrl+F9").unwrap().1, 0x78);
        assert!(combo("Ctrl+F26").is_none());
        assert_eq!(combo("Alt+Left").unwrap().1, 0x25);
    }
}
