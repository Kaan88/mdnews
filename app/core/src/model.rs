use chrono::{DateTime, Datelike, Local, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
pub const APP_NAME: &str = "mdnews";
pub const VERSION: &str = "1.1.0-beta.1";
/// GitHub `owner/name` used for the Home button and the update check.
pub const HOME_REPO: &str = "Kaan88/mdnews";
pub const HOME_URL: &str = "https://github.com/Kaan88/mdnews";
pub const BUILD_DATE: &str = "2026-12-12";
pub const MAX_SPEED_KBPS: f64 = 55.0;
pub const MAX_SPEED_MBPS: f64 = 0.44;
#[allow(dead_code)]
pub const MAX_SPEED_BPS: f64 = 55_000.0;
#[allow(dead_code)]
pub const SPEED_LIMIT_STEP_BPS: f64 = 5_500.0;
/// 0.44 Mbit/s expressed in bytes per second (0.44 * 125000).
pub const BPS_PER_MBPS: f64 = 125_000.0;
/// Function 0x8345d4 keeps a four-sample, one-second speed average.
pub const SPEED_SAMPLE_COUNT: usize = 4;
/// Function 0x8345d4 raises the ceiling for at most 60 one-second ticks
/// when the configured maximum speed is 0 (Auto).
pub const AUTO_SPEED_WINDOW_TICKS: u32 = 60;
pub const DEFAULT_CONNECTIONS: u32 = 8;
pub const MAX_CONNECTIONS_PER_SERVER: u32 = 200;
pub const SSL_PORT: u16 = 563;
pub const PLAIN_PORT: u16 = 119;
pub const CONNECTION_TIMEOUT: u32 = 30;
pub const RETRY_COUNT: u32 = 0;
pub const RETRY_DELAY: u32 = 5;
pub const LOW_FREE_SPACE_MB: u64 = 1000;
pub const AUTOSAVE_MINUTES: u32 = 5;
pub const LOG_KEEP_DAYS: u32 = 7;
pub const LOG_MAX_LINES: usize = 200;
pub const MINUTE_STATS_MS: u64 = 60_000;
pub const HOUR_STATS_MS: u64 = 3_600_000;
pub const SCHEDULE_SLOTS: usize = 48;
pub const SCHEDULE_SLOT_MINUTES: u32 = 30;
pub const THREAD_PANEL_HEIGHT: f32 = 278.0;
pub const STATUS_BAR_HEIGHT: f32 = 21.0;
pub const TOOLBAR_HEIGHT: f32 = 55.0;
pub const TOOLBAR_BUTTON_WIDTH: f32 = 55.0;
pub const TOOLBAR_BUTTON_HEIGHT: f32 = 53.0;
pub const DQ_TOOLBAR_HEIGHT: f32 = 30.0;
pub const TAB_BAR_HEIGHT: f32 = 26.0;
#[allow(dead_code)]
pub const CLIENT_WIDTH: f32 = 1490.0;
#[allow(dead_code)]
pub const CLIENT_HEIGHT: f32 = 668.0;
pub const SAVED_WIDTH: f32 = 1285.0;
pub const SAVED_HEIGHT: f32 = 881.0;
pub const QUEUE_COLUMN_WIDTHS: [f32; 12] = [
    390.0, 95.0, 95.0, 95.0, 95.0, 151.0, 95.0, 220.0, 38.0, 95.0, 50.0, 50.0,
];
pub const QUEUE_COLUMN_NAMES: [&str; 12] = [
    "Subject",
    "Size",
    "Parts",
    "Age",
    "Group",
    "Poster",
    "Status",
    "Download folder",
    "Unrar",
    "Execute",
    "Delete archives",
    "Posted on",
];
pub const MB: f64 = 1024.0 * 1024.0;
pub const GB: f64 = MB * 1024.0;
pub const TB: f64 = GB * 1024.0;

/// Custom limits use decimal MB/s and must produce a finite positive byte rate.
pub fn valid_custom_speed(mbs: f64) -> bool {
    mbs.is_finite() && mbs > 0.0 && (mbs * 1_000_000.0).is_finite()
}

/// Function 0x817178: `trunc(tag * MaxSpeedMbps / 10 * 125000)`.
/// Tag 0 is "No limit" and yields 0 (unthrottled).
pub fn speed_limit_bps(tag: u8, ceiling_mbps: f64) -> f64 {
    (tag as f64 * ceiling_mbps / 10.0 * BPS_PER_MBPS).trunc()
}

/// Functions 0x817178 and 0x835e38 divide the global limit by the number of
/// active connections; zero active connections means no per-connection limit.
pub fn per_connection_limit(global_bps: f64, active_connections: u32) -> f64 {
    if active_connections > 0 {
        (global_bps / active_connections as f64).trunc()
    } else {
        0.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemStatus {
    Queued,
    Downloading,
    Paused,
    Repairing,
    Unpacking,
    Completed,
    Incomplete,
    Error,
}
impl ItemStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Paused => "Paused",
            Self::Repairing => "Repairing",
            Self::Unpacking => "Unpacking",
            Self::Completed => "Download complete",
            Self::Incomplete => "Incomplete",
            Self::Error => "Error!",
        }
    }
    pub fn is_active(self) -> bool {
        matches!(self, Self::Downloading | Self::Repairing | Self::Unpacking)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Segment {
    pub number: u32,
    pub bytes: u64,
    pub id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueFile {
    pub name: String,
    pub bytes: u64,
    pub downloaded: f64,
    pub parts: u32,
    #[serde(default)]
    pub segments: Vec<Segment>,
    /// A PAR2 recovery volume kept back until a repair needs it
    /// (`par2_on_demand`).
    #[serde(default)]
    pub held: bool,
    /// Already on disk: a later download round of the collection skips it.
    #[serde(default)]
    pub done: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collection {
    pub id: u64,
    pub subject: String,
    pub total_bytes: u64,
    pub downloaded: f64,
    pub parts: u32,
    pub age_days: f64,
    pub group: String,
    pub poster: String,
    pub status: ItemStatus,
    pub folder: String,
    #[serde(default)]
    pub unrar_folder: String,
    pub unrar: bool,
    /// Older queues used `unrar` as eligibility under the global default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpack_override: Option<bool>,
    pub execute: String,
    #[serde(default)]
    pub execute_done: bool,
    pub expanded: bool,
    pub files: Vec<QueueFile>,
    pub posted_on: String,
    pub delete_archives: bool,
    pub password: String,
    pub source: String,
}
impl Collection {
    pub fn unpack_after_download(&self, default: bool) -> bool {
        self.unpack_override.unwrap_or(default && self.unrar)
    }
    pub fn progress(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.downloaded / self.total_bytes as f64).clamp(0.0, 1.0) as f32
    }
    pub fn remaining(&self) -> f64 {
        (self.total_bytes as f64 - self.downloaded).max(0.0)
    }
    pub fn advance(&mut self, bytes: f64) {
        if self.total_bytes == 0 {
            return;
        }
        self.downloaded = (self.downloaded + bytes).min(self.total_bytes as f64);
        let mut left = bytes;
        for file in &mut self.files {
            if left <= 0.0 {
                break;
            }
            let room = file.bytes as f64 - file.downloaded;
            if room > 0.0 {
                let add = room.min(left);
                file.downloaded += add;
                left -= add;
            }
        }
        if self.downloaded >= self.total_bytes as f64 {
            self.downloaded = self.total_bytes as f64;
            for file in &mut self.files {
                file.downloaded = file.bytes as f64;
            }
            self.status = ItemStatus::Completed;
        }
    }
    pub fn file(&self, index: usize) -> Option<&QueueFile> {
        self.files.get(index)
    }
    pub fn has_segments(&self) -> bool {
        self.files.iter().any(|f| !f.segments.is_empty())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ThreadRow {
    pub number: u32,
    pub action: String,
    pub description: String,
    pub status: String,
    pub server: String,
}
#[derive(Clone, Debug)]
pub struct Par2Set {
    pub name: String,
    pub size_mb: f64,
    pub blocks: u32,
    pub info: String,
    pub unrar: bool,
    pub progress: f32,
    pub status: String,
    pub folder: String,
    pub collection_id: Option<u64>,
}
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub time: String,
    pub level: String,
    pub message: String,
}
#[derive(Clone, Debug)]
pub struct RssItem {
    pub name: String,
    pub date: String,
    pub description: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Server {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub connections: u32,
    pub ssl: bool,
    pub auth: bool,
    pub username: String,
    pub password: String,
    pub enabled: bool,
    pub level: u32,
    pub max_age: u32,
    pub select_group: bool,
    pub article_cmd: bool,
    pub connected_idle: bool,
    pub nic: String,
    pub purpose: String,
    /// Monthly data cap in GB (0 = none); the server is skipped once
    /// `used_bytes` reaches it.
    pub quota_gb: u32,
    /// Bytes downloaded from this server in `quota_month` (YYYY-MM).
    pub used_bytes: u64,
    pub quota_month: String,
}

impl Server {
    pub fn connection_count(&self) -> u32 { self.connections.clamp(1, MAX_CONNECTIONS_PER_SERVER) }
    /// Whether this server can be used for a post `age_days` old this month.
    pub fn usable_for(&self, age_days: f64, month: &str) -> bool {
        let within_retention = self.max_age == 0 || age_days <= self.max_age as f64;
        let used = if self.quota_month == month { self.used_bytes } else { 0 };
        let within_quota = self.quota_gb == 0 || used < self.quota_gb as u64 * 1_000_000_000;
        within_retention && within_quota
    }
}
impl Default for Server {
    fn default() -> Self {
        // New installs start unconfigured; the account lives in the local,
        // gitignored settings file. The saved profile in the original uses SSL
        // on port 563 with eight connections.
        Self {
            name: "Usenet".into(),
            address: String::new(),
            port: SSL_PORT,
            connections: DEFAULT_CONNECTIONS,
            ssl: true,
            auth: true,
            username: String::new(),
            password: String::new(),
            enabled: false,
            level: 0,
            max_age: 0,
            select_group: false,
            article_cmd: false,
            connected_idle: true,
            nic: "default".into(),
            purpose: "Level 0 (Primary)".into(),
            quota_gb: 0,
            used_bytes: 0,
            quota_month: String::new(),
        }
    }
}
pub fn app_base() -> PathBuf {
    // The server (and its Docker image) keeps settings, queue and logs in a
    // config folder of its own instead of beside the executable.
    if let Some(dir) = std::env::var_os("NQ_CONFIG").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(mut exe_dir) = exe.parent() {
            if exe_dir.file_name().and_then(|s| s.to_str()) == Some("deps") {
                if let Some(parent) = exe_dir.parent() {
                    exe_dir = parent;
                }
            }
            let name = exe_dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "debug" || name == "release" {
                if let Some(project) = exe_dir.parent().and_then(|p| p.parent()) {
                    return project.to_path_buf();
                }
            }
            return exe_dir.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Move a path saved under an older project directory into this app folder.
fn rebase_app_path(path: &str, base: &Path) -> String {
    let lower = path.to_ascii_lowercase();
    if let Some(idx) = lower.find("\\app\\") {
        let project = lower[..idx].rsplit('\\').next().unwrap_or("");
        if project == "altbinz" || project == "altbinz-copy" {
            let rest = &path[idx + "\\app\\".len()..];
            return base.join(rest).to_string_lossy().to_string();
        }
    }
    path.to_string()
}

#[derive(Clone, Debug, Default)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub kind: String,
    pub address: String,
    pub port: u16,
    pub auth: bool,
    pub username: String,
    pub password: String,
}

impl ProxyConfig {
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            enabled: settings.proxy_enabled,
            kind: settings.proxy_kind.clone(),
            address: settings.proxy_address.clone(),
            port: settings.proxy_port,
            auth: settings.proxy_auth,
            username: settings.proxy_username.clone(),
            password: settings.proxy_password.clone(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled && !self.address.trim().is_empty()
    }
}

/// Settings never shown or changed over the API.
/// Never shown to or changed by a remote front end (the web access settings
/// included: a browser must not open or widen its own access).
pub const PRIVATE_SETTINGS: &[&str] =
    &["servers", "proxy_username", "proxy_password", "rss_urls", "notify_url", "web_access", "web_access_bind", "web_access_key"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub download_dir: String,
    pub nzb_dir: String,
    /// Reserved directory: created on startup; payloads/resume sidecars use download_dir.
    pub temp_dir: String,
    pub unrar_dir: String,
    pub max_speed_kbps: f64,
    pub max_speed_mbps: f64,
    pub retry_count: u32,
    pub retry_delay: u32,
    pub low_free_space_mb: u64,
    pub autosave_minutes: u32,
    pub skip_existing: bool,
    pub dblclick_expand: bool,
    /// Desktop only: one process per configuration folder.
    pub single_instance: bool,
    pub minimize_to_tray: bool,
    pub minimize_to_tray_on_close: bool,
    pub tray_balloon: bool,
    pub speed_in_tray: bool,
    /// Colour theme: "system" (follow Windows), "light" or "dark".
    pub ui_theme: String,
    /// 0 turns the periodic version check off.
    pub check_version_minutes: u32,
    /// Install a newer release by itself once nothing is downloading.
    pub auto_update: bool,
    pub clear_history_on_exit: bool,
    pub log_enabled: bool,
    pub log_to_file: bool,
    pub keep_log_days: u32,
    pub max_log_lines: usize,
    pub detailed_log: bool,
    pub par2_checking: bool,
    pub par2_repairing: bool,
    pub cleanup_after_repair: bool,
    /// Download only the PAR2 index first; fetch recovery volumes when a
    /// verify finds damage, and only as many blocks as the repair needs.
    pub par2_on_demand: bool,
    /// Stop a download once more articles are missing than its PAR2
    /// recovery volumes can rebuild.
    pub abort_hopeless: bool,
    /// Check every article with STAT before downloading a collection.
    pub precheck_articles: bool,
    /// Extract RAR volumes while the rest of the set downloads.
    pub direct_unpack: bool,
    /// What to do with an NZB whose name is already in the history or the
    /// queue: 0 = nothing, 1 = warn, 2 = add it paused.
    pub duplicate_check: u8,
    /// Webhook for finished/failed jobs. An ntfy URL gets a plain-text POST
    /// with a Title header; anything else gets JSON {title, text}.
    pub notify_url: String,
    /// Desktop only: serve the JSON API and the egui web UI from inside the app.
    pub web_access: bool,
    /// Address and port for web access, e.g. `0.0.0.0:8480`.
    pub web_access_bind: String,
    /// API key / login password for web access (required off loopback).
    pub web_access_key: String,
    /// After a clean unpack, move the output to `sort_folder/<sort_pattern>`
    /// (empty folder = off). Tokens: {name} {title} {year} {date} {group}.
    pub sort_folder: String,
    pub sort_pattern: String,
    pub auto_unrar: bool,
    pub create_dir_nzb_name: bool,
    pub create_dir_group_name: bool,
    pub create_dir_archive_name: bool,
    pub auto_rename_to_collection: bool,
    pub delete_empty_folder: bool,
    pub pause_while_unraring: bool,
    pub move_files_to_unrar: String,
    pub delete_files_after_unrar: String,
    pub overwrite_existing: bool,
    pub delete_archives: bool,
    pub strip_root: bool,
    pub rename_existing: bool,
    pub unrar_to_different: bool,
    pub proxy_enabled: bool,
    pub proxy_address: String,
    pub proxy_port: u16,
    pub proxy_kind: String,
    pub proxy_auth: bool,
    pub proxy_username: String,
    pub proxy_password: String,
    pub queue_bytes_mode: u8,
    pub speed_bytes_mode: u8,
    pub transfered_bytes_mode: u8,
    pub thread_list_height: f32,
    pub thread_list_visible: bool,
    pub show_tabs: [bool; 5],
    pub column_visible: [bool; 12],
    pub column_widths: [f32; 12],
    pub servers: Vec<Server>,
    pub notes: String,
    pub scheduler: [String; 7],
    pub scheduler_enabled: bool,
    pub shutdown_method: String,
    pub auto_import_folder: String,
    pub delete_nzb_after_import: bool,
    pub auto_import_paused: bool,
    pub case_insensitive_filters: bool,
    pub rss_refresh_minutes: u32,
    #[serde(default)]
    pub rss_urls: Vec<String>,
    #[serde(default)]
    pub rss_filters: String,
    pub default_execute: String,
    pub hide_execute_window: bool,
    pub article_cache_mb: u32,
    pub cache_cleanup_minutes: u32,
    pub download_priority: u32,
    /// Unused since the Explorer tab was removed; kept so old files load.
    pub exp_folders_visible: bool,
    pub exp_folders_width: f32,
    /// The new window's place on the desktop (the toolkit's window-state value); empty until it
    /// has been moved or resized once.
    pub window_state: String,
    /// The new window's list columns (order, widths, hidden, sort), one toolkit value per list.
    pub table_layouts: std::collections::BTreeMap<String, String>,
    pub startup_connect: bool,
    pub startup_speed_limit: Option<u8>,
    /// External tools; empty = find them (`tools/`, install folders, PATH).
    pub unrar_path: String,
    pub par2_path: String,
    pub sevenzip_path: String,
}
impl Default for Settings {
    fn default() -> Self {
        let base = app_base();
        let dir = |name: &str| base.join(name).to_string_lossy().to_string();
        let download = dir("download");
        Self {
            download_dir: download.clone(),
            nzb_dir: dir("nzb"),
            temp_dir: dir("temp"),
            unrar_dir: download.clone(),
            max_speed_kbps: MAX_SPEED_KBPS,
            max_speed_mbps: MAX_SPEED_MBPS,
            retry_count: RETRY_COUNT,
            retry_delay: RETRY_DELAY,
            low_free_space_mb: LOW_FREE_SPACE_MB,
            autosave_minutes: AUTOSAVE_MINUTES,
            skip_existing: true,
            dblclick_expand: false,
            single_instance: true,
            minimize_to_tray: true,
            minimize_to_tray_on_close: true,
            tray_balloon: true,
            speed_in_tray: true,
            ui_theme: "system".into(),
            check_version_minutes: 1440,
            auto_update: true,
            clear_history_on_exit: false,
            log_enabled: true,
            log_to_file: true,
            keep_log_days: LOG_KEEP_DAYS,
            max_log_lines: LOG_MAX_LINES,
            detailed_log: true,
            par2_checking: true,
            par2_repairing: true,
            cleanup_after_repair: true,
            par2_on_demand: true,
            abort_hopeless: true,
            precheck_articles: false,
            direct_unpack: false,
            duplicate_check: 1,
            notify_url: String::new(),
            web_access: false,
            web_access_bind: "0.0.0.0:8480".into(),
            web_access_key: String::new(),
            sort_folder: String::new(),
            sort_pattern: "{title} ({year})".into(),
            auto_unrar: false,
            create_dir_nzb_name: false,
            create_dir_group_name: false,
            create_dir_archive_name: false,
            auto_rename_to_collection: true,
            delete_empty_folder: false,
            pause_while_unraring: false,
            move_files_to_unrar: String::new(),
            delete_files_after_unrar: String::new(),
            overwrite_existing: false,
            delete_archives: false,
            strip_root: true,
            rename_existing: true,
            unrar_to_different: false,
            proxy_enabled: false,
            proxy_address: String::new(),
            proxy_port: 8080,
            proxy_kind: "http".into(),
            proxy_auth: false,
            proxy_username: String::new(),
            proxy_password: String::new(),
            queue_bytes_mode: 1,
            speed_bytes_mode: 3,
            transfered_bytes_mode: 0,
            thread_list_height: THREAD_PANEL_HEIGHT,
            thread_list_visible: true,
            show_tabs: [true; 5],
            column_visible: [
                true, true, true, true, true, true, true, true, true, true, false, false,
            ],
            column_widths: QUEUE_COLUMN_WIDTHS,
            servers: vec![Server::default()],
            notes: String::new(),
            scheduler: std::array::from_fn(|_| "1".repeat(SCHEDULE_SLOTS)),
            scheduler_enabled: false,
            shutdown_method: "Exit".into(),
            auto_import_folder: String::new(),
            delete_nzb_after_import: false,
            auto_import_paused: false,
            case_insensitive_filters: true,
            rss_refresh_minutes: 15,
            rss_urls: Vec::new(),
            rss_filters: String::new(),
            default_execute: String::new(),
            hide_execute_window: false,
            article_cache_mb: 0,
            cache_cleanup_minutes: 30,
            download_priority: 3,
            exp_folders_visible: true,
            exp_folders_width: 250.0,
            window_state: String::new(),
            table_layouts: Default::default(),
            startup_connect: false,
            startup_speed_limit: None,
            unrar_path: String::new(),
            par2_path: String::new(),
            sevenzip_path: String::new(),
        }
    }
}
impl Settings {
    pub fn load() -> Self {
        let path = settings_path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(mut s) = serde_json::from_str::<Settings>(&text) {
                let mut changed = false;
                if s.download_dir.is_empty() {
                    s.download_dir = Settings::default().download_dir;
                    changed = true;
                }
                // The project was renamed from altbinz-copy to mdnews. Saved
                // settings can still point at the old app/ directory, which
                // makes downloads and unrar look in the wrong place.
                let base = app_base();
                for value in [
                    &mut s.download_dir,
                    &mut s.nzb_dir,
                    &mut s.temp_dir,
                    &mut s.unrar_dir,
                ] {
                    let rebased = rebase_app_path(value, &base);
                    if rebased != *value {
                        *value = rebased;
                        changed = true;
                    }
                }
                let is_old_demo = s.servers.len() == 1
                    && s.servers[0].address.eq_ignore_ascii_case("news.example.com");
                if is_old_demo {
                    s.servers[0] = Server::default();
                    changed = true;
                }
                if s.servers.is_empty() {
                    s.servers.push(Server::default());
                    changed = true;
                }
                for server in &mut s.servers {
                    let count = server.connection_count();
                    if server.connections != count { server.connections = count; changed = true; }
                }
                if changed {
                    s.save();
                }
                return s;
            }
        }
        Self::default()
    }
    /// The settings without anything private: server accounts, proxy
    /// login, feed URLs and the notification URL.
    pub fn public_json(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Some(map) = value.as_object_mut() {
            for key in PRIVATE_SETTINGS {
                map.remove(*key);
            }
        }
        value
    }

    /// These settings with the keys of `patch` replaced. Private and
    /// unknown keys are refused, as are values of the wrong type.
    pub fn merged(&self, patch: &serde_json::Value) -> Result<Settings, String> {
        let patch = patch.as_object().ok_or("send a JSON object")?;
        let mut value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let map = value.as_object_mut().ok_or("settings are not an object")?;
        for (key, new) in patch {
            if PRIVATE_SETTINGS.contains(&key.as_str()) {
                return Err(format!("{key} cannot be changed through the API"));
            }
            match map.get_mut(key) {
                Some(slot) => *slot = new.clone(),
                None => return Err(format!("unknown setting {key}")),
            }
        }
        serde_json::from_value(value).map_err(|e| format!("bad value: {e}"))
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = atomic_write(&settings_path(), text.as_bytes());
        }
    }
    pub fn enabled_servers(&self) -> Vec<&Server> {
        self.servers.iter().filter(|s| s.enabled).collect()
    }
    pub fn total_connections(&self) -> u32 {
        self.servers
            .iter()
            .filter(|s| s.enabled)
            .map(|s| s.connection_count())
            .sum::<u32>()
            .max(1)
    }
}
/// A data file beside the executable (or in `NQ_CONFIG`), named `mdnews-<name>`.
///
/// The app was called NewsQueue before 2026-12-12 and kept the same files as
/// `newsqueue-<name>`: when only the old file exists it is renamed once, so
/// settings, queue, history and statistics carry over.
pub fn data_file(name: &str) -> PathBuf {
    data_file_in(&app_base(), name)
}

pub fn data_file_in(base: &Path, name: &str) -> PathBuf {
    let path = base.join(format!("mdnews-{name}"));
    if !path.exists() {
        let legacy = base.join(format!("newsqueue-{name}"));
        if legacy.exists() {
            let _ = std::fs::rename(&legacy, &path);
        }
    }
    path
}

/// Persist a complete replacement beside the destination, then atomically rename.
/// An interrupted write leaves the previous settings/queue intact.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn settings_path() -> PathBuf {
    data_file("settings.json")
}

pub fn queue_state_path() -> PathBuf {
    data_file("queue.json")
}

pub fn load_queue_state() -> Option<Vec<Collection>> {
    let text = std::fs::read_to_string(queue_state_path()).ok()?;
    let mut queue: Vec<Collection> = serde_json::from_str(&text).ok()?;
    let base = app_base();
    for collection in &mut queue {
        collection.folder = rebase_app_path(&collection.folder, &base);
        collection.unrar_folder = rebase_app_path(&collection.unrar_folder, &base);
    }
    Some(queue)
}

pub fn save_queue_state_checked(queue: &[Collection]) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(queue).map_err(std::io::Error::other)?;
    atomic_write(&queue_state_path(), &bytes)
}
pub fn save_queue_state(queue: &[Collection]) { let _ = save_queue_state_checked(queue); }
pub fn ensure_dirs(settings: &Settings) {
    for path in [
        &settings.download_dir,
        &settings.nzb_dir,
        &settings.temp_dir,
        &settings.unrar_dir,
    ] {
        let _ = std::fs::create_dir_all(path);
    }
}

pub fn prune_old_logs(keep_days: u32) {
    if keep_days == 0 {
        return;
    }
    let Ok(reader) = std::fs::read_dir(app_base().join("log")) else {
        return;
    };
    let cutoff = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(keep_days as u64 * 86_400));
    let Some(cutoff) = cutoff else { return };
    for entry in reader.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("log") {
            continue;
        }
        if entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .map(|modified| modified < cutoff)
            .unwrap_or(false)
        {
            let _ = std::fs::remove_file(path);
        }
    }
}
pub fn file_name_from_subject(subject: &str) -> String {
    if let Some(start) = subject.find('"') {
        if let Some(end) = subject[start + 1..].find('"') {
            return subject[start + 1..start + 1 + end].to_string();
        }
    }
    let mut s = subject.trim().to_string();
    if s.len() > 90 {
        s = s.chars().take(90).collect();
    }
    s
}
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The collection as an NZB file: every file with its group and segments.
pub fn nzb_xml(c: &Collection) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<nzb xmlns=\"http://www.newzbin.com/DTD/2003/nzb\">\n");
    for f in &c.files {
        xml.push_str(&format!(
            "  <file subject=\"{}\" poster=\"{}\" date=\"0\">\n    <groups><group>{}</group></groups>\n    <segments>\n",
            xml_escape(&f.name),
            xml_escape(&c.poster),
            xml_escape(&c.group)
        ));
        for s in &f.segments {
            xml.push_str(&format!("      <segment bytes=\"{}\" number=\"{}\">{}</segment>\n", s.bytes, s.number, xml_escape(&s.id)));
        }
        xml.push_str("    </segments>\n  </file>\n");
    }
    xml.push_str("</nzb>\n");
    xml
}

