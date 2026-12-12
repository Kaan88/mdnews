//! One mdnews window per user: a second launch hands its NZB files to the window already open
//! and asks it to come forward, then exits. The toolkit's single-instance listener does the
//! hand-over; this keeps what the window needs from it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mdshared_app::single::{self, Listener};
use mdshared_ui::host::Proxy;

/// The name both launches give the hand-over, so another toolkit app never takes mdnews' files.
const APP: &str = "mdnews";

/// Hands `nzbs` to an mdnews window already running. True when one took them (also when there
/// were none: it was still asked to come forward), and this launch should exit.
pub fn forward(settings: &Path, nzbs: &[String]) -> bool {
    let paths: Vec<PathBuf> = nzbs.iter().map(|p| absolute(Path::new(p))).collect();
    single::forward(APP, settings, &paths)
}

fn absolute(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| std::env::current_dir().map(|d| d.join(p)).unwrap_or_else(|_| p.to_path_buf()))
}

/// The running window's end: launches that arrive, and the window's waker once it has one.
pub struct Handover {
    listener: Listener<PathBuf>,
    summoned: Arc<AtomicBool>,
    proxy: Arc<Mutex<Option<Proxy<()>>>>,
}

impl Handover {
    /// Starts listening for later launches; None when that cannot be set up (the window then
    /// works alone, as before).
    pub fn listen(settings: &Path) -> Option<Handover> {
        let summoned = Arc::new(AtomicBool::new(false));
        let proxy: Arc<Mutex<Option<Proxy<()>>>> = Arc::new(Mutex::new(None));
        let (flag, waker) = (summoned.clone(), proxy.clone());
        let listener = single::listen_waking_guarded(APP, settings, move || {
            flag.store(true, Ordering::SeqCst);
            if let Some(p) = waker.lock().ok().and_then(|g| g.clone()) {
                p.send(());
            }
        })?;
        Some(Handover { listener, summoned, proxy })
    }

    /// Wakes the window when a launch arrives from now on.
    pub fn attach(&self, proxy: Proxy<()>) {
        if let Ok(mut g) = self.proxy.lock() {
            *g = Some(proxy);
        }
    }

    /// What arrived since the last look: the files, and whether a launch asked the window to
    /// come forward.
    pub fn take(&self) -> (Vec<PathBuf>, bool) {
        let files: Vec<PathBuf> = self.listener.try_iter().collect();
        let summoned = self.summoned.swap(false, Ordering::SeqCst);
        (files, summoned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_launch_hands_its_files_to_the_first() {
        let dir = std::env::temp_dir().join(format!("mdnews-handover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("mdnews-settings.json");
        let nzb = dir.join("a.nzb");
        std::fs::write(&nzb, "<nzb/>").unwrap();
        assert!(!forward(&settings, &[]), "nobody listens yet");
        let first = Handover::listen(&settings).expect("listens");
        // The listener records its port on a thread of its own: a busy machine may need a moment.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !forward(&settings, &[nzb.to_string_lossy().into_owned()]) {
            assert!(std::time::Instant::now() < deadline, "the first window never took the files");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let (files, summoned) = loop {
            let (f, s) = first.take();
            if s || std::time::Instant::now() > deadline {
                break (f, s);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(summoned);
        assert_eq!(files, vec![std::fs::canonicalize(&nzb).unwrap()]);
        drop(first);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
