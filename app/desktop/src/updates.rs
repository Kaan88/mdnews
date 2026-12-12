//! Updates through the MD shared toolkit's updater: each release publishes `mdnews-update.txt`,
//! a manifest that names the new `mdnews.exe` and its SHA-256; the window looks for it at launch
//! and every `check_version_minutes`, offers the version in a bar, downloads the file, checks
//! the hash and swaps it in, then offers a restart. The installer stays for first installs.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use mdshared_app::updater::{self, App, Stage, Updates};
use mdshared_ui::infobar::{InfoBar, Severity};

pub const APP: App = App {
    name: "mdnews",
    version: env!("CARGO_PKG_VERSION"),
    manifest_url: "https://github.com/Kaan88/mdnews/releases/latest/download/mdnews-update.txt",
    manifest_env: "MDNEWS_UPDATE_MANIFEST",
    engine: None,
    extras: &[],
    // The per-user installer's entry (AppId in installer/mdnews.iss).
    uninstall_key: Some(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7A3E2C51-9B4D-4F0E-8C21-6D5B9E1A4F37}_is1"),
};

/// The bar's buttons.
pub const UPDATE: u32 = 1;
pub const RESTART: u32 = 2;

/// One GET for the updater, through the toolkit's downloader.
pub fn fetch(url: &str, max: usize, timeout: Duration) -> Result<Vec<u8>, String> {
    mdshared_fetch::fetch_file("mdnews", url, max, timeout)
}

/// The file a restart starts, set just before the window closes for it; `main` starts it once
/// the window and the engine are gone.
pub static RELAUNCH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The bar over the lists for the update as it stands, if it shows.
pub fn bar(updates: &Updates) -> Option<InfoBar> {
    let stage = updates.bar()?;
    let restart = updates.relaunch_target().is_some();
    let text = Updates::bar_label_with(&APP, stage, restart);
    Some(match stage {
        Stage::None => return None,
        Stage::Available(_) => InfoBar::new(Severity::Info, "Update available", text).action(UPDATE, updater::GO).side_actions(true),
        Stage::Installing(_) => InfoBar::new(Severity::Info, "Updating", text).closable(false),
        Stage::Installed(_) if restart => {
            InfoBar::new(Severity::Success, "Update installed", text).action(RESTART, mdshared_app::relaunch::RESTART).side_actions(true)
        }
        Stage::Installed(_) => InfoBar::new(Severity::Success, "Update installed", text),
    })
}

/// The minutes between automatic looks, from the settings; 0 is off.
pub fn interval(settings: &serde_json::Value) -> u64 {
    settings.get("check_version_minutes").and_then(|v| v.as_u64()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_one_the_updater_reads() {
        assert_eq!(APP.current_version().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_bar_follows_the_stage() {
        let mut u = Updates::default();
        assert!(bar(&u).is_none());
        for (stage, action) in [("available", Some(UPDATE)), ("installing", None), ("installed", Some(RESTART)), ("installed-plain", None)] {
            u.preview(stage);
            let b = bar(&u).expect("a bar");
            assert_eq!(b.actions().first().map(|a| a.id), action, "{stage}");
        }
        u.preview("available");
        u.dismiss();
        assert!(bar(&u).is_none());
    }

    #[test]
    fn a_published_manifest_offers_the_newer_version() {
        let manifest = "manifest: 1\nversion: 99.0.0\nwindows-x86_64.asset: mdnews.exe\n\
            windows-x86_64.url: https://github.com/Kaan88/mdnews/releases/download/v99.0.0/mdnews.exe\n\
            windows-x86_64.sha256: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n\
            linux-x86_64.asset: mdnews\n\
            linux-x86_64.url: https://github.com/Kaan88/mdnews/releases/download/v99.0.0/mdnews\n\
            linux-x86_64.sha256: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n";
        let offer = updater::offer(&APP, manifest.as_bytes(), &APP.current_version()).expect("valid");
        assert_eq!(offer.map(|o| o.version.to_string()), Some("99.0.0".to_string()));
        let old = manifest.replace("99.0.0", "0.0.1");
        assert_eq!(updater::offer(&APP, old.as_bytes(), &APP.current_version()).unwrap(), None);
    }
}