pub fn sanitize_folder(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '(' | ')' | '[' | ']') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    let out = out.trim().trim_matches('.').to_string();
    if out.is_empty() {
        "collection".into()
    } else {
        out
    }
}
#[derive(Clone, Debug)]
pub struct ParsedFile {
    pub name: String,
    pub bytes: u64,
    pub parts: u32,
    pub segments: Vec<Segment>,
}
#[derive(Clone, Debug, Default)]
pub struct ParsedNzb {
    pub name: String,
    pub total_bytes: u64,
    pub parts: u32,
    pub group: String,
    pub poster: String,
    pub posted_on: String,
    pub age_days: f64,
    pub files: Vec<ParsedFile>,
    /// Archive password from `<meta type="password">` or a `{{password}}`
    /// suffix in the file name; empty when the NZB carries none.
    pub password: String,
}
#[derive(Default)]
struct NzbFileDraft {
    subject: String,
    bytes: u64,
    parts: u32,
    segments: Vec<Segment>,
    numbers: std::collections::HashSet<u32>,
    ids: std::collections::HashSet<String>,
}
/// What a reference in XML text (`&amp;`, `&#64;`) stands for. The reader gives each one as an event of its
/// own, between the pieces of text around it. `None` for a name XML does not define, or a number that is no
/// character.
pub(crate) fn xml_reference(reference: &quick_xml::events::BytesRef<'_>) -> Option<char> {
    if reference.is_char_ref() {
        return reference.resolve_char_ref().ok().flatten();
    }
    match reference.as_ref() {
        b"amp" => Some('&'),
        b"lt" => Some('<'),
        b"gt" => Some('>'),
        b"quot" => Some('"'),
        b"apos" => Some('\''),
        _ => None,
    }
}

