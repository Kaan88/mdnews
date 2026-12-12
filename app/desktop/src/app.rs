//! The window: the host's events turned into calls on the model in `ui.rs`, and the
//! engine's snapshots taken in on a timer.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use mdnews_core::command::Command;
use mdnews_core::model::{nzb_xml, sanitize_folder, HOME_URL, Settings};
use mdnews_core::engine::Event as EngineEvent;
use mdnews_core::host::EngineHost;
use mdnews_core::snapshot::EngineHandle;
use mdshared_ui::chrome::WinButton;
use mdshared_ui::gfx::{Painter, Rect};
use mdshared_ui::host::{App, Button, Cx, Event, KeyPress};
use mdshared_ui::keys::KeyName;
use mdshared_ui::menu_strip::Outcome;
use mdshared_ui::platform;
use mdshared_ui::press;
use mdshared_ui::rows::Nav;
use mdshared_ui::settings::Outcome as SetupOutcome;
use mdshared_ui::splitter::Axis;
use mdshared_ui::submenu::{self, Cascade};
use mdshared_ui::table::HeaderRelease;
use mdshared_ui::theme::{DARK, LIGHT};

use crate::setup::{Act, Setup};
use mdshared_ui::textarea::Outcome as TextOutcome;
use crate::stats::StatsView;
use crate::editor::{Btn, Done, Editor};
use crate::power::{Power, PowerAct};
use crate::tray::{self, Presence};
use crate::handover::Handover;
use crate::updates;
use mdshared_app::updater::{self, Files as UpdateFiles, Stage, Updates};
use mdshared_ui::infobar::Hit as BarHit;
use mdshared_ui::window_state::Saver;
use mdshared_ui::tray::Event as TrayEvent;
use mdnews_core::shutdown::{self, Countdown, CountdownStep, ShutdownMode, ShutdownOutcome};
use crate::ui::{Dialog, Cmd, ColumnCmd, Env, Hot, ListId, Pending, Tab, Tool, Ui, TABS};

/// How often the window takes the engine's newest snapshot.
const REFRESH: Duration = Duration::from_millis(250);
/// How long a short note stays.
const NOTE_FOR: Duration = Duration::from_secs(4);

/// Passes one event to a settings form, as Setup does.
fn route_form(form: &mut mdshared_ui::settings::Form, event: &Event, mods: mdshared_ui::keys::Mods, (px, py): (f32, f32)) -> SetupOutcome {
    match event {
        Event::PointerMove { x, y } => form.pointer(*x, *y),
        Event::Press { x, y, button: Button::Left, clicks } => form.press(*x, *y, mods, (*clicks).min(2) as u8),
        Event::Release { x, y, button: Button::Left } => form.release(*x, *y),
        Event::Wheel { dy, .. } => {
            if form.wheel(px, py, *dy) {
                SetupOutcome::Redraw
            } else {
                SetupOutcome::None
            }
        }
        Event::Key(k) => match &k.name {
            Some(n) => form.key_with_repeat(n, k.mods, k.text.as_deref(), k.repeat),
            None => SetupOutcome::None,
        },
        Event::CloseRequested => SetupOutcome::Closed,
        _ => SetupOutcome::None,
    }
}

/// What a native picker chose.
enum Picked {
    Folder(u64, String),
    UnrarFolder(u64, String),
    Export(u64, PathBuf),
}

pub struct Window {
    pub ui: Ui,
    engine: EngineHandle,
    seq: u64,
    blink: Option<Duration>,
    /// The header's columns menu, while it is open.
    columns: Option<Cascade<ColumnCmd>>,
    /// The list whose header a press is on (moving or resizing a column).
    header_press: Option<ListId>,
    split_drag: bool,
    pointer: (f32, f32),
    /// The engine's host, for what a snapshot does not carry: its events (messages, password
    /// requests) and the whole collections an NZB export needs. None in tests and screenshots.
    pub host: Option<EngineHost>,
    /// What a native picker chose, from its helper thread.
    picked_tx: mpsc::Sender<Picked>,
    picked_rx: mpsc::Receiver<Picked>,
    countdown: Countdown,
    /// Mock in tests: the power action is only logged.
    pub shutdown_mode: ShutdownMode,
    /// The tray icon and the notifications; none in tests and screenshots.
    presence: Option<Presence>,
    /// Engine events waiting for the dialog in front to close.
    waiting: std::collections::VecDeque<EngineEvent>,
    /// Later launches' NZB files; none in tests and screenshots.
    pub handover: Option<Handover>,
    /// Where the window sits, saved once it has been still a moment.
    place: Saver,
    /// The columns and lower pane height last written to the settings.
    saved_layouts: std::collections::BTreeMap<String, String>,
    saved_lower: Option<f32>,
    /// The toolkit updater: where the update stands, the files it would replace (none for a
    /// copy that cannot update itself), and its threads' answers.
    updates: Updates,
    update_files: Option<UpdateFiles>,
    update_tx: mpsc::Sender<updater::Event>,
    update_rx: mpsc::Receiver<updater::Event>,
    proxy: Option<mdshared_ui::host::Proxy<()>>,
}

impl Window {
    pub fn new(engine: EngineHandle, dark: bool) -> Window {
        let snap = engine.snapshot();
        let seq = snap.seq;
        let (picked_tx, picked_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        Window {
            ui: Ui::new(if dark { DARK } else { LIGHT }, snap),
            engine,
            seq,
            blink: platform::caret_blink_time(),
            columns: None,
            header_press: None,
            split_drag: false,
            pointer: (0.0, 0.0),
            host: None,
            picked_tx,
            picked_rx,
            countdown: Countdown::default(),
            shutdown_mode: ShutdownMode::Mock,
            presence: None,
            waiting: std::collections::VecDeque::new(),
            handover: None,
            place: Saver::new(),
            saved_layouts: Default::default(),
            saved_lower: None,
            updates: Updates::default(),
            update_files: None,
            update_tx,
            update_rx,
            proxy: None,
        }
    }

    /// Hands an updater thread's answer to the window and wakes it.
    fn update_post(&self) -> impl Fn(updater::Event) + Send + 'static {
        let tx = self.update_tx.clone();
        let proxy = self.proxy.clone();
        move |ev| {
            let _ = tx.send(ev);
            if let Some(p) = &proxy {
                p.send(());
            }
        }
    }

    /// Looks for a newer version; `manual` when the person asked, so the answer always shows.
    fn check_updates(&mut self, cx: &mut Cx<'_, ()>, manual: bool) {
        if matches!(self.updates.stage(), Stage::Installing(_) | Stage::Installed(_)) {
            if manual {
                let text = Updates::bar_label(&updates::APP, self.updates.stage());
                self.ui.dialog = Some(Dialog::info("Update", text));
                cx.request_redraw_all();
            }
            return;
        }
        if manual {
            self.ui.say("Looking for a newer version", cx.now());
        }
        updater::spawn_check(updates::APP, manual, updates::fetch, self.update_post());
    }

