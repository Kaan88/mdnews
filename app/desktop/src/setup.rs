//! Setup: the toolkit's settings form with the 15 pages of the Win32 Setup, in the same
//! order. Plain settings are rows bound to `Settings` keys through `FIELDS`; the Servers page
//! is a list of action rows with an edit form of its own. Settings apply live, as the toolkit's
//! form expects: every change goes to the engine at once and the engine saves it.
//!
//! Public keys go as `MergeSettings` patches. Private ones (proxy sign-in, notification URL,
//! web access) and the server list go as `ReplaceSettings`, built from the settings read when
//! Setup opened, the engine's newest public values, and every change made since.

use mdnews_core::command::Command;
use mdnews_core::model::{MAX_CONNECTIONS_PER_SERVER, PRIVATE_SETTINGS, Server, Settings};
use mdshared_ui::settings::{FieldSuffix, Form, Outcome, Row, RowControls, Slot, Value};
use serde_json::{Map, Value as Json, json};

pub const PAGES: [&str; 15] = [
    "Download",
    "Download #2",
    "NZB",
    "NZB #2",
    "Servers",
    "Log",
    "Connection",
    "Proxy",
    "Scheduler",
    "Par2",
    "Unpack",
    "Miscellaneous",
    "Miscellaneous #2",
    "Miscellaneous #3",
    "User interface",
];