fn local_xml_name(name: &[u8]) -> &[u8] {
    name.rsplit(|byte| *byte == b':').next().unwrap_or(name)
}

pub fn parse_nzb(path: &Path) -> Result<ParsedNzb, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut reader = quick_xml::Reader::from_str(&text);
    // A bare "&" is refused below where the text is used, not in a title nobody reads.
    reader.config_mut().allow_dangling_amp = true;
    let mut buf = Vec::new();
    let mut depth = 0usize;
    let mut saw_root = false;
    let mut files: Vec<ParsedFile> = Vec::new();
    let mut name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Imported NZB".into());
    let mut group = String::new();
    let mut poster = String::new();
    let mut date = String::new();
    let mut cur: Option<NzbFileDraft> = None;
    let mut in_group = false;
    let mut in_segment = false;
    let mut in_password = false;
    let mut password = String::new();
    // The text of the open group or password, which can come in several pieces.
    let mut field = String::new();
    let mut seg_draft: Option<Segment> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(quick_xml::events::Event::Start(e)) => {
                let tag = local_xml_name(e.name().as_ref()).to_vec();
                if depth == 0 {
                    if saw_root || tag != b"nzb" { return Err("Invalid NZB root element".into()); }
                    saw_root = true;
                }
                depth += 1;
                match tag.as_slice() {
                    b"file" => {
                        if cur.is_some() { return Err("Nested NZB files are invalid".into()); }
                        let mut subject = String::new();
                        let mut fposter = String::new();
                        let mut fdate = String::new();
                        for attr in e.attributes() {
                            let attr = attr.map_err(|e| format!("Invalid NZB attribute: {e}"))?;
                            let key = attr.key.as_ref();
                            let value = attr
                                .normalized_value(quick_xml::XmlVersion::default())
                                .map_err(|e| format!("Invalid NZB attribute: {e}"))?.to_string();
                            match key {
                                b"subject" => subject = value,
                                b"poster" => fposter = value,
                                b"date" => fdate = value,
                                _ => {}
                            }
                        }
                        if !subject.is_empty() && name == "Imported NZB" {
                            name = subject.clone();
                        }
                        if poster.is_empty() {
                            poster = fposter;
                        }
                        if date.is_empty() {
                            date = fdate;
                        }
                        cur = Some(NzbFileDraft {
                            subject,
                            ..NzbFileDraft::default()
                        });
                    }
                    b"group" => {
                        in_group = true;
                        field.clear();
                    }
                    b"meta" => {
                        in_password = e.attributes().flatten().any(|a| {
                            a.key.as_ref() == b"type"
                                && a.value.as_ref().eq_ignore_ascii_case(b"password")
                        });
                        field.clear();
                    }
                    b"segment" => {
                        let mut seg = Segment::default();
                        for attr in e.attributes() {
                            let attr = attr.map_err(|e| format!("Invalid NZB attribute: {e}"))?;
                            let v = String::from_utf8_lossy(&attr.value);
                            match attr.key.as_ref() {
                                b"bytes" => seg.bytes = v.parse::<u64>().map_err(|_| "Invalid segment size")?,
                                b"number" => seg.number = v.parse::<u32>().map_err(|_| "Invalid segment number")?,
                                _ => {}
                            }
                        }
                        seg_draft = Some(seg);
                        in_segment = true;
                    }
                    _ => {}
                }
            }
            Ok(quick_xml::events::Event::Empty(e)) => {
                if matches!(local_xml_name(e.name().as_ref()), b"segment" | b"file") {
                    return Err("NZB file/segment is empty".into());
                }
            }
            Ok(quick_xml::events::Event::Text(e)) => {
                if in_password || in_segment || in_group {
                    let piece = e.xml10_content().map_err(|e| format!("Invalid NZB text: {e}"))?;
                    if piece.contains('&') { return Err("Invalid NZB text: a bare \"&\"".into()); }
                    match seg_draft.as_mut() {
                        Some(seg) if in_segment && !in_password => seg.id.push_str(&piece),
                        _ => field.push_str(&piece),
                    }
                }
            }
            Ok(quick_xml::events::Event::GeneralRef(e)) => {
                if in_password || in_segment || in_group {
                    let character = xml_reference(&e).ok_or("Invalid NZB text: unknown reference")?;
                    match seg_draft.as_mut() {
                        Some(seg) if in_segment && !in_password => seg.id.push(character),
                        _ => field.push(character),
                    }
                }
            }
            Ok(quick_xml::events::Event::End(e)) => {
                depth = depth.checked_sub(1).ok_or("Unexpected NZB closing tag")?;
                match local_xml_name(e.name().as_ref()) {
                b"segment" => {
                    if let (Some(cur), Some(seg)) = (cur.as_mut(), seg_draft.take()) {
                        let seg = Segment {
                            number: seg.number,
                            id: seg.id.trim().to_string(),
                            ..seg
                        };
                        if seg.number == 0 || seg.bytes == 0 || seg.id.is_empty()
                            || seg.id.chars().any(|c| c.is_whitespace() || matches!(c, '<' | '>')) {
                            return Err("Invalid NZB segment number, size or message ID".into());
                        }
                        if !cur.numbers.insert(seg.number) || !cur.ids.insert(seg.id.clone()) {
                            return Err("Duplicate NZB segment number or message ID".into());
                        }
                        cur.bytes = cur.bytes.checked_add(seg.bytes).ok_or("NZB file size overflow")?;
                        cur.parts = cur.parts.checked_add(1).ok_or("Too many NZB segments")?;
                        cur.segments.push(seg);
                    }
                    in_segment = false;
                }
                b"file" => {
                    if let Some(draft) = cur.take() {
                        if draft.segments.is_empty() { return Err("NZB file has no segments".into()); }
                        let name = file_name_from_subject(&draft.subject);
                        files.push(ParsedFile {
                            name,
                            bytes: draft.bytes,
                            parts: draft.parts,
                            segments: draft.segments,
                        });
                    }
                }
                b"group" => {
                    if in_group && group.is_empty() { group = field.trim().to_string(); }
                    in_group = false;
                }
                b"meta" => {
                    if in_password && password.is_empty() { password = field.trim().to_string(); }
                    in_password = false;
                }
                _ => {}
                }
            },
            Ok(quick_xml::events::Event::Eof) => break,
            Err(e) => return Err(format!("Invalid NZB XML: {e}")),
            _ => {}
        }
        buf.clear();
    }
    if !saw_root || depth != 0 || cur.is_some() { return Err("Truncated NZB XML".into()); }
    if files.is_empty() {
        return Err("No files found in NZB".into());
    }
    let total_bytes = files.iter().try_fold(0u64, |n, f| n.checked_add(f.bytes)).ok_or("NZB size overflow")?;
    let parts = files.iter().try_fold(0u32, |n, f| n.checked_add(f.parts)).ok_or("Too many NZB parts")?;
    let age_days = if let Ok(secs) = date.parse::<i64>() {
        let then = Utc.timestamp_opt(secs, 0).single();
        if let Some(then) = then {
            (Utc::now() - then).num_hours().max(0) as f64 / 24.0
        } else {
            0.0
        }
    } else {
        0.0
    };
    let posted_on = if let Ok(secs) = date.parse::<i64>() {
        Utc.timestamp_opt(secs, 0)
            .single()
            .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let name = name
        .trim_matches('"')
        .trim_end_matches(".nzb")
        .trim_end_matches(".NZB")
        .to_string();
    // "Some.Release{{secret}}.nzb": the name loses the suffix either way.
    let (name, name_password) = split_name_password(&name);
    if password.is_empty() {
        password = name_password;
    }
    Ok(ParsedNzb {
        name,
        total_bytes,
        parts,
        group,
        poster,
        posted_on,
        age_days,
        files,
        password,
    })
}

