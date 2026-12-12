//! The tray icon and the system notifications, from the toolkit's `tray` and `notify`. The
//! icon shows or hides the window, its tooltip carries the speed, and its menu has the few
//! things the Win32 tray menu has: show, pause, connect and exit. What the person does arrives
//! on the system's threads and wakes the window through its proxy.

use mdnews_core::snapshot::Snapshot;
use mdshared_text::image::{self, Image, Limits};
use mdshared_ui::menu::Item;
use mdshared_ui::notify::{self, Notification, Notifier};
use mdshared_ui::tray::{self, Tray};

pub const SHOW: u32 = 1;
pub const PAUSE: u32 = 2;
pub const CONNECT: u32 = 3;
pub const EXIT: u32 = 9;

const ICON: &[u8] = include_bytes!("../../assets/mdnews-32.png");

pub fn icon() -> Option<Image> {
    image::decode(ICON, Limits::DEFAULT).ok()
}

/// The tooltip: the name, and the speed while downloading when the setting asks for it.
pub fn tooltip(snap: &Snapshot) -> String {
    let speed = snap.settings.get("speed_in_tray").and_then(|v| v.as_bool()).unwrap_or(true);
    if speed && snap.connected && !snap.paused && snap.speed_bps > 0.0 {
        format!("mdnews: {:.1} Mbit/s", snap.speed_bps * 8.0 / 1e6)
    } else if snap.paused {
        "mdnews: paused".into()
    } else {
        "mdnews".into()
    }
}

pub fn menu(snap: &Snapshot, hidden: bool) -> Vec<Item<u32>> {
    vec![
        Item::new(SHOW, if hidden { "Show mdnews" } else { "Hide mdnews" }),
        Item::new(PAUSE, "Pause downloading").checked(snap.paused).sep(),
        Item::new(CONNECT, "Connected").checked(snap.connected),
        Item::new(EXIT, "Exit").sep(),
    ]
}

/// The icon, the notifier and what was last given to them, so a change is sent only once.
pub struct Presence {
    pub tray: Option<Tray>,
    pub notifier: Option<Notifier>,
    shown: (String, Vec<(u32, String, bool)>),
}

impl Presence {
    pub fn open(wake: impl Fn() + Send + Sync + Clone + 'static) -> Presence {
        let tray = icon().and_then(|i| Tray::new_background(&tray::Identity { name: "mdnews", id: "mdnews" }, &i, wake.clone()).ok());
        let notifier = Notifier::new_background(&notify::Identity { name: "mdnews", app_id: "mdnews", icon: None }, wake).ok();
        Presence { tray, notifier, shown: (String::new(), Vec::new()) }
    }

    /// Whether the icon is up, so closing the window can leave it in the tray.
    pub fn shown(&self) -> bool {
        self.tray.as_ref().is_some_and(|t| t.presence() != tray::Presence::Hidden)
    }

    pub fn update(&mut self, snap: &Snapshot, hidden: bool) {
        let Some(t) = &mut self.tray else { return };
        let tip = tooltip(snap);
        let items = menu(snap, hidden);
        let key: Vec<(u32, String, bool)> = items.iter().map(|i| (i.id, i.label.clone(), i.checked)).collect();
        if tip != self.shown.0 {
            let _ = t.set_tooltip(&tip);
            self.shown.0 = tip;
        }
        if key != self.shown.1 {
            let _ = t.set_menu(&items);
            self.shown.1 = key;
        }
    }

    pub fn notify(&mut self, title: &str, text: &str) {
        if let Some(n) = &mut self.notifier {
            let _ = n.show(&Notification::new(title, text));
        }
    }

    pub fn events(&self) -> Vec<tray::Event> {
        self.tray.as_ref().map(Tray::events).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdnews_core::engine::showcase_engine;
    use mdnews_core::host::EngineHost;

    #[test]
    fn the_icon_decodes() {
        let i = icon().expect("icon");
        assert_eq!(i.pixel(0, 0).map(|p| p.len()), Some(4));
    }

    #[test]
    fn the_tooltip_carries_the_speed_while_downloading() {
        let mut host = EngineHost::new(showcase_engine());
        host.pump_local();
        let mut snap = host.handle().snapshot();
        snap.connected = true;
        snap.paused = false;
        snap.speed_bps = 5_000_000.0;
        assert_eq!(tooltip(&snap), "mdnews: 40.0 Mbit/s");
        snap.paused = true;
        assert_eq!(tooltip(&snap), "mdnews: paused");
        assert_eq!(menu(&snap, true)[0].label, "Show mdnews");
    }
}