    /// Starts the installation of the version on offer.
    fn install_update(&mut self, cx: &mut Cx<'_, ()>) {
        let Some(files) = self.update_files.clone() else {
            self.ui.dialog = Some(Dialog::info("Update", updater::NOT_INSTALLED.to_string()));
            cx.request_redraw_all();
            return;
        };
        let Some(offer) = self.updates.begin() else { return };
        self.updates.set_relaunch(mdshared_app::relaunch::target(Some(&files)));
        self.log("Update", &format!("Downloading {} {}.", updates::APP.name, offer.version));
        updater::spawn_install(updates::APP, offer, files, updates::fetch, self.update_post());
        self.sync_update_bar(cx);
    }

    fn update_events(&mut self, cx: &mut Cx<'_, ()>) {
        while let Ok(ev) = self.update_rx.try_recv() {
            let message = match ev {
                updater::Event::Checked { manual, result } => {
                    if let Err(e) = &result {
                        self.log("Update", &format!("Could not look for a newer version: {e}"));
                    }
                    self.updates.checked(&updates::APP, manual, result)
                }
                updater::Event::Installed(result) => {
                    match &result {
                        Ok(()) => self.log("Update", "The new version is installed."),
                        Err(e) => self.log("Error", &format!("Update failed: {e}")),
                    }
                    self.updates.finished(&updates::APP, result)
                }
            };
            if let Some(text) = message {
                self.ui.dialog = Some(Dialog::info("Update", text));
            }
            // Install by itself once nothing is downloading, when that setting is on.
            let auto = self.ui.snap.settings.get("auto_update").and_then(|v| v.as_bool()).unwrap_or(false);
            if auto && self.update_files.is_some() && matches!(self.updates.stage(), Stage::Available(_)) && self.ui.snap.all_done {
                self.install_update(cx);
            }
        }
        self.sync_update_bar(cx);
    }

    fn sync_update_bar(&mut self, cx: &mut Cx<'_, ()>) {
        let bar = updates::bar(&self.updates);
        if bar != self.ui.update_bar {
            self.ui.update_bar = bar;
            cx.request_redraw_all();
        }
    }

    fn update_bar_hit(&mut self, cx: &mut Cx<'_, ()>, hit: BarHit) {
        match hit {
            BarHit::Action(updates::UPDATE) => self.install_update(cx),
            BarHit::Action(updates::RESTART) => {
                if let Some(t) = self.updates.relaunch_target() {
                    if let Ok(mut g) = updates::RELAUNCH.lock() {
                        *g = Some(t.to_path_buf());
                    }
                    self.quit(cx);
                }
            }
            BarHit::Close => self.updates.dismiss(),
            BarHit::Action(_) => {}
        }
        self.sync_update_bar(cx);
    }

    /// Puts back the columns and pane height the settings remember, and takes them as saved.
    pub fn restore_layout(&mut self) {
        let settings = self.ui.snap.settings.clone();
        self.ui.apply_layout(&settings);
        self.saved_layouts = self.ui.table_layouts();
        self.saved_lower = self.ui.lower_height();
    }

    /// Writes the columns and the pane height when they differ from what was saved.
    fn save_layout(&mut self) {
        let mut patch = serde_json::Map::new();
        let layouts = self.ui.table_layouts();
        if layouts != self.saved_layouts {
            patch.insert("table_layouts".into(), serde_json::json!(layouts));
            self.saved_layouts = layouts;
        }
        let lower = self.ui.lower_height();
        if lower != self.saved_lower {
            if let Some(h) = lower {
                patch.insert("thread_list_height".into(), serde_json::json!(h.round()));
            }
            self.saved_lower = lower;
        }
        if !patch.is_empty() {
            self.send(vec![Command::MergeSettings(serde_json::Value::Object(patch))]);
        }
    }

    /// Saves where the window and its columns are, then ends the program.
    fn quit(&mut self, cx: &mut Cx<'_, ()>) {
        self.save_layout();
        if let Some(v) = self.place.capture_now(cx.window()) {
            self.send(vec![Command::MergeSettings(serde_json::json!({ "window_state": v }))]);
        }
        // Taking the engine runs the commands sent so far, so they are saved before it stops.
        if let Some(h) = &mut self.host {
            h.with(|_| ());
        }
        cx.exit();
    }

    /// The window's close button: to the tray when that setting is on and the tray shows,
    /// otherwise the program ends.
    fn close_window(&mut self, cx: &mut Cx<'_, ()>) {
        let to_tray = self.ui.snap.settings.get("minimize_to_tray_on_close").and_then(|v| v.as_bool()).unwrap_or(true);
        if to_tray && self.presence.as_ref().is_some_and(Presence::shown) {
            // Wayland cannot hide a window: there closing exits as before.
            cx.hide_window();
        }
        if cx.hidden() {
            self.save_layout();
            self.update_tray(cx);
        } else {
            self.quit(cx);
        }
    }

    /// Files a later launch handed over go to the queue; such a launch brings the window forward.
    fn handed_over(&mut self, cx: &mut Cx<'_, ()>) {
        let Some(h) = &self.handover else { return };
        let (files, summoned) = h.take();
        let added = files.len();
        for f in files {
            self.engine.send(Command::AddNzbFile(f.to_string_lossy().into_owned(), false));
        }
        if added > 0 {
            self.ui.say(if added == 1 { "NZB added to the queue" } else { "NZBs added to the queue" }, cx.now());
        }
        if summoned || added > 0 {
            if cx.hidden() {
                cx.show_window();
            }
            cx.restore();
            cx.request_redraw_all();
        }
    }

    fn env(&self, cx: &Cx<'_, ()>, caret_on: bool) -> Env {
        let (w, h) = cx.size();
        Env { w, h, focused: cx.focused(), maximized: cx.maximized(), high_contrast: cx.high_contrast(), caret_on }
    }

    fn send(&mut self, commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        for c in commands {
            self.engine.send(c);
        }
    }

    fn refresh(&mut self, cx: &mut Cx<'_, ()>) {
        let snap = self.engine.snapshot();
        if snap.seq != self.seq {
            self.seq = snap.seq;
            self.ui.set_snapshot(snap);
            cx.request_redraw_all();
        }
        if let Some(h) = &mut self.host {
            self.waiting.extend(h.with(|e| e.take_events()));
        }
        self.engine_events(cx);
        while let Ok(p) = self.picked_rx.try_recv() {
            self.picked(cx, p);
        }
        self.tick_shutdown(cx);
        self.update_tray(cx);
        if let Some((_, at)) = &self.ui.note {
            if cx.now().duration_since(*at) > NOTE_FOR {
                self.ui.note = None;
                cx.request_redraw_all();
            }
        }
    }

    fn update_tray(&mut self, cx: &mut Cx<'_, ()>) {
        let hidden = cx.hidden();
        if let Some(p) = &mut self.presence {
            p.update(&self.ui.snap, hidden);
        }
    }

    fn tray_events(&mut self, cx: &mut Cx<'_, ()>) {
        let Some(p) = &self.presence else { return };
        for ev in p.events() {
            match ev {
                TrayEvent::Clicked | TrayEvent::Chosen(tray::SHOW) => {
                    if cx.hidden() {
                        cx.show_window();
                        cx.restore();
                    } else if ev == TrayEvent::Clicked && cx.window().is_minimized() == Some(true) {
                        cx.restore();
                    } else {
                        cx.hide_window();
                    }
                }
                TrayEvent::Chosen(tray::PAUSE) => self.send(vec![Command::TogglePause]),
                TrayEvent::Chosen(tray::CONNECT) => {
                    let c = if self.ui.snap.connected { Command::Disconnect } else { Command::Connect };
                    self.send(vec![c]);
                }
                TrayEvent::Chosen(tray::EXIT) => self.quit(cx),
                _ => {}
            }
        }
        self.update_tray(cx);
        cx.request_redraw_all();
    }