#[derive(Clone, Copy)]
enum K {
    Check,
    Text,
    Password,
    /// A folder, with a Browse button.
    Dir,
    /// An .exe path, with a Browse button.
    Exe,
    /// Integer: min, max, unit.
    Num(i64, i64, &'static str),
    /// A number with decimals, typed.
    Float,
    /// A choice stored as its index.
    Index(&'static [&'static str]),
    /// A choice stored as a string: (label, value).
    Str(&'static [(&'static str, &'static str)]),
    /// The startup speed limit: null or 1-9.
    SpeedTag,
}

struct F {
    page: usize,
    key: &'static str,
    label: &'static str,
    kind: K,
    help: &'static str,
}

const fn f(page: usize, key: &'static str, label: &'static str, kind: K) -> F {
    F { page, key, label, kind, help: "" }
}

const fn h(page: usize, key: &'static str, label: &'static str, kind: K, help: &'static str) -> F {
    F { page, key, label, kind, help }
}

const SPEED_MODES: [&str; 8] = ["KiB/s", "MiB/s", "kbit/s", "Mbit/s", "kB/s", "MB/s", "Automatic (bits)", "Automatic (bytes)"];
const SIZE_MODES: [&str; 5] = ["kB", "MB", "GB", "TB", "Automatic"];
const SPEED_TAGS: [&str; 10] = ["No limit", "10%", "20%", "30%", "40%", "50%", "60%", "70%", "80%", "90%"];

static FIELDS: &[F] = &[
    // Download
    f(0, "download_dir", "Default download folder", K::Dir),
    f(0, "temp_dir", "Temporary folder", K::Dir),
    f(0, "unrar_dir", "Unrar folder", K::Dir),
    f(0, "low_free_space_mb", "Pause when free space drops below", K::Num(0, 1_000_000, "MB")),
    f(0, "autosave_minutes", "Autosave the download queue every", K::Num(1, 999, "min")),
    f(0, "skip_existing", "Skip files that are already downloaded", K::Check),
    h(0, "dblclick_expand", "Double-click expands or collapses a collection", K::Check, "Queue columns are chosen from the menu of the column headers."),
    // Download #2
    f(1, "retry_count", "Retries per article", K::Num(0, 999, "")),
    f(1, "retry_delay", "Delay between retries", K::Num(0, 1440, "s")),
    f(1, "duplicate_check", "NZB already in the queue or history", K::Index(&["Add normally", "Warn", "Add paused"])),
    f(1, "precheck_articles", "Check all articles (STAT) before downloading", K::Check),
    f(1, "abort_hopeless", "Abort a download that PAR2 cannot repair", K::Check),
    // NZB
    f(2, "nzb_dir", "Default NZB folder", K::Dir),
    h(2, "auto_import_folder", "Auto-import NZB files from", K::Dir, "Leave it empty to turn auto-import off."),
    f(2, "auto_import_paused", "Add auto-imported NZB files paused", K::Check),
    f(2, "delete_nzb_after_import", "Delete the NZB file after importing it", K::Check),
    // NZB #2
    f(3, "case_insensitive_filters", "Filters and patterns ignore case", K::Check),
    h(3, "default_execute", "Default execute command", K::Text, "Runs after download, PAR2 and unpack: {folder}, {name}, {file}."),
    f(3, "hide_execute_window", "Hide the window of the execute command", K::Check),
    // Log
    f(5, "log_enabled", "Keep a log", K::Check),
    f(5, "log_to_file", "Write the log to files in the log folder", K::Check),
    f(5, "detailed_log", "Detailed log", K::Check),
    f(5, "keep_log_days", "Keep log files for", K::Num(1, 365, "days")),
    f(5, "max_log_lines", "Lines in the Log tab", K::Num(50, 100_000, "lines")),
    f(5, "clear_history_on_exit", "Clear the download history on exit", K::Check),
    // Connection
    h(6, "max_speed_kbps", "Line speed in KB/s", K::Float, "0 measures it. The speed limit steps are fractions of it."),
    f(6, "startup_speed_limit", "Speed limit at startup", K::SpeedTag),
    h(6, "startup_connect", "Connect to the servers on startup", K::Check, "Servers, connections and SSL are on the Servers page."),
    // Proxy
    f(7, "proxy_enabled", "Connect through a proxy", K::Check),
    f(7, "proxy_kind", "Proxy type", K::Str(&[("HTTP CONNECT", "http"), ("SOCKS5", "socks5")])),
    f(7, "proxy_address", "Proxy address", K::Text),
    f(7, "proxy_port", "Proxy port", K::Num(1, 65535, "")),
    f(7, "proxy_auth", "The proxy requires authentication", K::Check),
    f(7, "proxy_username", "Username", K::Text),
    f(7, "proxy_password", "Password", K::Password),
    // Scheduler (the week grid is not in the toolkit yet)
    h(8, "scheduler_enabled", "Enable the scheduler", K::Check, "The week grid is not here yet; the times set before still apply."),
    // Par2
    f(9, "par2_checking", "Check downloads with PAR2", K::Check),
    f(9, "par2_repairing", "Repair damaged downloads", K::Check),
    f(9, "cleanup_after_repair", "Delete PAR2 files after a successful repair", K::Check),
    f(9, "par2_on_demand", "Download recovery volumes only when a repair needs them", K::Check),
    h(9, "par2_path", "par2 program", K::Exe, "Empty uses the bundled one."),
    // Unpack
    f(10, "auto_unrar", "Unpack archives after download", K::Check),
    f(10, "direct_unpack", "Unpack while the rest of the set downloads", K::Check),
    f(10, "overwrite_existing", "Overwrite existing files", K::Check),
    f(10, "rename_existing", "Rename existing files instead", K::Check),
    f(10, "delete_archives", "Delete archives after a clean unpack", K::Check),
    f(10, "strip_root", "Strip a single root folder from the archive", K::Check),
    f(10, "auto_rename_to_collection", "Rename the output after the collection", K::Check),
    f(10, "delete_empty_folder", "Delete the download folder when it is empty", K::Check),
    f(10, "pause_while_unraring", "Pause downloading while unpacking", K::Check),
    f(10, "unrar_to_different", "Unpack to the unrar folder", K::Check),
    f(10, "create_dir_archive_name", "Subfolder named after the archive", K::Check),
    f(10, "create_dir_group_name", "Subfolder named after the group", K::Check),
    f(10, "create_dir_nzb_name", "Subfolder named after the NZB", K::Check),
    f(10, "move_files_to_unrar", "Move matching files to the unrar folder", K::Text),
    f(10, "delete_files_after_unrar", "Delete matching files after unpack", K::Text),
    h(10, "unrar_path", "UnRAR program", K::Exe, "Empty uses the bundled one."),
    h(10, "sevenzip_path", "7-Zip program", K::Exe, "Empty searches for it."),
    // Miscellaneous
    f(11, "minimize_to_tray", "Minimize to the tray", K::Check),
    f(11, "minimize_to_tray_on_close", "Closing the window minimizes to the tray", K::Check),
    f(11, "tray_balloon", "Show tray notifications", K::Check),
    f(11, "speed_in_tray", "Show the speed in the tray tooltip", K::Check),
    h(11, "check_version_minutes", "Version check every", K::Num(0, 100_000, "min"), "0 never checks."),
    f(11, "auto_update", "Install new versions automatically when idle", K::Check),
    // Miscellaneous #2
    f(12, "article_cache_mb", "Article cache size", K::Num(0, 500, "MB")),
    f(12, "cache_cleanup_minutes", "Cache cleanup time", K::Num(1, 60, "min")),
    f(12, "download_priority", "Download thread priority", K::Num(0, 5, "")),
    h(12, "sort_folder", "Sort finished downloads into", K::Dir, "Empty keeps downloads where they are."),
    h(12, "sort_pattern", "Folder pattern", K::Text, "Tokens: {name} {title} {year} {date} {group}."),
    // Miscellaneous #3
    f(13, "rss_refresh_minutes", "RSS refresh interval", K::Num(1, 1440, "min")),
    h(13, "notify_url", "Notification URL", K::Text, "Finished and failed jobs are posted here."),
    f(13, "shutdown_method", "Shutdown method", K::Str(&[("Shut down", "Shutdown Windows"), ("Hibernate", "Hibernate"), ("Sleep", "Sleep"), ("Exit", "Exit")])),
    h(13, "web_access", "Web access", K::Check, "Control mdnews from a browser or phone. No TLS: use a VPN outside home."),
    h(13, "web_access_bind", "Listen on", K::Text, "address:port, for example 0.0.0.0:8480."),
    h(13, "web_access_key", "Web access password", K::Password, "Needed unless you listen on 127.0.0.1."),
    // User interface
    h(14, "single_instance", "Allow only one instance", K::Check, "Applies to the next launch. Separate configuration folders stay independent."),
    h(14, "thread_list_visible", "Show the lower pane", K::Check, "F9 shows or hides it too."),
    f(14, "thread_list_height", "Height of the lower pane", K::Num(60, 600, "px")),
    f(14, "speed_bytes_mode", "Speed unit", K::Index(&SPEED_MODES)),
    f(14, "queue_bytes_mode", "Queue size unit", K::Index(&SIZE_MODES)),
];

/// Field rows are `FIELD_ID + index in FIELDS`.
const FIELD_ID: u32 = 1000;
/// Server rows are `SERVER_ID + index in the list`.
const SERVER_ID: u32 = 5000;
const ADD_SERVER: u32 = 4000;

const SERVER_MENU: [&str; 4] = ["Move up", "Move down", "Turn on or off", "Delete"];

// The server form's rows.
const S_NAME: u32 = 1;
const S_ADDR: u32 = 2;
const S_PORT: u32 = 3;
const S_SSL: u32 = 4;
const S_CONNS: u32 = 5;
const S_GROUP: u32 = 6;
const S_AUTH: u32 = 7;
const S_USER: u32 = 8;
const S_PASS: u32 = 9;
const S_ARTICLE: u32 = 10;
const S_IDLE: u32 = 11;
const S_PURPOSE: u32 = 12;
const S_AGE: u32 = 13;
const S_NIC: u32 = 14;
const S_QUOTA: u32 = 15;
const S_LEVEL: u32 = 16;
const S_ENABLED: u32 = 17;
const S_SAVE: u32 = 99;

const PLAIN_PORT: i32 = 119;
const SSL_PORT: i32 = 563;
const LEVELS: [&str; 5] = ["0 (primary)", "1 (backup)", "2 (backup)", "3 (backup)", "4 (backup)"];

/// What the window does after an event on Setup.
#[derive(Debug, PartialEq)]
pub enum Act {
    None,
    Redraw,
    /// Setup closed.
    Closed,
    /// Send these to the engine.
    Send(Vec<Command>),
    /// Pick a folder (true) or a program for the field row `id`, starting at `current`.
    Browse { id: u32, folder: bool, current: String },
}

pub struct ServerEdit {
    pub form: Form,
    index: Option<usize>,
    base: Server,
}

pub struct Setup {
    pub form: Form,
    /// The settings as Setup has them: read when it opened, then every change made here.
    draft: Map<String, Json>,
    /// Public keys changed here; the engine's snapshot is newer for the others.
    touched: Vec<&'static str>,
    pub server: Option<ServerEdit>,
}

impl Setup {
    /// Setup on `page` with `settings`, the engine's full settings (private ones included).
    pub fn open(settings: &Settings, page: usize) -> Setup {
        let draft = match serde_json::to_value(settings) {
            Ok(Json::Object(m)) => m,
            _ => Map::new(),
        };
        let mut form = Form::new("Setup", Vec::new()).category_pages();
        form.set_rows(rows(&draft, None));
        mark(&mut form, &draft);
        form.jump_to_category(page.min(PAGES.len() - 1));
        Setup { form, draft, touched: Vec::new(), server: None }
    }