/// Splits a trailing `{{password}}` off an NZB name.
pub fn split_name_password(name: &str) -> (String, String) {
    if let Some(body) = name.trim_end().strip_suffix("}}") {
        if let Some(start) = body.rfind("{{") {
            let password = body[start + 2..].to_string();
            let rest = body[..start].trim_end().to_string();
            if !password.is_empty() && !rest.is_empty() {
                return (rest, password);
            }
        }
    }
    (name.to_string(), String::new())
}
pub fn now_time() -> String {
    Local::now().format("%H:%M:%S").to_string()
}
pub fn now_datetime() -> String {
    Local::now().format("%Y-%m-%d %H:%M").to_string()
}
#[allow(dead_code)]
pub fn add_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
pub fn add_thousands_f(n: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, n);
    let (int_part, frac) = s.split_once('.').unwrap_or((&s, ""));
    let neg = int_part.starts_with('-');
    let digits = int_part.trim_start_matches('-');
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg {
        out.insert(0, '-');
    }
    if decimals > 0 {
        out.push('.');
        out.push_str(frac);
    }
    out
}
/// Generic auto formatter used for log lines. The status bar uses the
/// measured display modes below.
pub fn format_bytes_auto(bytes: f64) -> String {
    if bytes >= TB {
        format!("{:.2} TB", bytes / TB)
    } else if bytes >= GB {
        format!("{:.2} GB", bytes / GB)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes / MB)
    } else if bytes >= 1024.0 {
        format!("{:.2} kB", bytes / 1024.0)
    } else {
        format!("{:.0} B", bytes)
    }
}
pub fn format_size_short(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= 1024.0 {
        format!("{:.1} kB", b / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

/// Function 0x8060f0. Modes 0..3 are fixed units and use the Delphi format
/// strings `#,#0`, `#,#0.0`, `#,#0.00`; mode 4/6 is automatic kB/MB and
/// mode 8 is the decimal-kB variant. Units are the language-table strings.
pub fn format_bytes_mode(bytes: f64, mode: u8) -> String {
    match mode {
        0 => format!("{} kB", add_thousands_f(bytes / 1024.0, 0)),
        1 => format!("{} MB", add_thousands_f(bytes / MB, 2)),
        2 => format!("{} GB", add_thousands_f(bytes / GB, 2)),
        3 => format!("{} TB", add_thousands_f(bytes / TB, 2)),
        4 | 6 => {
            if bytes < MB {
                format!("{} kB", add_thousands_f(bytes / 1024.0, 0))
            } else {
                format!("{} MB", add_thousands_f(bytes / MB, 2))
            }
        }
        8 => {
            if bytes < MB {
                format!("{} kB", add_thousands_f(bytes / 1000.0, 0))
            } else {
                format!("{} MB", add_thousands_f(bytes / 1_000_000.0, 2))
            }
        }
        _ => format_bytes_auto(bytes),
    }
}

/// Queue-size panel (function 0x80dc2c) passes `QueueBytesMode` straight to
/// the formatter: 0 kB, 1 MB, 2 GB, 3 TB, 4 automatic.
pub fn format_queue_bytes(bytes: f64, mode: u8) -> String {
    format_bytes_mode(bytes, mode)
}

/// Transfered panel (function 0x836048): mode 0 -> MB, 1 -> GB, 2 -> TB,
/// 3 -> automatic kB/MB. The saved value is 0, so the panel shows MB.
pub fn format_transfered_bytes(bytes: f64, mode: u8) -> String {
    match mode {
        0 => format_bytes_mode(bytes, 1),
        1 => format_bytes_mode(bytes, 2),
        2 => format_bytes_mode(bytes, 3),
        _ => format_bytes_mode(bytes, 6),
    }
}

/// Functions 0x8340ec and 0x834530. Divisors are the measured constants:
/// 1024, 1048576, 1000 and 1000000; bit rates multiply by 8.
pub fn format_speed(bps: f64, mode: u8) -> String {
    match mode {
        0 => format!("{} KiB/s", add_thousands_f(bps / 1024.0, 0)),
        1 => format!(
            "{} MiB/s",
            add_thousands_f(bps / (1024.0 * 1024.0), 2)
        ),
        2 => format!("{} kbit/s", add_thousands_f(bps * 8.0 / 1000.0, 2)),
        3 => format!(
            "{} Mbit/s",
            add_thousands_f(bps * 8.0 / 1_000_000.0, 2)
        ),
        4 => format!("{} kB/s", add_thousands_f(bps / 1000.0, 0)),
        5 => format!(
            "{} MB/s",
            add_thousands_f(bps / 1_000_000.0, 2)
        ),
        6 | 7 => {
            if bps < 125_000.0 {
                format!("{} kbit/s", add_thousands_f(bps * 8.0 / 1000.0, 2))
            } else {
                format!(
                    "{} Mbit/s",
                    add_thousands_f(bps * 8.0 / 1_000_000.0, 2)
                )
            }
        }
        _ => format!(
            "{} Mbit/s",
            add_thousands_f(bps * 8.0 / 1_000_000.0, 2)
        ),
    }
}

/// Function 0x809f1c: ETA in whole seconds split into d/h/m/s components.
/// Zero is shown as `Unknown` by the caller because there is no measurable
/// speed; otherwise the nonzero components are joined with spaces.
pub fn format_eta(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "Unknown".into();
    }
    let total = seconds.floor() as u64;
    let d = total / 86_400;
    let h = (total % 86_400) / 3_600;
    let m = (total % 3_600) / 60;
    let s = total % 60;
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(format!("{d}d"));
    }
    if h > 0 {
        parts.push(format!("{h}h"));
    }
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 {
        parts.push(format!("{s}s"));
    }
    if parts.is_empty() {
        "0s".into()
    } else {
        parts.join(" ")
    }
}
pub fn format_age(days: f64) -> String {
    format!("{:.1}d", days)
}
pub fn free_gb(path: &str) -> f64 {
    fs2::available_space(path).unwrap_or(0) as f64 / GB
}
pub fn sample_queue(settings: &Settings) -> Vec<Collection> {
    let dl = PathBuf::from(&settings.download_dir);
    let first_name = "Aurora.Field.Recordings.2025";
    let second_name = "Harbor.Lights.1080p";
    let third_name = "Workshop.Tools.Archive.2024";
    let mk = |name: &str, size_mb: f64, parts: u32, file_count: usize| -> Vec<QueueFile> {
        let total = size_mb * MB;
        let each = total / file_count as f64;
        (1..=file_count)
            .map(|i| QueueFile {
                held: false,
                done: false,
                name: format!("{}.part{:02}.rar", name, i),
                bytes: each as u64,
                downloaded: 0.0,
                parts: (parts / file_count as u32).max(1),
                segments: Vec::new(),
            })
            .collect()
    };
    let mut a = Collection {
        id: 1,
        subject: first_name.into(),
        total_bytes: (12_288.0 * MB) as u64,
        downloaded: 12_288.0 * MB,
        parts: 8,
        age_days: 12.4,
        group: "alt.binaries.movies".into(),
        poster: "northstar".into(),
        status: ItemStatus::Completed,
        folder: dl.join(first_name).to_string_lossy().to_string(),
        unrar_folder: String::new(),
        unrar: true,
        unpack_override: None,
        execute: String::new(),
        execute_done: false,
        expanded: true,
        files: mk(first_name, 12_288.0, 8, 4),
        posted_on: "2026-10-21 21:14".into(),
        delete_archives: false,
        password: String::new(),
        source: String::new(),
    };
    for f in &mut a.files {
        f.downloaded = f.bytes as f64;
    }
    let mut b = Collection {
        id: 2,
        subject: second_name.into(),
        total_bytes: (10_240.0 * MB) as u64,
        downloaded: 10_240.0 * MB,
        parts: 5,
        age_days: 3.1,
        group: "alt.binaries.tv".into(),
        poster: "lumen".into(),
        status: ItemStatus::Completed,
        folder: dl.join(second_name).to_string_lossy().to_string(),
        unrar_folder: String::new(),
        unrar: true,
        unpack_override: None,
        execute: String::new(),
        execute_done: false,
        expanded: false,
        files: mk(second_name, 10_240.0, 5, 5),
        posted_on: "2026-10-31 08:02".into(),
        delete_archives: false,
        password: String::new(),
        source: String::new(),
    };
    let mut c = Collection {
        id: 3,
        subject: third_name.into(),
        total_bytes: (11_305.32 * MB) as u64,
        downloaded: 11_305.32 * MB,
        parts: 12,
        age_days: 60.0,
        group: "alt.binaries.apps".into(),
        poster: "archivebot".into(),
        status: ItemStatus::Completed,
        folder: dl.join(third_name).to_string_lossy().to_string(),
        unrar_folder: String::new(),
        unrar: false,
        unpack_override: None,
        execute: String::new(),
        execute_done: false,
        expanded: false,
        files: mk(third_name, 11_305.32, 12, 3),
        posted_on: "2026-09-04 17:40".into(),
        delete_archives: false,
        password: String::new(),
        source: String::new(),
    };
    for f in b.files.iter_mut().chain(c.files.iter_mut()) {
        f.downloaded = f.bytes as f64;
    }
    vec![a, b, c]
}
pub fn sample_par2() -> Vec<Par2Set> {
    vec![
        Par2Set {
            name: "Aurora.Field.Recordings.par2".into(),
            size_mb: 1_024.0,
            blocks: 512,
            info: "1 block short".into(),
            unrar: true,
            progress: 0.65,
            status: "Repairing".into(),
            folder: String::new(),
            collection_id: None,
        },
        Par2Set {
            name: "Harbor.Lights.par2".into(),
            size_mb: 1_024.0,
            blocks: 512,
            info: "All files OK".into(),
            unrar: true,
            progress: 1.0,
            status: "OK".into(),
            folder: String::new(),
            collection_id: None,
        },
        Par2Set {
            name: "Workshop.Tools.sfv".into(),
            size_mb: 64.0,
            blocks: 0,
            info: "Checked".into(),
            unrar: false,
            progress: 1.0,
            status: "OK".into(),
            folder: String::new(),
            collection_id: None,
        },
    ]
}
pub fn sample_rss() -> Vec<RssItem> {
    vec![
        RssItem {
            name: "Daily Releases".into(),
            date: "2026-11-03 06:00".into(),
            description: "Automatic feed for the daily queue".into(),
            url: "http://example.invalid/daily".into(),
        },
        RssItem {
            name: "Weekend Picks".into(),
            date: "2026-11-02 18:30".into(),
            description: "Curated weekend list".into(),
            url: "http://example.invalid/weekend".into(),
        },
        RssItem {
            name: "Archive Updates".into(),
            date: "2026-11-01 12:15".into(),
            description: "New items in the archive category".into(),
            url: "http://example.invalid/archive".into(),
        },
        RssItem {
            name: "Notes and Docs".into(),
            date: "2026-10-30 09:45".into(),
            description: "Text and document releases".into(),
            url: "http://example.invalid/docs".into(),
        },
    ]
}
pub fn sample_log() -> VecDeque<LogEntry> {
    let mut out = VecDeque::new();
    out.push_back(LogEntry {
        time: now_time(),
        level: "Main".into(),
        message: format!("{APP_NAME} {VERSION} ({BUILD_DATE}) started."),
    });
    out.push_back(LogEntry {
        time: now_time(),
        level: "Main".into(),
        message: "OS Windows 11".into(),
    });
    out.push_back(LogEntry {
        time: now_time(),
        level: "Main".into(),
        message: "0 items loaded into download history list in 0ms.".into(),
    });
    out.push_back(LogEntry {
        time: now_time(),
        level: "Main".into(),
        message: "0 outdated items removed from download history list in 0ms.".into(),
    });
    out.push_back(LogEntry {
        time: now_time(),
        level: "Main".into(),
        message: "Ready. No server connection is open.".into(),
    });
    out
}
pub fn queue_total_bytes(queue: &[Collection]) -> u64 {
    queue.iter().map(|c| c.total_bytes).sum()
}
pub fn queue_remaining_bytes(queue: &[Collection]) -> f64 {
    queue
        .iter()
        .filter(|c| c.status != ItemStatus::Completed)
        .map(|c| c.remaining())
        .sum()
}
pub fn active_download(queue: &[Collection]) -> Option<usize> {
    queue
        .iter()
        .position(|c| c.status == ItemStatus::Downloading)
}
pub fn scheduler_slot() -> usize {
    let now = Local::now();
    let minutes = now.hour() as usize * 60 + now.minute() as usize;
    (minutes / SCHEDULE_SLOT_MINUTES as usize) % SCHEDULE_SLOTS
}
pub fn scheduler_allows(settings: &Settings) -> bool {
    if !settings.scheduler_enabled {
        return true;
    }
    let day = Local::now().weekday().num_days_from_monday() as usize;
    let slot = scheduler_slot();
    settings
        .scheduler
        .get(day)
        .and_then(|s| s.as_bytes().get(slot))
        .map(|b| *b == b'1')
        .unwrap_or(true)
}
#[allow(dead_code)]
pub fn timestamp_from_str(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exported_nzb_reads_back_with_the_same_files_and_segments() {
        let mut c = sample_queue(&Settings::default()).remove(0);
        c.group = "alt.binaries.test".into();
        c.poster = "Poster <p@example.invalid>".into();
        for (i, f) in c.files.iter_mut().enumerate() {
            f.segments = (1..=3).map(|n| Segment { number: n, bytes: 1000 + n as u64, id: format!("part{i}.{n}&x@example.invalid") }).collect();
        }
        let path = std::env::temp_dir().join(format!("mdnews-export-{}.nzb", std::process::id()));
        std::fs::write(&path, nzb_xml(&c)).unwrap();
        let parsed = parse_nzb(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.files.len(), c.files.len());
        assert_eq!(parsed.group, c.group);
        assert_eq!(parsed.poster, c.poster);
        for (a, b) in parsed.files.iter().zip(&c.files) {
            assert_eq!(a.segments.len(), 3);
            assert_eq!(a.segments[2].id, b.segments[2].id);
        }
    }

    #[test]
    fn a_newsqueue_data_file_is_renamed_to_its_mdnews_name_once() {
        let dir = std::env::temp_dir().join(format!("mdnews-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("newsqueue-settings.json"), "{}").unwrap();
        let path = data_file_in(&dir, "settings.json");
        assert_eq!(path, dir.join("mdnews-settings.json"));
        assert!(path.exists());
        assert!(!dir.join("newsqueue-settings.json").exists());
        // An mdnews file wins over a newsqueue file written later.
        std::fs::write(dir.join("newsqueue-settings.json"), "old").unwrap();
        std::fs::write(&path, "new").unwrap();
        data_file_in(&dir, "settings.json");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn web_access_settings_stay_private() {
        let mut s = Settings::default();
        s.web_access = true;
        s.web_access_key = "hunter2".into();
        let public = s.public_json().to_string();
        assert!(!public.contains("web_access") && !public.contains("hunter2"));
        // A browser cannot open, move or widen its own access.
        for key in ["web_access", "web_access_bind", "web_access_key"] {
            assert!(s.merged(&serde_json::json!({ key: serde_json::Value::Null })).is_err(), "{key}");
        }
        // Old settings files load with web access off.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.web_access);
    }

    #[test]
    fn formatting_matches_mechanics() {
        assert_eq!(format_speed(55_000.0, 3), "0.44 Mbit/s");
        assert_eq!(format_queue_bytes(33_833.32 * MB, 1), "33,833.32 MB");
        assert_eq!(format_eta(0.0), "Unknown");
        assert_eq!(format_age(12.4), "12.4d");
        assert_eq!(SPEED_LIMIT_STEP_BPS * 9.0, 49_500.0);
    }

    #[test]
    fn speed_limit_uses_decompiled_formula() {
        // 0x817178: trunc(tag * 0.44 / 10 * 125000) = tag * 5500.
        assert_eq!(speed_limit_bps(9, MAX_SPEED_MBPS), 49_500.0);
        assert_eq!(speed_limit_bps(10, MAX_SPEED_MBPS), 55_000.0);
        assert_eq!(speed_limit_bps(0, MAX_SPEED_MBPS), 0.0);
        // 0x835e38 divides the global limit by the active connection count.
        assert_eq!(per_connection_limit(55_000.0, 8), 6_875.0);
        assert_eq!(per_connection_limit(55_000.0, 0), 0.0);
    }

    #[test]
    fn eta_and_units_use_measured_components() {
        assert_eq!(format_eta(3_661.0), "1h 1m 1s");
        assert_eq!(format_eta(90_061.0), "1d 1h 1m 1s");
        assert_eq!(format_bytes_mode(1024.0, 0), "1 kB");
        assert_eq!(format_bytes_mode(1.5 * MB, 1), "1.50 MB");
        assert_eq!(format_transfered_bytes(2.0 * GB, 0), "2,048.00 MB");
        assert_eq!(format_speed(55_000.0, 0), "54 KiB/s");
        assert_eq!(format_speed(55_000.0, 2), "440.00 kbit/s");
    }

    #[test]
    fn sample_queue_total_matches_status_bar() {
        let settings = Settings::default();
        let queue = sample_queue(&settings);
        let total_mb = queue_total_bytes(&queue) as f64 / MB;
        assert!((total_mb - 33_833.32).abs() < 0.1, "total was {total_mb}");
    }

    #[test]
    fn audit_rejects_malformed_nzb_without_panics() {
        let root=tempfile::tempdir().unwrap();let path=root.path().join("bad.nzb");
        for xml in [
            "<nzb><file><segments><segment bytes='1' number='1'>a</segment></segments></file>",
            "<nzb><file><segments><segment bytes='x' number='1'>a</segment></segments></file></nzb>",
            "<nzb><file><segments><segment bytes='1' number='1'>a&#13;&#10;QUIT</segment></segments></file></nzb>",
            "<nzb><file><segments><segment bytes='1' number='1'>a</segment><segment bytes='1' number='1'>b</segment></segments></file></nzb>",
            "<nzb><file><segments><segment bytes='18446744073709551615' number='1'>a</segment><segment bytes='1' number='2'>b</segment></segments></file></nzb>",
            "<nzb><file><segments><segment bytes='1' number='1'/></segments></file></nzb>",
        ] { std::fs::write(&path,xml).unwrap();assert!(parse_nzb(&path).is_err(),"accepted {xml}"); }
        assert_eq!(file_name_from_subject(&"ü".repeat(91)).chars().count(),90);
    }

    #[test]
    fn audit_atomic_replace_preserves_previous_file_on_failure() {
        let root=tempfile::tempdir().unwrap();let path=root.path().join("state.json");
        atomic_write(&path,b"old").unwrap();atomic_write(&path,b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(),b"new");
        let directory=root.path().join("dir");std::fs::create_dir(&directory).unwrap();
        assert!(atomic_write(&directory,b"bad").is_err());assert!(directory.is_dir());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(),2,"failed temp cleaned up");
    }

    #[test]
    fn parses_a_minimal_nzb() {
        let dir = std::env::temp_dir().join("mdnews-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("sample.nzb");
        let xml = r#"<?xml version="1.0"?>
<nzb xmlns="http://www.newzbin.com/DTD/2003/nzb">
<file subject="&quot;example.part01.rar&quot; yEnc (1/2)" poster="tester" date="1700000000">
<groups><group>alt.binaries.test</group></groups>
<segments>
<segment bytes="1024" number="1">a@example</segment>
<segment bytes="2048" number="2">b@example</segment>
</segments>
</file>
</nzb>"#;
        std::fs::write(&path, xml).unwrap();
        let parsed = parse_nzb(&path).unwrap();
        assert_eq!(parsed.files.len(), 1);
        assert_eq!(parsed.total_bytes, 3072);
        assert_eq!(parsed.parts, 2);
        assert_eq!(parsed.group, "alt.binaries.test");
        assert_eq!(parsed.poster, "tester");
        assert_eq!(parsed.files[0].name, "example.part01.rar");
        assert_eq!(parsed.files[0].segments.len(), 2);
        assert_eq!(parsed.files[0].segments[1].id, "b@example");
        assert_eq!(parsed.files[0].segments[1].bytes, 2048);
        assert_eq!(parsed.password, "");
        let _ = std::fs::remove_file(&path);
    }

    const ONE_FILE: &str = r#"<file subject="&quot;a.rar&quot; yEnc (1/1)" poster="p" date="1700000000">
<groups><group>alt.binaries.test</group></groups>
<segments><segment bytes="10" number="1">a@x</segment></segments>
</file>"#;

    #[test]
    fn reads_the_password_from_nzb_meta() {
        let dir = std::env::temp_dir().join(format!("mdnews-pw-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("Release.nzb");
        let xml = format!(
            r#"<?xml version="1.0"?><nzb xmlns="http://www.newzbin.com/DTD/2003/nzb">
<head><meta type="title">Release</meta><meta type="password"> s3cr&amp;t </meta></head>
{ONE_FILE}</nzb>"#
        );
        std::fs::write(&path, xml).unwrap();
        let parsed = parse_nzb(&path).unwrap();
        assert_eq!(parsed.password, "s3cr&t");
        assert_eq!(parsed.name, "Release");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn parse_nzb_text(xml: &str) -> Result<ParsedNzb, String> {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Release.nzb");
        std::fs::write(&path, xml).unwrap();
        parse_nzb(&path)
    }

    #[test]
    fn nzb_text_keeps_its_characters_and_spaces_around_references() {
        let parsed = parse_nzb_text(r#"<nzb><head><meta type="password">
  a &amp; b &lt;c&gt; &#x26;d </meta><meta type="password">other</meta></head>
<file subject="&quot;a &amp; b.rar&quot; yEnc (1/1)" poster="p&#64;x" date="1700000000">
<groups><group> alt.a&amp;b </group><group>alt.second</group></groups>
<segments><segment bytes="10" number="1"> one&amp;two&#64;x </segment></segments>
</file></nzb>"#).unwrap();
        assert_eq!(parsed.password, "a & b <c> &d");
        assert_eq!(parsed.group, "alt.a&b");
        assert_eq!(parsed.poster, "p@x");
        assert_eq!(parsed.files[0].name, "a & b.rar");
        assert_eq!(parsed.files[0].segments[0].id, "one&two@x");
    }

    #[test]
    fn a_bare_ampersand_spoils_an_nzb_only_where_its_text_is_used() {
        assert!(parse_nzb_text(&format!("<nzb><head><meta type='title'>A & B &nbsp;</meta></head>{ONE_FILE}</nzb>")).is_ok());
        for bad in ["a&b@x", "a&nbsp;b@x", "a&#0;b@x"] {
            assert!(parse_nzb_text(&format!("<nzb>{}</nzb>", ONE_FILE.replace("a@x", bad))).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn a_tag_with_very_many_attributes_is_read_quickly() {
        let mut xml = String::from("<nzb><file subject='a.rar'");
        for i in 0..100_000 { xml.push_str(&format!(" a{i}=''")); }
        xml.push_str("><segments><segment bytes='1' number='1'>a@x</segment></segments></file></nzb>");
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let _ = done.send(parse_nzb_text(&xml).map(|p| p.parts)); });
        // Milliseconds when the time grows with the size; minutes when it grows with its square.
        assert_eq!(wait.recv_timeout(std::time::Duration::from_secs(10)).expect("still reading the tag"), Ok(1));
    }

    #[test]
    fn reads_the_password_from_the_file_name() {
        let dir = std::env::temp_dir().join(format!("mdnews-pwname-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("Some.Release{{pa ss}}.nzb");
        std::fs::write(&path, format!("<nzb>{ONE_FILE}</nzb>")).unwrap();
        let parsed = parse_nzb(&path).unwrap();
        assert_eq!(parsed.password, "pa ss");
        assert_eq!(parsed.name, "Some.Release");
        assert_eq!(split_name_password("x {{}}"), ("x {{}}".to_string(), String::new()));
        assert_eq!(split_name_password("{{only}}"), ("{{only}}".to_string(), String::new()));
        assert_eq!(split_name_password("plain"), ("plain".to_string(), String::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