    fn log(&mut self, area: &str, line: &str) {
        if let Some(h) = &mut self.host {
            h.with(|e| e.log(area, line));
        }
    }

    fn shutdown_method(&self) -> String {
        self.ui.snap.settings.get("shutdown_method").and_then(|v| v.as_str()).unwrap_or("Exit").to_string()
    }

    /// Runs the armed countdown on the newest snapshot, as the Win32 window's timer does.
    fn tick_shutdown(&mut self, cx: &mut Cx<'_, ()>) {
        let now = Instant::now();
        let method = self.shutdown_method();
        match self.countdown.tick(now, self.ui.snap.all_done, &method) {
            CountdownStep::Nothing => {}
            CountdownStep::Started => self.log("Shutdown", "All tasks finished. Shutdown scheduled."),
            CountdownStep::Cancelled => self.log("Shutdown", "Countdown cancelled: unfinished tasks remain."),
            CountdownStep::Fire(action) => {
                self.log("Shutdown", &format!("All tasks finished. Running {}.", action.label()));
                if self.shutdown_mode == ShutdownMode::Real {
                    if let Some(h) = &mut self.host {
                        h.with(|e| e.save_all());
                    }
                }
                match shutdown::execute(action, self.shutdown_mode) {
                    Ok(ShutdownOutcome::Executed(d)) => self.log("Shutdown", &format!("{}: {d}", action.label())),
                    Ok(ShutdownOutcome::Mocked(d)) => self.log("Shutdown", &format!("{} simulated: {d}", action.label())),
                    Ok(ShutdownOutcome::ExitApplication) => {
                        self.log("Shutdown", "Exiting mdnews.");
                        self.quit(cx);
                    }
                    Err(err) => {
                        self.log("Error", &format!("Shutdown failed: {err}"));
                        self.ui.dialog = Some(Dialog::info("Shutdown", err));
                    }
                }
            }
        }
        if self.ui.shutdown_armed != self.countdown.armed {
            self.ui.shutdown_armed = self.countdown.armed;
            cx.request_redraw_all();
        }
        if let Some(p) = &mut self.ui.power {
            p.sync(&self.countdown, now);
            cx.request_redraw_all();
        }
    }

    fn power_event(&mut self, cx: &mut Cx<'_, ()>, event: &Event) {
        let mods = cx.mods();
        let pointer = self.pointer;
        if let Event::PointerMove { x, y } = event {
            self.pointer = (*x, *y);
        }
        let Some(p) = &mut self.ui.power else { return };
        let out = route_form(&mut p.form, event, mods, pointer);
        match p.outcome(out) {
            PowerAct::None => return,
            PowerAct::Redraw => {}
            PowerAct::Closed => self.ui.power = None,
            PowerAct::Method(m) => self.send(vec![Command::MergeSettings(serde_json::json!({ "shutdown_method": m }))]),
            PowerAct::Arm(on) => {
                if on {
                    self.countdown.armed = true;
                } else {
                    self.countdown.abort();
                }
                self.log("Shutdown", if on { "Shutdown armed." } else { "Shutdown disarmed." });
                self.tick_shutdown(cx);
            }
            PowerAct::Abort => {
                self.countdown.abort();
                self.log("Shutdown", "Shutdown aborted.");
                self.tick_shutdown(cx);
            }
        }
        cx.request_redraw_all();
    }

    fn picked(&mut self, cx: &mut Cx<'_, ()>, p: Picked) {
        match p {
            Picked::Folder(id, f) => self.send(vec![Command::SetFolder(id, f)]),
            Picked::UnrarFolder(id, f) => self.send(vec![Command::SetUnrarFolder(id, f)]),
            Picked::Export(id, path) => {
                let Some(h) = &mut self.host else { return };
                let Some(c) = h.with(|e| e.queue.iter().find(|c| c.id == id).cloned()) else { return };
                match std::fs::write(&path, nzb_xml(&c)) {
                    Ok(()) => {
                        let line = format!("Exported NZB to {}", path.display());
                        h.with(|e| e.log("Main", &line));
                        self.ui.say("NZB exported", cx.now());
                    }
                    Err(e) => self.ui.dialog = Some(Dialog::info("Export NZB", format!("Cannot write {}:\n{e}", path.display()))),
                }
            }
        }
        cx.request_redraw_all();
    }

    /// Shows what the engine asked for. A toast shows at once; a message, a password request
    /// or the feeds editor waits until nothing else is open over the window.
    fn engine_events(&mut self, cx: &mut Cx<'_, ()>) {
        while let Some(ev) = self.waiting.front() {
            let busy = self.ui.dialog.is_some() || self.ui.editor.is_some() || self.ui.setup.is_some();
            match ev {
                EngineEvent::Toast(t) => {
                    let t = t.clone();
                    self.ui.say(t, cx.now());
                }
                EngineEvent::Notify(title, text) => {
                    let balloon = self.ui.snap.settings.get("tray_balloon").and_then(|v| v.as_bool()).unwrap_or(true);
                    let away = cx.hidden() || !cx.focused();
                    match &mut self.presence {
                        Some(p) if balloon && away => p.notify(title, text),
                        _ => {
                            let line = format!("{title}: {text}");
                            self.ui.say(line, cx.now());
                        }
                    }
                }
                _ if busy => return,
                EngineEvent::Message(title, text) => self.ui.dialog = Some(Dialog::info(title, text.clone())),
                EngineEvent::PasswordNeeded(id) => {
                    let id = *id;
                    let name = self.ui.snap.queue.iter().find(|r| r.id == id).map(|r| r.subject.clone()).unwrap_or_default();
                    self.ui.dialog = Some(Dialog::password(&name, Pending::AskedPassword(id)));
                }
                EngineEvent::RssFeedsNeeded => self.run(cx, Cmd::RssFeeds),
            }
            self.waiting.pop_front();
            cx.request_redraw_all();
        }
    }

