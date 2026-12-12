//! Web access: serves the JSON API and the web UI of `mdnews-server` from this process, on the
//! engine handle the window uses. Started once; turning it off takes effect after a restart.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use mdnews_core::snapshot::EngineHandle;

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Starts web access when it is on and not running yet. `Some(line)` says what happened, for
/// the log; `None` when there was nothing to do.
pub fn start(handle: &EngineHandle, on: bool, bind: &str, key: &str) -> Option<String> {
    if !on || RUNNING.load(Relaxed) {
        return None;
    }
    let addr: std::net::SocketAddr = match bind.trim().parse() {
        Ok(a) => a,
        Err(_) => return Some(format!("Web access not started: \"{bind}\" is not an address:port.")),
    };
    let api_key = Some(key.to_string()).filter(|k| !k.is_empty());
    if api_key.is_none() && !addr.ip().is_loopback() {
        return Some(format!("Web access not started: {addr} needs a password (Setup, Miscellaneous #3)."));
    }
    let web_dir = mdnews_server::web_dir(None);
    let api = mdnews_server::Api { handle: handle.clone(), api_key, web_dir: web_dir.clone() };
    Some(match mdnews_server::spawn(addr, api) {
        Ok(()) => {
            RUNNING.store(true, Relaxed);
            let ui_note = if web_dir.is_some() { "" } else { " (no web UI files found; API only)" };
            format!("Web access on http://{addr}{ui_note}.")
        }
        Err(e) => format!("Web access not started: {e}"),
    })
}