    /// Web access as Setup has it: on, the address and the password.
    pub fn web(&self) -> (bool, String, String) {
        let text = |k: &str| self.draft.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        (self.draft.get("web_access").and_then(Json::as_bool).unwrap_or(false), text("web_access_bind"), text("web_access_key"))
    }

    fn servers(&self) -> Vec<Server> {
        self.draft.get("servers").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    /// Lays the rows out again from the draft, with `problem` under the web access switch.
    fn refresh(&mut self, problem: Option<&str>) {
        self.form.set_rows(rows(&self.draft, problem));
        mark(&mut self.form, &self.draft);
    }

    /// A field row changed.
    pub fn changed(&mut self, id: u32, value: Value, public: &Json) -> Act {
        let Some(fl) = id.checked_sub(FIELD_ID).and_then(|i| FIELDS.get(i as usize)) else {
            return Act::Redraw;
        };
        let v = match (fl.kind, value) {
            (K::Check, Value::Bool(b)) => json!(b),
            (K::Text | K::Password | K::Dir | K::Exe, Value::Text(t)) => json!(t.trim()),
            (K::Num(lo, hi, _), Value::Number(n)) => json!((n as i64).clamp(lo, hi)),
            (K::Float, Value::Text(t)) => match t.trim().replace(',', ".").parse::<f64>() {
                Ok(x) if x >= 0.0 && x.is_finite() => json!(x),
                // Not a number yet: nothing is sent until it is one.
                _ => return Act::Redraw,
            },
            (K::Index(items), Value::Choice(i)) => json!(i.min(items.len() - 1)),
            (K::Str(items), Value::Choice(i)) => json!(items.get(i).map(|x| x.1).unwrap_or("")),
            (K::SpeedTag, Value::Choice(0)) => Json::Null,
            (K::SpeedTag, Value::Choice(i)) => json!(i.min(9)),
            _ => return Act::Redraw,
        };
        self.draft.insert(fl.key.into(), v.clone());
        if !PRIVATE_SETTINGS.contains(&fl.key) {
            if !self.touched.contains(&fl.key) {
                self.touched.push(fl.key);
            }
            let mut patch = Map::new();
            patch.insert(fl.key.into(), v);
            // The two line-speed settings move together.
            if fl.key == "max_speed_kbps" {
                let k = self.draft.get("max_speed_kbps").and_then(Json::as_f64).unwrap_or(0.0);
                let mbps = json!(k * 8.0 / 1000.0);
                self.draft.insert("max_speed_mbps".into(), mbps.clone());
                patch.insert("max_speed_mbps".into(), mbps);
            }
            return Act::Send(vec![Command::MergeSettings(Json::Object(patch))]);
        }
        if fl.key.starts_with("web_access") {
            let problem = web_problem(&self.draft);
            self.refresh(problem);
            if problem.is_some() {
                return Act::Redraw;
            }
        }
        self.replace(public)
    }

    /// The whole settings, for a change to a private key or the servers.
    fn replace(&self, public: &Json) -> Act {
        let mut all = self.draft.clone();
        if let Some(newer) = public.as_object() {
            for (k, v) in newer {
                if !self.touched.contains(&k.as_str()) && all.contains_key(k) {
                    all.insert(k.clone(), v.clone());
                }
            }
        }
        match serde_json::from_value::<Settings>(Json::Object(all)) {
            Ok(s) => Act::Send(vec![Command::ReplaceSettings(Box::new(s))]),
            Err(_) => Act::Redraw,
        }
    }

    /// An action row or a Browse button was pressed.
    pub fn action(&mut self, id: u32, public: &Json) -> Act {
        if id == ADD_SERVER {
            self.edit_server(None);
            return Act::Redraw;
        }
        if let Some(fl) = id.checked_sub(FIELD_ID).and_then(|i| FIELDS.get(i as usize)) {
            let current = self.draft.get(fl.key).and_then(Json::as_str).unwrap_or("").to_string();
            return Act::Browse { id, folder: matches!(fl.kind, K::Dir), current };
        }
        let Some(i) = id.checked_sub(SERVER_ID).map(|i| i as usize) else { return Act::Redraw };
        let press = self.form.take_control_press();
        let mut servers = self.servers();
        if i >= servers.len() {
            return Act::Redraw;
        }
        match press.map(|p| (p.slot, p.item)) {
            Some((Slot::More, Some(0))) if i > 0 => servers.swap(i, i - 1),
            Some((Slot::More, Some(1))) if i + 1 < servers.len() => servers.swap(i, i + 1),
            Some((Slot::More, Some(2))) => servers[i].enabled = !servers[i].enabled,
            Some((Slot::More, Some(3))) => {
                servers.remove(i);
            }
            Some((Slot::More, _)) => return Act::Redraw,
            _ => {
                self.edit_server(Some(i));
                return Act::Redraw;
            }
        }
        self.set_servers(servers, public)
    }

    fn set_servers(&mut self, servers: Vec<Server>, public: &Json) -> Act {
        self.draft.insert("servers".into(), serde_json::to_value(&servers).unwrap_or(Json::Null));
        self.refresh(web_problem(&self.draft));
        self.replace(public)
    }

    /// A folder or program was picked for the field row `id`.
    pub fn picked(&mut self, id: u32, path: String, public: &Json) -> Act {
        self.form.set_value(id, Value::Text(path.clone()));
        self.changed(id, Value::Text(path), public)
    }

    pub fn edit_server(&mut self, index: Option<usize>) {
        let base = match index {
            Some(i) => match self.servers().get(i) {
                Some(s) => s.clone(),
                None => return,
            },
            None => Server { name: "New server".into(), ..Server::default() },
        };
        let title = match index {
            Some(_) => format!("Edit server {}", base.name),
            None => "Add server".into(),
        };
        let mut form = Form::new(title, server_rows(&base, None)).single_page();
        form.set_footer_action(Some((S_SAVE, "Save".into())));
        self.server = Some(ServerEdit { form, index, base });
    }

    /// An outcome of the server form.
    pub fn server_outcome(&mut self, out: Outcome, public: &Json) -> Act {
        let Some(edit) = &mut self.server else { return Act::None };
        match out {
            Outcome::Closed => {
                self.server = None;
                Act::Redraw
            }
            Outcome::Changed { id: S_SSL, value: Value::Bool(ssl) } => {
                // SSL flips the port between the two defaults.
                if let Some(Value::Number(port)) = edit.form.value(S_PORT) {
                    if (ssl && port == PLAIN_PORT) || (!ssl && port == SSL_PORT) {
                        edit.form.set_value(S_PORT, Value::Number(if ssl { SSL_PORT } else { PLAIN_PORT }));
                    }
                }
                Act::Redraw
            }
            Outcome::Action(S_SAVE) => match read_server(&edit.form, &edit.base) {
                Ok(s) => {
                    let index = edit.index;
                    self.server = None;
                    let mut servers = self.servers();
                    match index {
                        Some(i) if i < servers.len() => servers[i] = s,
                        _ => servers.push(s),
                    }
                    self.set_servers(servers, public)
                }
                Err(e) => {
                    let values: Vec<(u32, Value)> =
                        (S_NAME..=S_ENABLED).filter_map(|id| edit.form.value(id).map(|v| (id, v))).collect();
                    let mut s = edit.base.clone();
                    if let Ok(read) = read_server_unchecked(&edit.form, &edit.base) {
                        s = read;
                    }
                    edit.form.set_rows(server_rows(&s, Some(&e)));
                    for (id, v) in values {
                        edit.form.set_value(id, v);
                    }
                    Act::Redraw
                }
            },
            Outcome::None | Outcome::Unused => Act::None,
            _ => Act::Redraw,
        }
    }

    /// An outcome of the main form.
    pub fn outcome(&mut self, out: Outcome, public: &Json) -> Act {
        match out {
            Outcome::Closed => Act::Closed,
            Outcome::Changed { id, value } => self.changed(id, value, public),
            Outcome::Action(id) => self.action(id, public),
            Outcome::None | Outcome::Unused => Act::None,
            Outcome::Redraw => Act::Redraw,
        }
    }

    /// The form that takes the events: the server form while it is open.
    pub fn top(&mut self) -> &mut Form {
        match &mut self.server {
            Some(e) => &mut e.form,
            None => &mut self.form,
        }
    }
}

/// What keeps web access from starting with these settings, if anything.
fn web_problem(draft: &Map<String, Json>) -> Option<&'static str> {
    if !draft.get("web_access").and_then(Json::as_bool).unwrap_or(false) {
        return None;
    }
    let bind = draft.get("web_access_bind").and_then(Json::as_str).unwrap_or("");
    let key_empty = draft.get("web_access_key").and_then(Json::as_str).unwrap_or("").is_empty();
    match bind.parse::<std::net::SocketAddr>() {
        Err(_) => Some("Not saved yet: enter the address as address:port."),
        Ok(a) if key_empty && !a.ip().is_loopback() => Some("Not saved yet: set a password, or listen on 127.0.0.1 only."),
        _ => None,
    }
}

fn trim_float(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The rows of every page, from `draft`.
fn rows(draft: &Map<String, Json>, problem: Option<&str>) -> Vec<Row> {
    let mut out = Vec::new();
    for (page, title) in PAGES.iter().enumerate() {
        out.push(Row::header(*title));
        if page == 4 {
            let servers: Vec<Server> = draft.get("servers").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            for (i, s) in servers.iter().enumerate() {
                out.push(Row::action(SERVER_ID + i as u32, s.name.clone(), "Edit"));
            }
            out.push(Row::action(ADD_SERVER, "Add a server", "Add server"));
        }
        for (i, fl) in FIELDS.iter().enumerate().filter(|(_, fl)| fl.page == page) {
            let id = FIELD_ID + i as u32;
            let v = draft.get(fl.key).cloned().unwrap_or(Json::Null);
            let row = match fl.kind {
                K::Check => Row::toggle(id, fl.label, v.as_bool().unwrap_or(false)),
                K::Text | K::Dir | K::Exe => Row::text(id, fl.label, v.as_str().unwrap_or("")),
                K::Password => Row::text(id, fl.label, v.as_str().unwrap_or("")).secret(),
                K::Num(lo, hi, unit) => {
                    Row::number(id, fl.label, v.as_f64().unwrap_or(0.0) as i32, lo as i32, hi as i32).unit(unit)
                }
                K::Float => Row::text(id, fl.label, trim_float(v.as_f64().unwrap_or(0.0))).placeholder("0"),
                K::Index(items) => Row::choice(id, fl.label, items, v.as_u64().unwrap_or(0) as usize),
                K::Str(items) => {
                    let cur = v.as_str().unwrap_or("");
                    let sel = items.iter().position(|(_, val)| val.eq_ignore_ascii_case(cur)).unwrap_or(0);
                    let labels: Vec<&str> = items.iter().map(|(l, _)| *l).collect();
                    Row::choice(id, fl.label, &labels, sel)
                }
                K::SpeedTag => Row::choice(id, fl.label, &SPEED_TAGS, v.as_u64().unwrap_or(0).min(9) as usize),
            };
            let help = if fl.key == "web_access" { problem.unwrap_or(fl.help) } else { fl.help };
            out.push(if help.is_empty() { row } else { row.help(help) });
        }
    }
    out
}

/// The marks the rows need after `set_rows`: Browse buttons, drop-downs, the server rows'
/// controls and lines.
fn mark(form: &mut Form, draft: &Map<String, Json>) {
    for (i, fl) in FIELDS.iter().enumerate() {
        let id = FIELD_ID + i as u32;
        match fl.kind {
            K::Dir | K::Exe => {
                form.show_with_suffix(id, FieldSuffix::new().button("Browse..."));
            }
            K::Index(_) | K::Str(_) | K::SpeedTag => {
                form.show_as_dropdown(id);
            }
            _ => {}
        }
    }
    let servers: Vec<Server> = draft.get("servers").cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    for (i, s) in servers.iter().enumerate() {
        let id = SERVER_ID + i as u32;
        let pill = if s.enabled { format!("Level {}", s.level) } else { "Off".to_string() };
        form.show_with_controls(id, RowControls::new().pill(pill).button("Edit").more(&SERVER_MENU));
        let ssl = if s.ssl { ", SSL" } else { "" };
        let conns = if s.connections == 1 { "1 connection".to_string() } else { format!("{} connections", s.connections) };
        form.describe_action(id, format!("{}:{}, {conns}{ssl}", s.address, s.port));
    }
    form.describe_action(
        ADD_SERVER,
        if servers.is_empty() {
            "No servers yet. mdnews needs one to download."
        } else {
            "Level 0 servers are used first; higher levels fill in what they miss."
        },
    );
}

fn server_rows(s: &Server, problem: Option<&str>) -> Vec<Row> {
    let name = Row::text(S_NAME, "Name", s.name.clone());
    vec![
        Row::header("Server"),
        match problem {
            Some(p) => name.help(p),
            None => name,
        },
        Row::text(S_ADDR, "Address", s.address.clone()),
        Row::number(S_PORT, "Port", s.port as i32, 1, 65535),
        Row::toggle(S_SSL, "SSL", s.ssl).help("Switches the port between 119 and 563."),
        Row::number(S_CONNS, "Connections", s.connections.max(1) as i32, 1, MAX_CONNECTIONS_PER_SERVER as i32),
        Row::toggle(S_GROUP, "Select group", s.select_group),
        Row::header("Sign in"),
        Row::toggle(S_AUTH, "Server requires authentication", s.auth),
        Row::text(S_USER, "Username", s.username.clone()),
        Row::text(S_PASS, "Password", s.password.clone()).secret(),
        Row::header("Options"),
        Row::toggle(S_ARTICLE, "ARTICLE command instead of BODY", s.article_cmd),
        Row::toggle(S_IDLE, "Stay connected while idle", s.connected_idle),
        Row::text(S_PURPOSE, "Server purpose", s.purpose.clone()),
        Row::number(S_AGE, "Max. age", s.max_age as i32, 0, 99_999).unit("days").help("0 has no retention limit."),
        Row::text(S_NIC, "Network adapter", s.nic.clone()),
        Row::number(S_QUOTA, "Monthly quota", s.quota_gb as i32, 0, 100_000).unit("GB").help("0 is unlimited."),
        Row::choice(S_LEVEL, "Level", &LEVELS, (s.level as usize).min(4)),
        Row::toggle(S_ENABLED, "Use this server", s.enabled),
    ]
}

fn read_server_unchecked(form: &Form, base: &Server) -> Result<Server, String> {
    let text = |id| match form.value(id) {
        Some(Value::Text(t)) => t,
        _ => String::new(),
    };
    let num = |id| match form.value(id) {
        Some(Value::Number(n)) => n,
        _ => 0,
    };
    let on = |id| matches!(form.value(id), Some(Value::Bool(true)));
    let mut s = base.clone();
    s.name = text(S_NAME).trim().to_string();
    s.address = text(S_ADDR).trim().to_string();
    s.port = num(S_PORT).clamp(0, 65535) as u16;
    s.ssl = on(S_SSL);
    s.connections = num(S_CONNS).clamp(1, MAX_CONNECTIONS_PER_SERVER as i32) as u32;
    s.select_group = on(S_GROUP);
    s.auth = on(S_AUTH);
    s.username = text(S_USER).trim().to_string();
    s.password = text(S_PASS);
    s.article_cmd = on(S_ARTICLE);
    s.connected_idle = on(S_IDLE);
    s.purpose = text(S_PURPOSE).trim().to_string();
    s.max_age = num(S_AGE).max(0) as u32;
    s.nic = text(S_NIC).trim().to_string();
    s.quota_gb = num(S_QUOTA).max(0) as u32;
    s.level = match form.value(S_LEVEL) {
        Some(Value::Choice(i)) => i as u32,
        _ => 0,
    };
    s.enabled = on(S_ENABLED);
    Ok(s)
}

fn read_server(form: &Form, base: &Server) -> Result<Server, String> {
    let s = read_server_unchecked(form, base)?;
    if s.name.is_empty() || s.address.is_empty() || s.port == 0 {
        return Err("A server needs a name, an address and a port.".into());
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        let mut s = Settings::default();
        s.servers = vec![Server { name: "One".into(), address: "news.example".into(), port: 563, ssl: true, connections: 8, enabled: true, ..Server::default() }];
        s
    }

    #[test]
    fn every_field_is_a_real_setting_on_a_real_page() {
        let value = serde_json::to_value(Settings::default()).unwrap();
        let map = value.as_object().unwrap();
        let mut seen = Vec::new();
        for fl in FIELDS {
            assert!(map.contains_key(fl.key), "{} is not a setting", fl.key);
            assert!(fl.page < PAGES.len() && fl.page != 4, "{} is on page {}", fl.key, fl.page);
            assert!(!seen.contains(&fl.key), "{} is bound twice", fl.key);
            seen.push(fl.key);
        }
    }

    #[test]
    fn setup_has_the_fifteen_pages_in_order() {
        let setup = Setup::open(&settings(), 0);
        assert_eq!(setup.form.categories(), PAGES.to_vec());
    }

    #[test]
    fn a_public_change_is_a_patch_and_a_private_one_replaces_the_settings() {
        let mut setup = Setup::open(&settings(), 0);
        let public = serde_json::to_value(settings().public_json()).unwrap();
        let i = FIELDS.iter().position(|fl| fl.key == "retry_count").unwrap() as u32;
        let act = setup.changed(FIELD_ID + i, Value::Number(7), &public);
        assert_eq!(act, Act::Send(vec![Command::MergeSettings(json!({ "retry_count": 7 }))]));

        let i = FIELDS.iter().position(|fl| fl.key == "notify_url").unwrap() as u32;
        let Act::Send(c) = setup.changed(FIELD_ID + i, Value::Text(" https://ntfy.example/t ".into()), &public) else { panic!() };
        let [Command::ReplaceSettings(s)] = c.as_slice() else { panic!() };
        assert_eq!(s.notify_url, "https://ntfy.example/t");
        // The earlier patch is kept although the snapshot is older than it.
        assert_eq!(s.retry_count, 7);
        assert_eq!(s.servers.len(), 1);
    }

    #[test]
    fn line_speed_waits_for_a_number_and_moves_both_settings() {
        let mut setup = Setup::open(&settings(), 6);
        let public = settings().public_json();
        let i = FIELDS.iter().position(|fl| fl.key == "max_speed_kbps").unwrap() as u32;
        assert_eq!(setup.changed(FIELD_ID + i, Value::Text("12a".into()), &public), Act::Redraw);
        let Act::Send(c) = setup.changed(FIELD_ID + i, Value::Text("1000".into()), &public) else { panic!() };
        assert_eq!(c, vec![Command::MergeSettings(json!({ "max_speed_kbps": 1000.0, "max_speed_mbps": 8.0 }))]);
    }

    #[test]
    fn web_access_is_not_sent_without_a_password_on_the_network() {
        let mut setup = Setup::open(&settings(), 13);
        let public = settings().public_json();
        let bind = FIELDS.iter().position(|fl| fl.key == "web_access_bind").unwrap() as u32;
        let on = FIELDS.iter().position(|fl| fl.key == "web_access").unwrap() as u32;
        setup.changed(FIELD_ID + bind, Value::Text("0.0.0.0:8480".into()), &public);
        assert_eq!(setup.changed(FIELD_ID + on, Value::Bool(true), &public), Act::Redraw);
        let key = FIELDS.iter().position(|fl| fl.key == "web_access_key").unwrap() as u32;
        let Act::Send(c) = setup.changed(FIELD_ID + key, Value::Text("pw".into()), &public) else { panic!() };
        let [Command::ReplaceSettings(s)] = c.as_slice() else { panic!() };
        assert!(s.web_access);
    }

    #[test]
    fn a_new_server_needs_a_name_an_address_and_a_port() {
        let mut setup = Setup::open(&settings(), 4);
        let public = settings().public_json();
        assert_eq!(setup.action(ADD_SERVER, &public), Act::Redraw);
        assert!(setup.server.is_some());
        // The address is empty.
        assert_eq!(setup.server_outcome(Outcome::Action(S_SAVE), &public), Act::Redraw);
        assert!(setup.server.is_some());
        setup.top().set_value(S_ADDR, Value::Text("backup.example".into()));
        let Act::Send(c) = setup.server_outcome(Outcome::Action(S_SAVE), &public) else { panic!() };
        let [Command::ReplaceSettings(s)] = c.as_slice() else { panic!() };
        assert_eq!(s.servers.len(), 2);
        assert_eq!(s.servers[1].address, "backup.example");
        assert!(setup.server.is_none());
    }

    #[test]
    fn ssl_flips_the_default_port() {
        let mut setup = Setup::open(&settings(), 4);
        let public = settings().public_json();
        setup.action(ADD_SERVER, &public);
        setup.top().set_value(S_PORT, Value::Number(PLAIN_PORT));
        setup.server_outcome(Outcome::Changed { id: S_SSL, value: Value::Bool(true) }, &public);
        assert_eq!(setup.top().value(S_PORT), Some(Value::Number(SSL_PORT)));
    }
}
