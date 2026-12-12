//! mdnews: the Usenet downloader's window, drawn with the MD shared toolkit.
//!
//! `mdnews [--config DIR] [NZB ...]` opens the window on the engine.
//! `mdnews --screenshot PATH [--dark] [--tab queue|par2|log|rss] [--size WxH] [--scale S]`
//! renders the window on the demo engine to a PNG without opening anything, for the
//! screenshot checks.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod queue;
mod setup;
mod editor;
mod power;
mod tray;
mod handover;
mod updates;
mod stats;
mod web;
mod ui;


use mdnews_core::command::Command;
use mdnews_core::engine::{showcase_engine, Engine};
use mdnews_core::host::{EngineHost, TICK_INTERVAL};
use mdnews_core::model::{Settings, APP_NAME};
use mdshared_ui::host::{self, Config};

#[derive(Default)]
struct Args {
    screenshot: Option<String>,
    dark: Option<bool>,
    tab: Option<String>,
    /// Screenshot only: a menu of the bar to open (0 File .. 4 Help), or `context`.
    menu: Option<String>,
    /// Screenshot only: a dialog to show (`delete`, `rename`, `about`, `speed`).
    dialog: Option<String>,
    size: (f32, f32),
    scale: f32,
    nzbs: Vec<String>,
}

fn parse(args: &[String]) -> Args {
    let mut a = Args { size: (1280.0, 800.0), scale: 1.0, ..Args::default() };
    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--config" => {
                if let Some(d) = it.next() {
                    std::fs::create_dir_all(d).ok();
                    // SAFETY: set before any other thread starts.
                    unsafe { std::env::set_var("NQ_CONFIG", d) };
                }
            }
            "--screenshot" => a.screenshot = it.next().cloned(),
            "--dark" => a.dark = Some(true),
            "--light" => a.dark = Some(false),
            "--tab" => a.tab = it.next().cloned(),
            "--menu" => a.menu = it.next().cloned(),
            "--dialog" => a.dialog = it.next().cloned(),
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|s| s.split_once('x')) {
                    a.size = (w.parse().unwrap_or(1280.0), h.parse().unwrap_or(800.0));
                }
            }
            "--scale" => a.scale = it.next().and_then(|s| s.parse().ok()).unwrap_or(1.0),
            other if !other.starts_with("--") => a.nzbs.push(other.to_string()),
            _ => {}
        }
    }
    a
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let a = parse(&args);
    if let Some(path) = &a.screenshot {
        std::process::exit(match screenshot::render(&a, path) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        });
    }
    // One window per user: a second launch hands its NZB files over and ends.
    let settings_path = mdnews_core::model::settings_path();
    // A restart after an update waits for the old window to be gone before it looks for one.
    mdshared_app::relaunch::wait_for_predecessor(args.iter().cloned(), &settings_path);
    // Setup → User interface → Allow only one instance (on by default) turns the handover off. It
    // is read without loading the settings, which can write them, before this window owns them.
    let one_window = std::fs::read(&settings_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|v| v.get("single_instance").and_then(|v| v.as_bool()))
        .unwrap_or(true);
    if one_window && handover::forward(&settings_path, &a.nzbs) {
        return;
    }
    let handover = if one_window { handover::Handover::listen(&settings_path) } else { None };
    let mut host = EngineHost::new(Engine::new(Settings::load(), false));
    host.log("Main", "MD shared front end.");
    host.start(TICK_INTERVAL);
    host.checkin();
    let handle = host.handle();
    let snap = handle.snapshot();
    if snap.settings.get("startup_connect").and_then(|v| v.as_bool()).unwrap_or(false) {
        handle.send(Command::Connect);
    }
    for p in &a.nzbs {
        handle.send(Command::AddNzbFile(p.clone(), false));
    }
    let (on, bind, key) = host.with(|e| (e.settings.web_access, e.settings.web_access_bind.clone(), e.settings.web_access_key.clone()));
    if let Some(line) = web::start(&handle, on, &bind, &key) {
        host.with(|e| e.log("Web", &line));
    }
    let dark = a.dark.unwrap_or_else(mdshared_ui::platform::system_is_dark);
    let mut window = app::Window::new(handle, dark);
    window.restore_layout();
    window.handover = handover;
    // The window drains the engine's events and reads whole collections through the host; it
    // stops the engine's thread when the window closes.
    window.host = Some(host);
    window.shutdown_mode = mdnews_core::shutdown::ShutdownMode::Real;
    let config = Config::new(APP_NAME).size(1280.0, 800.0).min_size(760.0, 480.0).app_id("mdnews").dark(dark);
    if let Err(e) = host::run(config, window) {
        eprintln!("{APP_NAME}: {e}");
        std::process::exit(1);
    }
    // The window and the engine are gone: start the version an update installed, if asked.
    let restart = updates::RELAUNCH.lock().ok().and_then(|mut g| g.take());
    if let Some(target) = restart {
        if let Err(e) = mdshared_app::relaunch::spawn(&target) {
            eprintln!("{APP_NAME}: could not restart: {e}");
        }
    }
}

