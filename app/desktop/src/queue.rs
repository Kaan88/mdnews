//! The text of every list in the window, from the engine's snapshot. Pure functions, so the
//! cells are tested without a window.

use mdnews_core::model::{format_eta, format_queue_bytes, format_size_short, format_speed, ItemStatus};
use mdnews_core::snapshot::{FileRow, LogLine, Par2Row, QueueRow, RssRow, Snapshot};
use mdnews_core::model::ThreadRow;

/// The download queue's columns, in the order of `QUEUE_COLUMN_NAMES` (their ids).
pub const QUEUE_COLUMNS: [(&str, f32, bool); 12] = [
    ("Subject", 420.0, false),
    ("Size", 80.0, true),
    ("Parts", 64.0, true),
    ("Age", 80.0, true),
    ("Group", 160.0, false),
    ("Poster", 140.0, false),
    ("Status", 170.0, false),
    ("Download folder", 200.0, false),
    ("Unrar", 60.0, false),
    ("Execute", 120.0, false),
    ("Delete archives", 100.0, false),
    ("Posted", 130.0, false),
];
/// The queue's Status column (its id).
pub const COL_STATUS: u32 = 6;
/// The columns shown at first; the rest are a right click on the header away.
pub const QUEUE_SHOWN: [u32; 6] = [0, 1, 2, 3, 4, 6];

/// The queue's rows that pass `filter` (subject or a file name), as indices into
/// `Snapshot::queue`, in the queue's own order.
pub fn filtered(queue: &[QueueRow], filter: &str) -> Vec<usize> {
    let f = filter.trim().to_lowercase();
    queue
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            f.is_empty()
                || c.subject.to_lowercase().contains(&f)
                || c.file_rows.iter().any(|x| x.name.to_lowercase().contains(&f))
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn status_text(c: &QueueRow) -> String {
    let st = c.status.unwrap_or(ItemStatus::Queued);
    match st {
        ItemStatus::Downloading | ItemStatus::Paused | ItemStatus::Queued if c.progress > 0.0 && c.progress < 1.0 => {
            format!("{} {:.0}%", st.label(), (c.progress * 100.0).floor())
        }
        _ => st.label().to_string(),
    }
}

fn age(days: f64) -> String {
    if days <= 0.0 { String::new() } else { format!("{days:.1} days") }
}

fn yes_no(v: bool) -> String {
    if v { "Yes" } else { "No" }.into()
}

/// The text of column `id` for a collection.
pub fn cell(c: &QueueRow, id: u32) -> String {
    match id {
        0 => c.subject.clone(),
        1 => format_size_short(c.total_bytes),
        2 => c.parts.to_string(),
        3 => age(c.age_days),
        4 => c.group.clone(),
        5 => c.poster.clone(),
        6 => status_text(c),
        7 => c.folder.clone(),
        8 => yes_no(c.unrar),
        9 => c.execute.clone(),
        10 => yes_no(c.delete_archives),
        11 => c.posted_on.clone(),
        _ => String::new(),
    }
}

/// How a row's progress bar looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bar {
    Normal,
    Paused,
    Error,
    Done,
}

pub fn bar(c: &QueueRow) -> (f32, Bar) {
    let kind = match c.status.unwrap_or(ItemStatus::Queued) {
        ItemStatus::Completed => Bar::Done,
        ItemStatus::Paused => Bar::Paused,
        ItemStatus::Error | ItemStatus::Incomplete => Bar::Error,
        _ => Bar::Normal,
    };
    (c.progress.clamp(0.0, 1.0), kind)
}

pub const FILE_COLUMNS: [(&str, f32, bool); 4] = [("File", 420.0, false), ("Size", 80.0, true), ("Parts", 64.0, true), ("Status", 140.0, false)];

pub fn file_status(f: &FileRow) -> String {
    if f.done || f.progress >= 1.0 {
        "Completed".into()
    } else if f.held {
        "Held (PAR2)".into()
    } else if f.progress > 0.0 {
        format!("{:.0}%", (f.progress * 100.0).floor())
    } else {
        "Queued".into()
    }
}

pub fn file_cell(f: &FileRow, id: u32) -> String {
    match id {
        0 => f.name.clone(),
        1 => format_size_short(f.bytes),
        2 => f.parts.to_string(),
        3 => file_status(f),
        _ => String::new(),
    }
}

pub const CONN_COLUMNS: [(&str, f32, bool); 5] =
    [("#", 40.0, true), ("Action", 110.0, false), ("Description", 300.0, false), ("Status", 140.0, false), ("Server", 160.0, false)];

pub fn conn_cell(t: &ThreadRow, id: u32) -> String {
    match id {
        0 => t.number.to_string(),
        1 => t.action.clone(),
        2 => t.description.clone(),
        3 => t.status.clone(),
        4 => t.server.clone(),
        _ => String::new(),
    }
}

pub const PAR2_COLUMNS: [(&str, f32, bool); 6] =
    [("Name", 360.0, false), ("Size", 90.0, true), ("Blocks", 70.0, true), ("Info", 220.0, false), ("Unrar", 60.0, false), ("Status", 170.0, false)];

pub fn par2_cell(r: &Par2Row, id: u32) -> String {
    match id {
        0 => r.name.clone(),
        1 => format!("{:.1} MB", r.size_mb),
        2 => r.blocks.to_string(),
        3 => r.info.clone(),
        4 => yes_no(r.unrar),
        5 => r.status.clone(),
        _ => String::new(),
    }
}

pub const LOG_COLUMNS: [(&str, f32, bool); 3] = [("Time", 90.0, false), ("Area", 90.0, false), ("Message", 700.0, false)];

pub fn log_cell(l: &LogLine, id: u32) -> String {
    match id {
        0 => l.time.clone(),
        1 => l.level.clone(),
        2 => l.message.clone(),
        _ => String::new(),
    }
}