    /// Runs a command of the window.
    fn run(&mut self, cx: &mut Cx<'_, ()>, cmd: Cmd) {
        self.ui.menu = None;
        match cmd {
            Cmd::Exit => self.quit(cx),
            Cmd::CheckUpdates => self.check_updates(cx, true),
            Cmd::ImportNzb => {
                let start = self.download_dir();
                for p in platform::pick_files(start.as_deref(), "NZB files", &["nzb"]) {
                    self.send(vec![Command::AddNzbFile(p.to_string_lossy().into_owned(), false)]);
                }
            }
            Cmd::OpenDownloadFolder => {
                if let Some(dir) = self.download_dir() {
                    let _ = platform::reveal_in_file_manager(&dir);
                }
            }
            Cmd::OpenFolder => {
                if let Some(c) = self.ui.selected().first() {
                    let dir = PathBuf::from(&c.folder);
                    let _ = platform::reveal_in_file_manager(&dir);
                }
            }
            Cmd::Home => {
                let _ = platform::open_url(HOME_URL);
            }
            Cmd::Tab(t) => self.ui.tab = t,
            Cmd::LowerPane => {
                self.ui.lower_shown = !self.ui.lower_shown;
                let on = self.ui.lower_shown;
                self.send(vec![Command::MergeSettings(serde_json::json!({ "thread_list_visible": on }))]);
            }
            Cmd::SelectAll => {
                let id = self.focused_list();
                let l = self.ui.list_mut(id);
                l.sel.select_all(l.count);
            }
            Cmd::Filter => {
                self.ui.filter_focused = true;
                self.ui.filter.field_mut().select_all();
            }
            Cmd::Columns => {
                let id = self.ui.shown_lists()[0];
                let l = self.ui.list(id);
                self.columns = Some(self.ui.columns_menu(id, l.header.x + 40.0, l.header.bottom()));
            }
            Cmd::SpeedMenu => self.ui.menu = Some(self.ui.speed_menu()),
            Cmd::ExportNzb => {
                let Some(c) = self.ui.selected().first().map(|c| (c.id, c.subject.clone())) else { return };
                let dir = self.ui.snap.settings.get("download_dir").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let start = PathBuf::from(dir).join(format!("{}.nzb", sanitize_folder(&c.1)));
                let tx = self.picked_tx.clone();
                platform::pick_save_async(&start, move |path| {
                    if let Some(p) = path {
                        let _ = tx.send(Picked::Export(c.0, p));
                    }
                });
            }
            Cmd::ChangeFolder | Cmd::ChangeUnrarFolder => {
                let Some(c) = self.ui.selected().first().map(|c| (*c).clone()) else { return };
                let unrar = cmd == Cmd::ChangeUnrarFolder;
                let start = if !unrar {
                    c.folder.clone()
                } else if c.unrar_folder.is_empty() {
                    self.ui.snap.settings.get("unrar_dir").and_then(|v| v.as_str()).unwrap_or("").to_string()
                } else {
                    c.unrar_folder.clone()
                };
                let start = PathBuf::from(start);
                let tx = self.picked_tx.clone();
                let id = c.id;
                platform::pick_folder_async(Some(&start).filter(|p| p.is_dir()).map(|p| p.as_path()), move |path| {
                    if let Some(p) = path {
                        let f = p.to_string_lossy().into_owned();
                        let _ = tx.send(if unrar { Picked::UnrarFolder(id, f) } else { Picked::Folder(id, f) });
                    }
                });
            }
            Cmd::ShutdownWhenDone => {
                let method = self.shutdown_method();
                self.ui.power = Some(Power::open(&method, &self.countdown, Instant::now()));
            }
            Cmd::Notes => {
                let text = self.ui.snap.settings.get("notes").and_then(|v| v.as_str()).unwrap_or("").to_string();
                self.ui.filter_focused = false;
                self.ui.editor = Some(Editor::notes(&text));
            }
            Cmd::RssFeeds => {
                let filters = self.ui.snap.settings.get("rss_filters").and_then(|v| v.as_str()).unwrap_or("").to_string();
                self.ui.filter_focused = false;
                self.ui.editor = Some(Editor::rss_feeds(&self.ui.snap.rss_urls, &filters));
            }
            Cmd::Statistics => {
                self.ui.stats = Some(StatsView::new(0));
                self.ui.history.sel.reset();
                self.ui.history.scroll = 0.0;
                self.ui.filter_focused = false;
                self.ui.rebuild();
            }
            Cmd::RetryHistory => {
                if let Some(i) = self.ui.history_selected() {
                    let has_nzb = self.ui.snap.history.get(i).is_some_and(|h| !h.source.is_empty());
                    if has_nzb {
                        self.send(vec![Command::RetryHistory(i)]);
                        self.ui.say("Queued again", cx.now());
                    } else {
                        self.ui.dialog = Some(Dialog::info("Retry", "This entry has no saved NZB to queue again.".into()));
                    }
                }
            }
            Cmd::Setup => {
                self.ui.setup = Some(Setup::open(&Settings::load(), 0));
                self.ui.filter_focused = false;
            }
            Cmd::Submenu => {}
            other => {
                if let Some(d) = self.ui.dialog_for(other) {
                    self.ui.dialog = Some(d);
                    self.ui.filter_focused = false;
                } else {
                    let commands = self.ui.engine_commands(other);
                    self.send(commands);
                }
            }
        }
        cx.request_redraw_all();
    }

    fn download_dir(&self) -> Option<PathBuf> {
        let dir = self.ui.snap.settings.get("download_dir").and_then(|v| v.as_str()).unwrap_or("");
        (!dir.is_empty()).then(|| PathBuf::from(dir))
    }

    /// The list the keyboard works on.
    fn focused_list(&self) -> ListId {
        if self.ui.stats.is_some() {
            return ListId::History;
        }
        self.ui.shown_lists()[0]
    }

    fn close_dialog(&mut self, cx: &mut Cx<'_, ()>, ok: bool) {
        if let Some(d) = self.ui.dialog.take() {
            if ok {
                let commands = Ui::dialog_commands(&d.pending, &d.value());
                if let Pending::Delete(ids) = &d.pending {
                    let n = ids.len();
                    self.ui.queue.sel.reset();
                    self.ui.say(if n == 1 { "Removed from the queue".to_string() } else { format!("Removed {n} collections") }, cx.now());
                }
                self.send(commands);
            } else {
                self.send(Ui::dialog_cancel_commands(&d.pending));
            }
        }
        cx.request_redraw_all();
    }

    fn dialog_event(&mut self, cx: &mut Cx<'_, ()>, event: &Event) {
        let Some(d) = &mut self.ui.dialog else { return };
        if let Some(f) = &mut d.field {
            let r = d.field_rect;
            if f.on_event(cx, &mut d.input, r, true, event).taken() {
                cx.request_redraw_all();
                return;
            }
        }
        match event {
            Event::Key(KeyPress { name: Some(KeyName::Enter), .. }) => self.close_dialog(cx, true),
            Event::Key(KeyPress { name: Some(KeyName::Escape), .. }) | Event::CloseRequested => self.close_dialog(cx, false),
            Event::PointerMove { x, y } => self.hover(cx, *x, *y),
            Event::Press { x, y, button: Button::Left, .. } => {
                let env = self.env(cx, false);
                self.ui.pressed = self.ui.hit(&env, *x, *y);
                cx.request_redraw_all();
            }
            Event::Release { x, y, button: Button::Left } => {
                let env = self.env(cx, false);
                let hit = self.ui.hit(&env, *x, *y);
                if let (Some(Hot::DialogButton(i)), true) = (hit, hit == self.ui.pressed) {
                    self.close_dialog(cx, i == 0);
                }
                self.ui.pressed = None;
                cx.request_redraw_all();
            }
            _ => {}
        }
    }

    fn editor_done(&mut self, cx: &mut Cx<'_, ()>, done: Done) {
        if let Done::Saved(cmds, said) = done {
            self.send(cmds);
            self.ui.say(said, cx.now());
        }
        self.ui.editor = None;
        cx.request_redraw_all();
    }