mod screenshot {
    use super::*;
    use crate::setup::Setup;
    use crate::ui::{Cmd, Env, Tab, Ui};
    use mdshared_text::bitmap::Bitmap;
    use mdshared_ui::gfx::{Gfx, Painter};
    use mdshared_ui::theme::{DARK, LIGHT};

    /// The window as the demo engine fills it, painted to a PNG.
    pub fn render(a: &Args, path: &str) -> Result<(), String> {
        let mut host = EngineHost::new(showcase_engine());
        host.pump_local();
        let snap = host.handle().snapshot();
        let dark = a.dark.unwrap_or(false);
        let mut ui = Ui::new(if dark { DARK } else { LIGHT }, snap);
        ui.tab = match a.tab.as_deref() {
            Some("par2") => Tab::Par2,
            Some("log") => Tab::Log,
            Some("rss") => Tab::Rss,
            _ => Tab::Queue,
        };
        // Something selected, so the lower pane shows files.
        if ui.queue.count > 1 {
            ui.queue.sel.select_only(1);
            ui.rebuild();
        }
        match a.dialog.as_deref() {
            Some("delete") => ui.dialog = ui.dialog_for(Cmd::Delete),
            Some("rename") => ui.dialog = ui.dialog_for(Cmd::Rename),
            Some("about") => ui.dialog = ui.dialog_for(Cmd::About),
            Some("speed") => ui.dialog = ui.dialog_for(Cmd::SpeedCustom),
            Some("server") => {
                let mut setup = Setup::open(&host.with(|e| e.settings.clone()), 4);
                setup.edit_server(Some(0));
                ui.setup = Some(setup);
            }
            Some("shutdown") => {
                let c = mdnews_core::shutdown::Countdown { armed: true, until: Some(std::time::Instant::now() + std::time::Duration::from_secs(12)) };
                ui.power = Some(crate::power::Power::open("Exit", &c, std::time::Instant::now()));
            }
            Some(d) if d.starts_with("update:") => {
                let mut u = mdshared_app::updater::Updates::default();
                u.preview(&d["update:".len()..]);
                ui.update_bar = crate::updates::bar(&u);
            }
            Some("notes") => ui.editor = Some(crate::editor::Editor::notes("Ask Deniz about the second server.\nThe archive password for the tools set is in the mail from March.")),
            Some("rss") => {
                let filters = ui.snap.settings.get("rss_filters").and_then(|v| v.as_str()).unwrap_or("").to_string();
                ui.editor = Some(crate::editor::Editor::rss_feeds(&ui.snap.rss_urls.clone(), &filters));
            }
            Some(d) if d.starts_with("stats") => {
                let page = d.split(':').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                ui.stats = Some(crate::stats::StatsView::new(page));
                ui.rebuild();
                if ui.history.count > 1 {
                    ui.history.sel.select_only(1);
                }
            }
            Some(d) if d.starts_with("setup") => {
                let page = d.split(':').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                ui.setup = Some(Setup::open(&host.with(|e| e.settings.clone()), page));
            }
            _ => {}
        }
        if let Some(menu) = a.menu.as_deref() {
            // A first paint lays the bar and the rows out, so the menu opens where it belongs.
            paint(&mut ui, a.size, a.scale, path)?;
            match menu {
                "context" => {
                    let r = ui.queue.rows().rect(ui.queue.body, 1);
                    ui.menu = Some(ui.queue_menu(r.x + 160.0, r.cy()));
                }
                "speed" => ui.menu = Some(ui.speed_menu()),
                n => {
                    ui.strip.open_menu(n.parse().unwrap_or(0));
                }
            }
        }
        paint(&mut ui, a.size, a.scale, path)
    }

    pub fn paint(ui: &mut Ui, (w, h): (f32, f32), scale: f32, path: &str) -> Result<(), String> {
        let env = Env { w, h, focused: true, maximized: false, high_contrast: false, caret_on: false };
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            // Twice: the first pass lays out what the second hit-tests and draws over.
            ui.draw(&mut p, &env);
            ui.draw(&mut p, &env);
        }
        bmp.write_png(std::path::Path::new(path)).map_err(|e| format!("{path}: {e}"))
    }
}
