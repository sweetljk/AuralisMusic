//! Carbon shortcuts must be registered and unregistered on the AppKit thread.
//! Only explicit combinations are registered. No keyboard monitor is installed.
use eframe::egui::Context;
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;

pub enum Event {
    Action(usize),
    Unavailable(String),
}

#[derive(Default)]
pub struct Global {
    current: Vec<String>,
    registered: HashMap<u32, (HotKey, usize)>,
    manager: Option<GlobalHotKeyManager>,
}

fn eligible(key: &str) -> bool {
    !matches!(
        key,
        "Cmd+F" | "Ctrl+F" | "Cmd+Q" | "Cmd+W" | "Cmd+O" | "Cmd+Shift+O"
    ) && key.split('+').any(|k| matches!(k, "Cmd" | "Ctrl" | "Alt"))
}

impl Global {
    fn clear(&mut self) {
        if let Some(manager) = &self.manager {
            for (_, (key, _)) in self.registered.drain() {
                let _ = manager.unregister(key);
            }
        }
    }

    pub fn poll(&mut self, _ctx: &Context, binds: &[String]) -> Vec<Event> {
        let mut events = Vec::new();
        if self.current != binds {
            self.clear();
            self.current = binds.to_vec();
            // Discard events for bindings that have just been retired.
            while GlobalHotKeyEvent::receiver().try_recv().is_ok() {}
            if !binds.is_empty() && self.manager.is_none() {
                self.manager = GlobalHotKeyManager::new().ok();
            }
            for (index, name) in binds.iter().enumerate().filter(|(_, s)| eligible(s)) {
                if let (Some(manager), Ok(key)) = (&self.manager, name.parse::<HotKey>()) {
                    if manager.register(key).is_ok() {
                        self.registered.insert(key.id(), (key, index));
                        continue;
                    }
                }
                events.push(Event::Unavailable(name.clone()));
            }
        }
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            if event.state() == HotKeyState::Pressed {
                if let Some((_, index)) = self.registered.get(&event.id()) {
                    events.push(Event::Action(*index));
                }
            }
        }
        events
    }
}

impl Drop for Global {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_editing_and_app_shortcuts() {
        for key in ["Space", "Shift+G", "Cmd+Q", "Cmd+F", "Ctrl+F", "Cmd+O"] {
            assert!(!eligible(key));
        }
        for key in ["Cmd+Alt+Left", "Ctrl+Right", "Alt+Up", "Cmd+Alt+M"] {
            assert!(eligible(key));
            assert!(key.parse::<HotKey>().is_ok());
        }
    }
}