    fn editor_event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        let Some(e) = &mut self.ui.editor else { return };
        // The text areas first: each sees pointer events, the focused one the keys.
        for i in 0..e.panes.len() {
            let area = e.area(i);
            if !area.valid() {
                continue;
            }
            let focused = i == e.focus;
            let out = e.panes[i].area.on_event(cx, area, focused, &event);
            if out == TextOutcome::Focus {
                e.focus = i;
                cx.request_redraw_all();
            }
            if out.taken() {
                return;
            }
        }
        match event {
            Event::CloseRequested => self.editor_done(cx, Done::Closed),
            Event::PointerMove { x, y } => self.hover(cx, x, y),
            Event::Press { x, y, button: Button::Left, .. } => {
                let env = self.env(cx, false);
                self.ui.pressed = self.ui.hit(&env, x, y);
                cx.request_redraw_all();
            }
            Event::Release { x, y, .. } => {
                let env = self.env(cx, false);
                let hit = self.ui.hit(&env, x, y);
                let pressed = self.ui.pressed.take();
                cx.request_redraw_all();
                if let (Some(Hot::EditorButton(i)), true) = (hit, hit == pressed) {
                    let Some(e) = &self.ui.editor else { return };
                    match e.buttons.get(i).map(|b| b.1) {
                        Some(Btn::Save) => {
                            let done = e.save();
                            self.editor_done(cx, done);
                        }
                        Some(Btn::Cancel) => self.editor_done(cx, Done::Closed),
                        Some(Btn::Help) => self.ui.dialog = Some(Dialog::info("Filter help", crate::editor::FILTER_HELP.into())),
                        None => {}
                    }
                }
            }
            Event::Key(k) => match (&k.name, k.mods.ctrl) {
                (Some(KeyName::Escape), _) => self.editor_done(cx, Done::Closed),
                (Some(KeyName::Enter), true) | (Some(KeyName::Char('s')), true) => {
                    let done = e.save();
                    self.editor_done(cx, done);
                }
                (Some(KeyName::Tab), false) => {
                    e.cycle(k.mods.shift);
                    cx.request_redraw_all();
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn stats_event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        let Some(s) = &mut self.ui.stats else { return };
        let r = s.search_rect;
        let before = s.search.text().to_string();
        let out = if r.w > 0.0 { s.search.on_event(cx, &mut s.input, r, s.search_focused, &event) } else { mdshared_ui::textfield::FieldOutcome::Unused };
        if out == mdshared_ui::textfield::FieldOutcome::Focus {
            s.search_focused = true;
        }
        let changed = s.search.text() != before;
        if changed {
            self.ui.history.scroll = 0.0;
            self.ui.history.sel.reset();
            self.ui.rebuild();
        }
        if out.taken() {
            cx.request_redraw_all();
            return;
        }
        match event {
            Event::CloseRequested => self.ui.stats = None,
            Event::PointerMove { x, y } => {
                if let Some(id) = self.header_press {
                    let l = self.ui.list_mut(id);
                    let header = l.header;
                    l.table.drag_to(header, x, y);
                } else {
                    self.hover(cx, x, y);
                    return;
                }
            }
            Event::Press { x, y, button, clicks } => {
                let env = self.env(cx, false);
                let hit = self.ui.hit(&env, x, y);
                if let Some(s) = &mut self.ui.stats {
                    if hit != Some(Hot::StatsSearch) {
                        s.search_focused = false;
                    }
                    if let (Some(Hot::StatsTab(i)), Button::Left) = (hit, button) {
                        s.page = i;
                    }
                }
                self.press(cx, x, y, button, clicks);
                return;
            }
            Event::Release { x, y, .. } => {
                let env = self.env(cx, false);
                let hit = self.ui.hit(&env, x, y);
                if hit.is_some() && hit == self.ui.pressed {
                    match hit {
                        Some(Hot::StatsClose) => self.ui.stats = None,
                        Some(Hot::StatsRetry) => self.run(cx, Cmd::RetryHistory),
                        _ => {}
                    }
                }
                self.release(cx, x, y);
                return;
            }
            Event::Wheel { dy, .. } => {
                let (x, y) = self.pointer;
                if self.ui.list_at(x, y).is_some() {
                    self.ui.history.wheel(dy);
                }
            }
            Event::Key(k) => {
                let searching = self.ui.stats.as_ref().is_some_and(|s| s.search_focused);
                match (&k.name, k.mods.ctrl) {
                    (Some(KeyName::Escape), _) if searching => {
                        if let Some(s) = &mut self.ui.stats {
                            s.search_focused = false;
                        }
                    }
                    (Some(KeyName::Escape), _) => self.ui.stats = None,
                    (Some(KeyName::Char('f')), true) => {
                        if let Some(s) = &mut self.ui.stats {
                            s.page = crate::stats::HISTORY;
                            s.search_focused = true;
                            s.search.field_mut().select_all();
                        }
                    }
                    (Some(KeyName::Enter), false) => self.run(cx, Cmd::RetryHistory),
                    (Some(KeyName::Tab), true) => {
                        if let Some(s) = &mut self.ui.stats {
                            let n = crate::stats::PAGES.len();
                            s.page = if k.mods.shift { (s.page + n - 1) % n } else { (s.page + 1) % n };
                        }
                    }
                    (Some(KeyName::Up | KeyName::Down | KeyName::Home | KeyName::End | KeyName::PageUp | KeyName::PageDown), false)
                        if !searching =>
                    {
                        self.key(cx, &k);
                    }
                    _ => {}
                }
            }
            _ => return,
        }
        cx.request_redraw_all();
    }

    fn setup_event(&mut self, cx: &mut Cx<'_, ()>, event: &Event) {
        let public = self.ui.snap.settings.clone();
        let (px, py) = self.pointer;
        let mods = cx.mods();
        let Some(s) = &mut self.ui.setup else { return };
        let in_server = s.server.is_some();
        let form = s.top();
        let out = match event {
            Event::PointerMove { x, y } => {
                self.pointer = (*x, *y);
                form.pointer(*x, *y)
            }
            Event::Press { x, y, button: Button::Left, clicks } => form.press(*x, *y, mods, (*clicks).min(2) as u8),
            Event::Release { x, y, button: Button::Left } => form.release(*x, *y),
            Event::Wheel { dy, .. } => {
                if form.wheel(px, py, *dy) {
                    SetupOutcome::Redraw
                } else {
                    SetupOutcome::None
                }
            }
            Event::Key(k) => match &k.name {
                Some(n) => form.key_with_repeat(n, k.mods, k.text.as_deref(), k.repeat),
                None => SetupOutcome::None,
            },
            Event::CloseRequested => SetupOutcome::Closed,
            _ => SetupOutcome::None,
        };
        let act = if in_server { s.server_outcome(out, &public) } else { s.outcome(out, &public) };
        self.setup_act(cx, act);
    }

    fn setup_act(&mut self, cx: &mut Cx<'_, ()>, act: Act) {
        match act {
            Act::None => return,
            Act::Redraw => {}
            Act::Closed => {
                if let Some(s) = self.ui.setup.take() {
                    let (on, bind, key) = s.web();
                    if let Some(line) = crate::web::start(&self.engine, on, &bind, &key) {
                        self.ui.say(line, cx.now());
                    }
                }
            }
            Act::Send(commands) => self.send(commands),
            Act::Browse { id, folder, current } => {
                let start = PathBuf::from(&current);
                let picked = if folder {
                    platform::pick_folder(Some(&start).filter(|p| p.is_dir()).map(|p| p.as_path()))
                } else {
                    let dir = start.parent().filter(|p| p.is_dir());
                    platform::pick_files(dir, "Programs", &["exe"]).into_iter().next()
                };
                if let Some(path) = picked {
                    let public = self.ui.snap.settings.clone();
                    if let Some(s) = &mut self.ui.setup {
                        let act = s.picked(id, path.to_string_lossy().into_owned(), &public);
                        self.setup_act(cx, act);
                        return;
                    }
                }
            }
        }
        cx.request_redraw_all();
    }

    fn hover(&mut self, cx: &mut Cx<'_, ()>, x: f32, y: f32) {
        self.pointer = (x, y);
        let env = self.env(cx, false);
        let hot = self.ui.hit(&env, x, y);
        if hot != self.ui.hot {
            self.ui.hot = hot;
            cx.request_redraw_all();
        }
        let cursor = match hot {
            Some(Hot::Split) => mdshared_ui::cursor::Cursor::ResizeNs,
            Some(Hot::Header(_, h)) => mdshared_ui::cursor::of_header(Some(h)).unwrap_or_default(),
            Some(Hot::Filter) => mdshared_ui::cursor::Cursor::Text,
            _ => mdshared_ui::cursor::Cursor::Default,
        };
        cx.set_cursor(cursor);
    }

    fn press(&mut self, cx: &mut Cx<'_, ()>, x: f32, y: f32, button: Button, clicks: u32) {
        let env = self.env(cx, false);
        let hit = self.ui.hit(&env, x, y);
        self.ui.pressed = hit;
        if hit != Some(Hot::Filter) {
            self.ui.filter_focused = false;
        }
        match (hit, button) {
            (Some(Hot::Title), Button::Left) if clicks >= 2 => cx.title_double_click(),
            (Some(Hot::Title), Button::Left) => cx.drag_window(),
            (Some(Hot::Speed), Button::Left) => self.run(cx, Cmd::SpeedMenu),
            (Some(Hot::Tab(i)), Button::Left) => self.ui.tab = TABS[i],
            (Some(Hot::Lower(i)), Button::Left) => self.ui.lower = i,
            (Some(Hot::Split), Button::Left) => {
                self.split_drag = self.ui.split.press(self.ui.split_area, Axis::Vertical, x, y);
            }
            (Some(Hot::Header(id, _)), Button::Left) => {
                let l = self.ui.list_mut(id);
                let header = l.header;
                if l.table.press_movable(header, x, y).is_some() {
                    self.header_press = Some(id);
                }
            }
            (Some(Hot::Header(id, _)), Button::Right) => {
                self.columns = Some(self.ui.columns_menu(id, x, y));
            }
            (Some(Hot::Row(id, i)), Button::Left | Button::Right) => {
                let mods = cx.mods();
                let l = self.ui.list_mut(id);
                if button == Button::Right {
                    l.sel.context(i);
                } else {
                    l.sel.click(i, mods);
                }
                if id == ListId::History && button == Button::Left && clicks >= 2 {
                    self.run(cx, Cmd::RetryHistory);
                }
                if id == ListId::Queue {
                    self.ui.files.scroll = 0.0;
                    self.ui.rebuild();
                    if button == Button::Right {
                        self.ui.menu = Some(self.ui.queue_menu(x, y));
                    } else if clicks >= 2 {
                        let paused = self.ui.current().is_some_and(|c| c.status == Some(mdnews_core::model::ItemStatus::Paused));
                        self.run(cx, if paused { Cmd::Resume } else { Cmd::Hold });
                    }
                }
            }
            (None, Button::Right) if self.ui.list_at(x, y) == Some(ListId::Queue) => {
                self.ui.queue.sel.reset();
                self.ui.menu = Some(self.ui.queue_menu(x, y));
            }
            _ => {}
        }
        cx.request_redraw_all();
    }

    fn release(&mut self, cx: &mut Cx<'_, ()>, x: f32, y: f32) {
        let env = self.env(cx, false);
        let hit = self.ui.hit(&env, x, y);
        let mut moved = false;
        if self.split_drag {
            self.ui.split.release();
            self.split_drag = false;
            moved = true;
        }
        if let Some(id) = self.header_press.take() {
            let l = self.ui.list_mut(id);
            let header = l.header;
            if let HeaderRelease::Click(k) = l.table.release_at(header, x, y) {
                l.table.toggle_sort(k);
                self.ui.rebuild();
            }
            moved = true;
        }
        if moved {
            self.save_layout();
        }
        if hit == self.ui.pressed {
            match hit {
                Some(Hot::Caption(b)) => match b {
                    WinButton::Close => self.close_window(cx),
                    WinButton::Max => cx.toggle_maximize(),
                    WinButton::Min => cx.minimize(),
                },
                Some(Hot::Tool(t)) if !self.tool_disabled(t) => self.run(cx, t.cmd()),
                Some(Hot::UpdateBar(h)) => self.update_bar_hit(cx, h),
                _ => {}
            }
        }
        self.ui.pressed = None;
        cx.request_redraw_all();
    }

    fn tool_disabled(&self, t: Tool) -> bool {
        match t {
            Tool::Resume | Tool::Hold | Tool::Up | Tool::Down | Tool::Delete => self.ui.queue.sel.is_empty(),
            Tool::Par2Start => self.ui.par2.sel.cursor().is_none(),
            _ => false,
        }
    }

    /// A key no menu, dialog or field took.
    fn key(&mut self, cx: &mut Cx<'_, ()>, k: &KeyPress) {
        let m = k.mods;
        let Some(name) = k.name.clone() else { return };
        let cmd = match (name.clone(), m.ctrl, m.shift, m.alt) {
            (KeyName::F(1), false, false, false) => Some(Cmd::Pause),
            (KeyName::F(9), false, false, false) => Some(Cmd::LowerPane),
            (KeyName::Char('o'), true, false, false) => Some(Cmd::ImportNzb),
            (KeyName::Char('d'), true, false, false) => Some(Cmd::Resume),
            (KeyName::Char('p'), true, false, false) => Some(Cmd::Hold),
            (KeyName::Char('e'), true, false, false) => Some(Cmd::ExportNzb),
            (KeyName::Char('s'), true, false, false) => Some(Cmd::Setup),
            (KeyName::Char('a'), true, false, false) => Some(Cmd::SelectAll),
            (KeyName::Char('f'), true, false, false) => Some(Cmd::Filter),
            (KeyName::Up, true, false, false) if self.ui.tab == Tab::Queue => Some(Cmd::Up),
            (KeyName::Down, true, false, false) if self.ui.tab == Tab::Queue => Some(Cmd::Down),
            (KeyName::Home, true, false, false) if self.ui.tab == Tab::Queue => Some(Cmd::Top),
            (KeyName::End, true, false, false) if self.ui.tab == Tab::Queue => Some(Cmd::Bottom),
            (KeyName::Delete, false, false, false) if self.ui.tab == Tab::Queue => Some(Cmd::Delete),
            (KeyName::Tab, true, shift, false) => {
                let i = self.ui.tab.index();
                Some(Cmd::Tab(TABS[if shift { (i + 3) % 4 } else { (i + 1) % 4 }]))
            }
            (KeyName::Char(c @ '1'..='4'), true, false, false) => Some(Cmd::Tab(TABS[c as usize - '1' as usize])),
            (KeyName::F(10), false, true, false) => {
                self.context_from_keyboard(cx);
                None
            }
            (KeyName::Enter, false, false, false) if self.ui.tab == Tab::Queue => {
                let paused = self.ui.current().is_some_and(|c| c.status == Some(mdnews_core::model::ItemStatus::Paused));
                Some(if paused { Cmd::Resume } else { Cmd::Hold })
            }
            _ => None,
        };
        if let Some(cmd) = cmd {
            self.run(cx, cmd);
            return;
        }
        let nav = match name {
            KeyName::Up => Some(Nav::Up),
            KeyName::Down => Some(Nav::Down),
            KeyName::Home => Some(Nav::Home),
            KeyName::End => Some(Nav::End),
            KeyName::PageUp => Some(Nav::PageUp),
            KeyName::PageDown => Some(Nav::PageDown),
            _ => None,
        };
        if let Some(nav) = nav {
            let id = self.focused_list();
            if self.ui.list_mut(id).nav(nav, m.shift) {
                self.ui.rebuild();
                cx.request_redraw_all();
            }
        }
    }

    fn context_from_keyboard(&mut self, cx: &mut Cx<'_, ()>) {
        if self.ui.tab != Tab::Queue {
            return;
        }
        let l = &self.ui.queue;
        let row = l.sel.cursor().unwrap_or(0);
        let r = l.rows().rect(l.body, row);
        self.ui.menu = Some(self.ui.queue_menu(r.x + 40.0, r.bottom()));
        cx.request_redraw_all();
    }

    fn act_menu(&mut self, cx: &mut Cx<'_, ()>, out: submenu::Outcome<Cmd>) -> bool {
        match out {
            submenu::Outcome::Chosen(cmd) => {
                self.ui.menu = None;
                self.run(cx, cmd);
            }
            submenu::Outcome::Close | submenu::Outcome::Outside => self.ui.menu = None,
            submenu::Outcome::Changed => {}
            _ => return false,
        }
        cx.request_redraw_all();
        true
    }

    fn act_columns(&mut self, cx: &mut Cx<'_, ()>, out: submenu::Outcome<ColumnCmd>) -> bool {
        match out {
            submenu::Outcome::Chosen(ColumnCmd(id, choice)) => {
                self.columns = None;
                self.ui.list_mut(id).table.apply_choice(choice);
                self.save_layout();
            }
            submenu::Outcome::Close | submenu::Outcome::Outside => self.columns = None,
            submenu::Outcome::Changed => {}
            _ => return false,
        }
        cx.request_redraw_all();
        true
    }

    fn act_strip(&mut self, cx: &mut Cx<'_, ()>, out: Outcome<Cmd>) -> bool {
        match out {
            Outcome::Ignored => return false,
            Outcome::Chosen(cmd) => self.run(cx, cmd),
            _ => {}
        }
        cx.request_redraw_all();
        true
    }

    /// Gives the event to whatever pops up over the window first. True when it was taken.
    fn popups(&mut self, cx: &mut Cx<'_, ()>, event: &Event) -> bool {
        if let Some(m) = &mut self.columns {
            let out = match event {
                Event::PointerMove { x, y } => {
                    if m.pointer(*x, *y, cx.now()) {
                        cx.request_redraw_all();
                    }
                    return true;
                }
                Event::Press { x, y, .. } => m.click(*x, *y),
                Event::Key(k) => match &k.name {
                    Some(name) => m.key(name),
                    None => return true,
                },
                Event::Wheel { dy, .. } => {
                    let (x, y) = self.pointer;
                    m.wheel(x, y, *dy);
                    cx.request_redraw_all();
                    return true;
                }
                Event::Wake(_) => {
                    m.tick(cx.now());
                    cx.request_redraw_all();
                    return false;
                }
                Event::Release { .. } => return true,
                _ => return false,
            };
            return self.act_columns(cx, out);
        }
        if let Some(m) = &mut self.ui.menu {
            let out = match event {
                Event::PointerMove { x, y } => {
                    if m.pointer(*x, *y, cx.now()) {
                        cx.request_redraw_all();
                    }
                    return true;
                }
                Event::Press { x, y, .. } => m.click(*x, *y),
                Event::Key(k) => match &k.name {
                    Some(name) => m.key(name),
                    None => return true,
                },
                Event::Wheel { dy, .. } => {
                    let (x, y) = self.pointer;
                    m.wheel(x, y, *dy);
                    cx.request_redraw_all();
                    return true;
                }
                Event::Wake(_) => {
                    m.tick(cx.now());
                    cx.request_redraw_all();
                    return false;
                }
                Event::Release { .. } => return true,
                _ => return false,
            };
            return self.act_menu(cx, out);
        }
        // The menu bar.
        let out = match event {
            Event::PointerMove { x, y } => {
                let o = self.ui.strip.route_pointer(*x, *y, cx.now());
                if o.changed {
                    cx.request_redraw_all();
                }
                return self.ui.strip.open().is_some();
            }
            Event::PointerLeave => {
                self.ui.strip.pointer_left();
                return false;
            }
            Event::Press { x, y, button: Button::Left, .. } => self.ui.strip.press(*x, *y),
            Event::Press { .. } if self.ui.strip.open().is_some() => {
                self.ui.strip.close();
                Outcome::Changed
            }
            Event::Modifiers(m) => self.ui.strip.modifiers(*m),
            Event::MenuKey { mods, .. } => self.ui.strip.modifiers(*mods),
            Event::Key(k) if !self.ui.filter_focused || self.ui.strip.is_active() => match &k.name {
                Some(name) => self.ui.strip.key(name, k.mods),
                None => Outcome::Ignored,
            },
            Event::Wake(now) => {
                self.ui.strip.tick(*now);
                cx.request_redraw_all();
                Outcome::Ignored
            }
            Event::Release { .. } if self.ui.strip.open().is_some() => return true,
            _ => Outcome::Ignored,
        };
        self.act_strip(cx, out)
    }

    fn wake(&self, cx: &mut Cx<'_, ()>) {
        let due = [
            self.ui.strip.deadline(),
            self.ui.menu.as_ref().and_then(Cascade::deadline),
            self.columns.as_ref().and_then(Cascade::deadline),
        ];
        if let Some(at) = due.into_iter().flatten().min() {
            cx.wake_at(at);
        }
    }
}

impl App for Window {
    type Message = ();

    fn start(&mut self, cx: &mut Cx<'_, ()>) {
        cx.timer_at("refresh", Instant::now() + REFRESH);
        let saved = self.ui.snap.settings.get("window_state").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !saved.is_empty() {
            cx.restore_place(&saved);
            self.place = Saver::new().with_saved(&saved);
        }
        if let Some(h) = &self.handover {
            h.attach(cx.proxy());
        }
        if self.host.is_some() {
            self.proxy = Some(cx.proxy());
            let minutes = updates::interval(&self.ui.snap.settings);
            self.update_files = updater::installed_files(&updates::APP);
            if let Some(files) = self.update_files.clone() {
                updater::spawn_at_launch(updates::APP, files, minutes > 0, updates::fetch, self.update_post());
            }
            if minutes > 0 {
                cx.timer_at("update-check", Instant::now() + Duration::from_secs(minutes * 60));
            }
        }
        if self.host.is_some() {
            let proxy = cx.proxy();
            self.presence = Some(Presence::open(move || {
                proxy.send(());
            }));
        }
    }

    fn message(&mut self, cx: &mut Cx<'_, ()>, _message: ()) {
        self.tray_events(cx);
        self.handed_over(cx);
        self.update_events(cx);
    }

    fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, name: &str) {
        if name == "update-check" {
            let minutes = updates::interval(&self.ui.snap.settings);
            if minutes > 0 {
                if self.update_files.is_some() {
                    self.check_updates(cx, false);
                }
                cx.timer_at("update-check", cx.now() + Duration::from_secs(minutes * 60));
            }
            return;
        }
        if name == "place" {
            if let Some(v) = self.place.capture(cx.now(), cx.window()) {
                self.send(vec![Command::MergeSettings(serde_json::json!({ "window_state": v }))]);
            }
            return;
        }
        if name == "refresh" {
            self.refresh(cx);
            cx.timer_at("refresh", cx.now() + REFRESH);
            return;
        }
        let r = self.ui.filter_rect;
        if self.ui.filter.on_timer(cx, &mut self.ui.filter_input, r, name).taken() {
            return;
        }
        if let Some(e) = &mut self.ui.editor {
            for i in 0..e.panes.len() {
                let area = e.area(i);
                if e.panes[i].area.on_timer(cx, area, name).taken() {
                    return;
                }
            }
        }
        if let Some(s) = &mut self.ui.stats {
            let r = s.search_rect;
            if s.search.on_timer(cx, &mut s.input, r, name).taken() {
                return;
            }
        }
        if let Some(d) = &mut self.ui.dialog {
            if let Some(f) = &mut d.field {
                let r = d.field_rect;
                f.on_timer(cx, &mut d.input, r, name);
            }
        }
    }

    fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
        if press::is_lost(&event) {
            self.ui.pressed = None;
            self.header_press = None;
            if self.split_drag {
                self.ui.split.release();
                self.split_drag = false;
            }
        }
        match &event {
            Event::CloseRequested if !self.ui.sheet_open() => {
                self.close_window(cx);
                return;
            }
            Event::Moved { .. } | Event::Resize { .. } => {
                let at = self.place.changed(cx.now());
                cx.timer_at("place", at);
                cx.request_redraw_all();
            }
            Event::Theme { dark } => {
                self.ui.pal = if *dark { DARK } else { LIGHT };
                cx.set_dark(*dark);
                cx.request_redraw_all();
            }
            Event::Focus(_) | Event::Scale(_) | Event::Contrast(_) => cx.request_redraw_all(),
            Event::FileDropped(path) => {
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nzb")) {
                    self.send(vec![Command::AddNzbFile(path.to_string_lossy().into_owned(), false)]);
                    self.ui.say("NZB added to the queue", cx.now());
                }
                cx.request_redraw_all();
            }
            _ => {}
        }
        if self.ui.setup.is_some() {
            self.setup_event(cx, &event);
            return;
        }
        if self.ui.dialog.is_some() {
            self.dialog_event(cx, &event);
            self.wake(cx);
            return;
        }
        if self.ui.power.is_some() {
            self.power_event(cx, &event);
            self.wake(cx);
            return;
        }
        if self.ui.editor.is_some() {
            self.editor_event(cx, event);
            self.wake(cx);
            return;
        }
        if self.ui.stats.is_some() {
            if !self.popups(cx, &event) {
                self.stats_event(cx, event);
            }
            self.wake(cx);
            return;
        }
        if self.popups(cx, &event) {
            self.wake(cx);
            return;
        }
        // The filter field.
        let r = self.ui.filter_rect;
        let focused = self.ui.filter_focused;
        let before = self.ui.filter.text().to_string();
        let out = self.ui.filter.on_event(cx, &mut self.ui.filter_input, r, focused, &event);
        if out == mdshared_ui::textfield::FieldOutcome::Focus {
            self.ui.filter_focused = true;
        }
        if self.ui.filter.text() != before {
            self.ui.queue.scroll = 0.0;
            self.ui.rebuild();
        }
        if out.taken() {
            cx.request_redraw_all();
            return;
        }
        match event {
            Event::PointerMove { x, y } => {
                if self.split_drag {
                    self.ui.split.drag(self.ui.split_area, Axis::Vertical, x, y);
                    cx.request_redraw_all();
                } else if let Some(id) = self.header_press {
                    let l = self.ui.list_mut(id);
                    let header = l.header;
                    l.table.drag_to(header, x, y);
                    cx.request_redraw_all();
                } else {
                    self.hover(cx, x, y);
                }
            }
            Event::PointerLeave => {
                self.ui.hot = None;
                cx.request_redraw_all();
            }
            Event::Press { x, y, button, clicks } => self.press(cx, x, y, button, clicks),
            Event::Release { x, y, .. } => self.release(cx, x, y),
            Event::Wheel { dy, .. } => {
                let (x, y) = self.pointer;
                if let Some(id) = self.ui.list_at(x, y) {
                    if self.ui.list_mut(id).wheel(dy) {
                        cx.request_redraw_all();
                    }
                }
            }
            Event::Key(k) => {
                if self.ui.filter_focused && k.name == Some(KeyName::Escape) {
                    self.ui.filter_focused = false;
                    cx.request_redraw_all();
                } else if !self.ui.filter_focused || k.mods.ctrl || matches!(k.name, Some(KeyName::F(_))) {
                    self.key(cx, &k);
                }
            }
            _ => {}
        }
        self.wake(cx);
    }

    fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _damage: Rect) {
        if let Some(e) = &mut self.ui.editor {
            let focused = cx.focused();
            let i = e.focus;
            let caret_on = e.panes[i].area.blink_caret(cx.anim(), "caret", self.blink, focused);
            let env = self.env(cx, caret_on);
            self.ui.draw(p, &env);
            return;
        }
        let stats_search = self.ui.stats.as_ref().is_some_and(|s| s.search_focused);
        let caret_on = self.ui.filter_focused || stats_search || self.ui.dialog.as_ref().is_some_and(|d| d.field.is_some());
        let caret_on = if caret_on {
            let field = match (&mut self.ui.dialog, &mut self.ui.stats) {
                (Some(d), _) => d.field.as_mut().map(|f| f.field_mut()),
                (None, Some(st)) if stats_search => Some(st.search.field_mut()),
                _ => Some(self.ui.filter.field_mut()),
            };
            let focused = cx.focused();
            field.is_some_and(|f| f.blink_caret(cx.anim(), "caret", self.blink, focused))
        } else {
            false
        };
        let env = self.env(cx, caret_on);
        self.ui.draw(p, &env);
    }
}