pub const RSS_COLUMNS: [(&str, f32, bool); 3] = [("Name", 480.0, false), ("Date", 160.0, false), ("Description", 500.0, false)];

pub const HISTORY_COLUMNS: [(&str, f32, bool); 4] = [("Name", 400.0, false), ("Date", 150.0, false), ("Size", 100.0, true), ("Status", 120.0, false)];

pub fn history_cell(h: &mdnews_core::engine::HistoryItem, id: u32) -> String {
    match id {
        0 => h.name.clone(),
        1 => h.date.clone(),
        2 => h.size.clone(),
        3 if h.status.is_empty() => "Completed".to_string(),
        3 => h.status.clone(),
        _ => String::new(),
    }
}

pub fn rss_cell(r: &RssRow, id: u32) -> String {
    match id {
        0 => r.name.clone(),
        1 => r.date.clone(),
        2 => r.description.clone(),
        _ => String::new(),
    }
}

/// Whether a line of text passes the filter (case does not matter).
pub fn passes(filter: &str, texts: &[&str]) -> bool {
    let f = filter.trim().to_lowercase();
    f.is_empty() || texts.iter().any(|t| t.to_lowercase().contains(&f))
}

fn setting_u8(snap: &Snapshot, key: &str, default: u8) -> u8 {
    snap.settings.get(key).and_then(|v| v.as_u64()).map(|v| v as u8).unwrap_or(default)
}

/// The state of the connection, the way the command row's first badge says it.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Hold,
    Paused,
    Connected(usize),
    Offline,
}

pub fn state(snap: &Snapshot) -> State {
    if snap.scheduler_hold {
        State::Hold
    } else if snap.paused {
        State::Paused
    } else if snap.connected {
        State::Connected(snap.threads.iter().filter(|t| !t.server.is_empty()).count())
    } else {
        State::Offline
    }
}

pub fn state_text(s: &State) -> String {
    match s {
        State::Hold => "Scheduler hold".into(),
        State::Paused => "Paused".into(),
        State::Connected(n) => format!("Connected ({n})"),
        State::Offline => "Not connected".into(),
    }
}

pub fn speed_text(snap: &Snapshot) -> String {
    format_speed(snap.speed_bps, setting_u8(snap, "speed_bytes_mode", 3))
}

pub fn left_text(snap: &Snapshot) -> String {
    format!("{} left", format_queue_bytes(snap.queue_remaining_bytes.max(0.0), setting_u8(snap, "queue_bytes_mode", 1)))
}

pub fn eta_text(snap: &Snapshot) -> Option<String> {
    (snap.speed_bps > 0.0 && snap.queue_remaining_bytes > 0.0).then(|| format!("ETA {}", format_eta(snap.queue_remaining_bytes / snap.speed_bps)))
}

pub fn free_text(snap: &Snapshot) -> String {
    format!("{:.1} GB free", snap.free_gb)
}

pub fn limit_text(tag: Option<u8>) -> String {
    match tag {
        Some(t) => format!("Limit {}%", t as u32 * 10),
        None => "No limit".into(),
    }
}

/// The speed button's label: a custom limit in decimal MB/s wins over the percentage.
pub fn limit_label(tag: Option<u8>, custom_mbs: Option<f64>) -> String {
    match custom_mbs {
        Some(mbs) => format!("Limit {mbs:.2} MB/s"),
        None => limit_text(tag),
    }
}

/// A custom limit as typed: decimal MB/s, with a comma or a point.
pub fn parse_custom_speed(text: &str) -> Option<f64> {
    let mbs: f64 = text.trim().replace(',', ".").parse().ok()?;
    mdnews_core::model::valid_custom_speed(mbs).then_some(mbs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(subject: &str, files: &[&str]) -> QueueRow {
        QueueRow {
            subject: subject.into(),
            file_rows: files.iter().map(|n| FileRow { name: (*n).into(), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_filter_matches_a_subject_or_a_file_name_in_any_case() {
        let q = vec![row("Linux ISO", &["a.iso"]), row("Holiday", &["Clip.MKV"]), row("Docs", &[])];
        assert_eq!(filtered(&q, ""), vec![0, 1, 2]);
        assert_eq!(filtered(&q, "linux"), vec![0]);
        assert_eq!(filtered(&q, "mkv"), vec![1]);
        assert_eq!(filtered(&q, "  "), vec![0, 1, 2]);
    }

    #[test]
    fn a_half_done_collection_shows_its_percentage() {
        let mut c = row("x", &[]);
        c.status = Some(ItemStatus::Downloading);
        c.progress = 0.425;
        assert_eq!(status_text(&c), format!("{} 42%", ItemStatus::Downloading.label()));
        c.progress = 1.0;
        assert_eq!(status_text(&c), ItemStatus::Downloading.label());
    }

    #[test]
    fn a_file_says_held_before_its_progress() {
        let f = FileRow { held: true, progress: 0.3, ..Default::default() };
        assert_eq!(file_status(&f), "Held (PAR2)");
        let f = FileRow { done: true, ..Default::default() };
        assert_eq!(file_status(&f), "Completed");
    }

    #[test]
    fn the_limit_reads_in_tens_of_percent() {
        assert_eq!(limit_text(None), "No limit");
        assert_eq!(limit_text(Some(3)), "Limit 30%");
        assert_eq!(limit_label(Some(3), None), "Limit 30%");
        assert_eq!(limit_label(None, Some(12.5)), "Limit 12.50 MB/s");
        assert_eq!(parse_custom_speed(" 2,5 "), Some(2.5));
        assert_eq!(parse_custom_speed("0"), None);
        assert_eq!(parse_custom_speed("fast"), None);
    }
}
