//! The main window's model, layout and drawing. Nothing here needs the window host: `draw`
//! paints from the model into any `Painter`, so the screenshot tests render the same frames
//! the window shows. `app.rs` turns the host's events into calls on this model.

use std::time::Instant;

use mdnews_core::command::{Command, MoveDir};
use mdnews_core::model::{APP_NAME, VERSION};
use mdnews_core::snapshot::{QueueRow, Snapshot};
use mdshared_ui::chrome::{self, WinButton};
use mdshared_ui::controls::button::{self, Kind, Look};
use mdshared_ui::controls::display::{self, StatusBadge, StatusTone};
use mdshared_ui::controls::field::{self, FramedField};
use mdshared_ui::controls::{icon_button, menu_button};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::glyph;
use mdshared_ui::infobar::{self, InfoBar, Parts};
use mdshared_ui::menu::{Item, Look as MenuLook};
use mdshared_ui::menu_strip::{self, MenuStrip, TopMenu};
use mdshared_ui::overlay as sheet;
use mdshared_ui::pane;
use mdshared_ui::rows::{Nav, Rows};
use mdshared_ui::segments::{self as segments_underline, Segment, UnderlineState, UNDERLINE_H};
use mdshared_ui::select::Selection;
use mdshared_ui::slider;
use mdshared_ui::splitter::{self, Axis, Hold, Splitter};
use mdshared_ui::submenu::{Cascade, Node};
use mdshared_ui::table::{self, Align, Column, HeaderHit, Table};
use mdshared_ui::textfield::FieldInput;
use mdshared_ui::theme::Palette;

use crate::queue::{self, Bar, State};

/// Height of a list row.
pub const ROW_H: f32 = 28.0;
/// The command row under the title row.
pub const TOOLBAR_H: f32 = 48.0;
/// The filter field's width.
const FILTER_W: f32 = 240.0;
/// Left and right margin of the rows of controls.
const PAD: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Queue,
    Par2,
    Log,
    Rss,
}

pub const TABS: [Tab; 4] = [Tab::Queue, Tab::Par2, Tab::Log, Tab::Rss];

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Tab::Queue => "Queue",
            Tab::Par2 => "PAR2",
            Tab::Log => "Log",
            Tab::Rss => "RSS",
        }
    }
    pub fn index(self) -> usize {
        TABS.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// Every command of the window: menus, buttons, keys and the context menu all end here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    ImportNzb,
    OpenDownloadFolder,
    Exit,
    Connect,
    Pause,
    PauseFor,
    Speed(Option<u8>),
    SpeedCustom,
    SpeedMenu,
    Resume,
    Hold,
    ResumeAll,
    PauseAll,
    Top,
    Up,
    Down,
    Bottom,
    Rename,
    Password,
    Execute,
    UnrarToggle,
    Unpack,
    OpenFolder,
    Eta,
    Delete,
    Cleanup,
    SelectAll,
    Tab(Tab),
    LowerPane,
    Columns,
    Filter,
    Scheduler,
    RssRefresh,
    RssTimer,
    Par2Start,
    Home,
    About,
    /// A row that only opens a submenu; never chosen.
    Submenu,
    /// What the dialogs, the setup and the updater bring in the next steps of the port.
    Setup,
    Statistics,
    RetryHistory,
    Notes,
    RssFeeds,
    ExportNzb,
    ShutdownWhenDone,
    ChangeFolder,
    ChangeUnrarFolder,
    CheckUpdates,
}

/// The lists of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListId {
    Queue,
    Files,
    Conns,
    Par2,
    Log,
    Rss,
    History,
}

impl ListId {
    pub const ALL: [ListId; 7] =
        [ListId::Queue, ListId::Files, ListId::Conns, ListId::Par2, ListId::Log, ListId::Rss, ListId::History];

    /// The list's name in the `table_layouts` setting.
    pub fn key(self) -> &'static str {
        match self {
            ListId::Queue => "queue",
            ListId::Files => "files",
            ListId::Conns => "connections",
            ListId::Par2 => "par2",
            ListId::Log => "log",
            ListId::Rss => "rss",
            ListId::History => "history",
        }
    }
}

/// One list: its columns, its scroll, its selection, and where it was last drawn.
pub struct List {
    pub table: Table,
    pub scroll: f32,
    pub sel: Selection,
    pub header: Rect,
    pub body: Rect,
    pub count: usize,
}

impl List {
    /// `flex` is the column that takes the room the others leave.
    fn new(cols: &[(&str, f32, bool)], flex: usize, shown: Option<&[u32]>) -> List {
        let columns = cols
            .iter()
            .enumerate()
            .map(|(i, (title, w, right))| {
                let mut c = Column::new(i as u32, *title, *w).min(40.0);
                if *right {
                    c = c.align(Align::Right);
                }
                if i == flex {
                    c = c.flex(1.0).min(160.0);
                }
                c
            })
            .collect();
        let mut table = Table::new(columns).with_pinned(&[0]);
        if let Some(shown) = shown {
            for k in 0..cols.len() {
                table.set_shown(k, shown.contains(&(k as u32)));
            }
        }
        List { table, scroll: 0.0, sel: Selection::default(), header: Rect::default(), body: Rect::default(), count: 0 }
    }

    pub fn rows(&self) -> Rows {
        let mut r = Rows::new(ROW_H, self.body.h.max(0.0), self.count);
        r.scroll = r.clamp_scroll(self.scroll);
        r
    }

    /// Moves the keyboard's row and scrolls it into view.
    pub fn nav(&mut self, nav: Nav, extend: bool) -> bool {
        let rows = self.rows();
        let before = (self.sel.cursor(), self.scroll);
        if let Some(i) = self.sel.nav(&rows, nav, extend) {
            let mut rows = rows;
            rows.scroll = self.scroll;
            self.scroll = rows.reveal(i);
        }
        before != (self.sel.cursor(), self.scroll)
    }

    pub fn wheel(&mut self, dy: f32) -> bool {
        let rows = self.rows();
        let next = rows.clamp_scroll(self.scroll - dy);
        let changed = next != self.scroll;
        self.scroll = next;
        changed
    }
}

/// The buttons of the command row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Connect,
    Pause,
    PauseFor,
    Import,
    Folder,
    Cleanup,
    Scheduler,
    Setup,
    // The tab row's buttons, for the list on show.
    Resume,
    Hold,
    Up,
    Down,
    Delete,
    RssRefresh,
    Par2Start,
}

impl Tool {
    pub fn glyph(self, paused: bool) -> &'static str {
        match self {
            Tool::Connect => glyph::LINK,
            Tool::Pause if paused => glyph::PLAY,
            Tool::Pause => glyph::PAUSE,
            Tool::PauseFor => glyph::CLOCK,
            Tool::Import => glyph::PLUS,
            Tool::Folder => glyph::FOLDER_OPEN,
            Tool::Cleanup => glyph::CLOSE_ALL,
            Tool::Scheduler => glyph::RECENT,
            Tool::Setup => glyph::GEAR,
            Tool::Resume => glyph::PLAY,
            Tool::Hold => glyph::PAUSE,
            Tool::Up => glyph::UP,
            Tool::Down => glyph::DOWN,
            Tool::Delete => glyph::DELETE,
            Tool::RssRefresh => glyph::RELOAD,
            Tool::Par2Start => glyph::PLAY,
        }
    }

    /// The tooltip and the name a screen reader reads.
    #[allow(dead_code)] // Tooltips and screen reader names come in the accessibility step.
    pub fn name(self, paused: bool) -> &'static str {
        match self {
            Tool::Connect => "Connect to the Usenet servers",
            Tool::Pause if paused => "Resume downloading (F1)",
            Tool::Pause => "Pause downloading (F1)",
            Tool::PauseFor => "Pause for a number of minutes",
            Tool::Import => "Import NZB files (Ctrl+O)",
            Tool::Folder => "Open the download folder",
            Tool::Cleanup => "Remove finished collections",
            Tool::Scheduler => "Use the scheduler",
            Tool::Setup => "Setup (Ctrl+S)",
            Tool::Resume => "Resume the selected collections (Ctrl+D)",
            Tool::Hold => "Pause the selected collections (Ctrl+P)",
            Tool::Up => "Move up (Ctrl+Up)",
            Tool::Down => "Move down (Ctrl+Down)",
            Tool::Delete => "Delete from the queue (Del)",
            Tool::RssRefresh => "Refresh the RSS feeds",
            Tool::Par2Start => "Start the selected PAR2 set",
        }
    }

    pub fn cmd(self) -> Cmd {
        match self {
            Tool::Connect => Cmd::Connect,
            Tool::Pause => Cmd::Pause,
            Tool::PauseFor => Cmd::PauseFor,
            Tool::Import => Cmd::ImportNzb,
            Tool::Folder => Cmd::OpenDownloadFolder,
            Tool::Cleanup => Cmd::Cleanup,
            Tool::Scheduler => Cmd::Scheduler,
            Tool::Setup => Cmd::Setup,
            Tool::Resume => Cmd::Resume,
            Tool::Hold => Cmd::Hold,
            Tool::Up => Cmd::Up,
            Tool::Down => Cmd::Down,
            Tool::Delete => Cmd::Delete,
            Tool::RssRefresh => Cmd::RssRefresh,
            Tool::Par2Start => Cmd::Par2Start,
        }
    }
}

const MAIN_TOOLS: [Option<Tool>; 10] = [
    Some(Tool::Connect),
    Some(Tool::Pause),
    Some(Tool::PauseFor),
    None,
    Some(Tool::Import),
    Some(Tool::Folder),
    None,
    Some(Tool::Cleanup),
    Some(Tool::Scheduler),
    None,
];

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hot {
    Title,
    Caption(WinButton),
    Tool(Tool),
    Speed,
    Tab(usize),
    Lower(usize),
    Header(ListId, HeaderHit),
    Row(ListId, usize),
    Split,
    Filter,
    DialogButton(usize),
    StatsTab(usize),
    StatsClose,
    StatsRetry,
    StatsSearch,
    EditorButton(usize),
    UpdateBar(infobar::Hit),
}

/// What the window needs from the host to draw, so that drawing needs no host.
#[derive(Clone, Copy, Debug)]
pub struct Env {
    pub w: f32,
    pub h: f32,
    pub focused: bool,
    pub maximized: bool,
    pub high_contrast: bool,
    pub caret_on: bool,
}

/// What a dialog's OK does.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Delete(Vec<u64>),
    Rename(u64),
    Password(u64),
    /// The engine asked for an archive password while unpacking: Cancel gives up the unpack.
    AskedPassword(u64),
    Execute(u64),
    PauseFor,
    SpeedCustom,
    Info,
}

/// A small dialog over the window: a question, or a line to type, with its buttons.
pub struct Dialog {
    pub title: String,
    pub text: String,
    pub field: Option<FramedField>,
    pub input: FieldInput,
    /// The buttons, the first the default (Enter).
    pub buttons: Vec<(String, Kind)>,
    pub pending: Pending,
    pub card: Rect,
    pub field_rect: Rect,
    pub button_rects: Vec<Rect>,
}

impl Dialog {
    pub fn confirm(title: &str, text: String, ok: &str, kind: Kind, pending: Pending) -> Dialog {
        Dialog {
            title: title.into(),
            text,
            field: None,
            input: FieldInput::new(),
            buttons: vec![(ok.into(), kind), ("Cancel".into(), Kind::Secondary)],
            pending,
            card: Rect::default(),
            field_rect: Rect::default(),
            button_rects: vec![],
        }
    }

    pub fn prompt(title: &str, text: String, value: &str, placeholder: &str, pending: Pending) -> Dialog {
        let mut f = FramedField::new().with_placeholder(placeholder);
        f.field_mut().set_text(value);
        let mut d = Dialog::confirm(title, text, "OK", Kind::Primary, pending);
        d.field = Some(f);
        d
    }

    /// A password prompt whose field shows dots.
    pub fn password(subject: &str, pending: Pending) -> Dialog {
        let mut d = Dialog::prompt("Archive password", format!("Password for the archives of {subject}"), "", "Password", pending);
        if let Some(f) = &mut d.field {
            f.field_mut().set_secret(true);
        }
        d
    }

    pub fn info(title: &str, text: String) -> Dialog {
        let mut d = Dialog::confirm(title, text, "OK", Kind::Primary, Pending::Info);
        d.buttons.truncate(1);
        d
    }

    pub fn value(&self) -> String {
        self.field.as_ref().map(|f| f.text().to_string()).unwrap_or_default()
    }
}

/// The window's whole model.
pub struct Ui {
    pub pal: Palette,
    pub snap: Snapshot,
    pub tab: Tab,
    /// 0: the selected collection's files, 1: the connections.
    pub lower: usize,
    pub lower_shown: bool,
    pub queue: List,
    pub files: List,
    pub conns: List,
    pub par2: List,
    pub log: List,
    pub rss: List,
    pub history: List,
    /// The snapshot's queue rows the queue list shows, in its order.
    pub queue_rows: Vec<usize>,
    pub log_rows: Vec<usize>,
    pub rss_rows: Vec<usize>,
    pub history_rows: Vec<usize>,
    pub filter: FramedField,
    pub filter_input: FieldInput,
    pub filter_focused: bool,
    pub split: Splitter,
    pub strip: MenuStrip<Cmd>,
    pub menu: Option<Cascade<Cmd>>,
    pub dialog: Option<Dialog>,
    /// Setup, while it is open.
    pub setup: Option<crate::setup::Setup>,
    /// Statistics, while it is open.
    pub stats: Option<crate::stats::StatsView>,
    /// Notes or RSS feeds, while open.
    pub editor: Option<crate::editor::Editor>,
    /// Shut down when done, while open.
    pub power: Option<crate::power::Power>,
    /// Whether the window will shut down when the queue is done.
    pub shutdown_armed: bool,
    pub hot: Option<Hot>,
    pub pressed: Option<Hot>,
    /// A short line the window shows for a few seconds (bottom right).
    pub note: Option<(String, Instant)>,
    /// The update bar over the lists, and where its buttons were drawn.
    pub update_bar: Option<InfoBar>,
    pub update_parts: Parts,
    update_rect: Rect,
    // Where things were last drawn: events hit-test against these.
    pub tools: Vec<(Rect, Tool)>,
    pub speed_rect: Rect,
    pub tab_rects: Vec<Rect>,
    pub lower_rects: Vec<Rect>,
    pub filter_rect: Rect,
    pub split_area: Rect,
}

impl Ui {
    pub fn new(pal: Palette, snap: Snapshot) -> Ui {
        let mut ui = Ui {
            pal,
            snap: Snapshot::default(),
            tab: Tab::Queue,
            lower: 0,
            lower_shown: true,
            queue: List::new(&queue::QUEUE_COLUMNS, 0, Some(&queue::QUEUE_SHOWN)),
            files: List::new(&queue::FILE_COLUMNS, 0, None),
            conns: List::new(&queue::CONN_COLUMNS, 2, None),
            par2: List::new(&queue::PAR2_COLUMNS, 0, None),
            log: List::new(&queue::LOG_COLUMNS, 2, None),
            rss: List::new(&queue::RSS_COLUMNS, 2, None),
            history: List::new(&queue::HISTORY_COLUMNS, 0, None),
            queue_rows: vec![],
            log_rows: vec![],
            rss_rows: vec![],
            history_rows: vec![],
            filter: FramedField::new().with_icon(glyph::SEARCH).with_placeholder("Filter"),
            filter_input: FieldInput::new(),
            filter_focused: false,
            split: Splitter::new(Hold::B(220.0)).min(120.0, 90.0),
            strip: MenuStrip::new(vec![]),
            menu: None,
            dialog: None,
            setup: None,
            stats: None,
            editor: None,
            power: None,
            shutdown_armed: false,
            hot: None,
            pressed: None,
            note: None,
            update_bar: None,
            update_parts: Parts::default(),
            update_rect: Rect::default(),
            tools: vec![],
            speed_rect: Rect::default(),
            tab_rects: vec![],
            lower_rects: vec![],
            filter_rect: Rect::default(),
            split_area: Rect::default(),
        };
        ui.set_snapshot(snap);
        ui.strip = ui.menus();
        ui
    }

    /// Takes a new snapshot: the rows are rebuilt, the selection kept on the same collections.
    pub fn set_snapshot(&mut self, snap: Snapshot) {
        let ids: Vec<u64> = self.queue.sel.iter().filter_map(|i| self.queue_id(i)).collect();
        let cursor = self.queue.sel.cursor().and_then(|i| self.queue_id(i));
        self.snap = snap;
        self.rebuild();
        let rows: Vec<u64> = self.queue_rows.iter().map(|&i| self.snap.queue[i].id).collect();
        self.queue.sel.reset();
        for id in &ids {
            if let Some(i) = rows.iter().position(|r| r == id) {
                self.queue.sel.toggle(i);
            }
        }
        if let Some(i) = cursor.and_then(|id| rows.iter().position(|r| *r == id)) {
            self.queue.sel.set_cursor(i);
        }
    }

    /// Makes the bar's menus again from the state (ticks, greyed rows), unless one is open.
    fn refresh_menus(&mut self) {
        if self.strip.open().is_some() {
            return;
        }
        let menus = self.menus();
        for k in 0..menus.len() {
            if let Some(m) = menus.menu(k) {
                self.strip.set_menu(k, m.clone());
            }
        }
    }

    /// The lists' rows from the snapshot and the filter.
    pub fn rebuild(&mut self) {
        let f = self.filter.text().to_string();
        let mut rows = queue::filtered(&self.snap.queue, &f);
        if let Some(sort) = self.queue.table.sort() {
            let q = &self.snap.queue;
            rows.sort_by(|&a, &b| {
                let (a, b) = (&q[a], &q[b]);
                let o = match sort.column {
                    1 => a.total_bytes.cmp(&b.total_bytes),
                    2 => a.parts.cmp(&b.parts),
                    3 => a.age_days.total_cmp(&b.age_days),
                    6 => a.progress.total_cmp(&b.progress),
                    c => queue::cell(a, c).to_lowercase().cmp(&queue::cell(b, c).to_lowercase()),
                };
                if sort.descending { o.reverse() } else { o }
            });
        }
        self.queue_rows = rows;
        self.queue.count = self.queue_rows.len();
        self.queue.sel.truncate(self.queue.count);
        self.log_rows = (0..self.snap.log_tail.len())
            .rev()
            .filter(|&i| {
                let l = &self.snap.log_tail[i];
                queue::passes(&f, &[&l.level, &l.message])
            })
            .collect();
        self.log.count = self.log_rows.len();
        self.rss_rows =
            (0..self.snap.rss.len()).filter(|&i| queue::passes(&f, &[&self.snap.rss[i].name, &self.snap.rss[i].description])).collect();
        self.rss.count = self.rss_rows.len();
        self.history_rows = self.history_matches();
        self.history.count = self.history_rows.len();
        self.par2.count = self.snap.par2.len();
        self.conns.count = self.snap.threads.len();
        self.files.count = self.current().map(|c| c.file_rows.len()).unwrap_or(0);
        for l in [&mut self.log, &mut self.rss, &mut self.history, &mut self.par2, &mut self.conns, &mut self.files] {
            l.sel.truncate(l.count);
        }
    }

    fn queue_id(&self, row: usize) -> Option<u64> {
        self.queue_rows.get(row).and_then(|&i| self.snap.queue.get(i)).map(|c| c.id)
    }

    /// The collection the lower pane shows: the keyboard's row, or the first selected.
    pub fn current(&self) -> Option<&QueueRow> {
        let row = self.queue.sel.cursor().filter(|&i| self.queue.sel.contains(i)).or(self.queue.sel.first())?;
        self.queue_rows.get(row).and_then(|&i| self.snap.queue.get(i))
    }

    /// The selected collections, in the queue's order.
    pub fn selected(&self) -> Vec<&QueueRow> {
        let mut rows: Vec<usize> = self.queue.sel.iter().filter_map(|r| self.queue_rows.get(r).copied()).collect();
        rows.sort();
        rows.into_iter().filter_map(|i| self.snap.queue.get(i)).collect()
    }

    fn setting_bool(&self, key: &str) -> bool {
        self.snap.settings.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// Each list's columns as the toolkit writes them, under the names `table_layouts` keeps.
    pub fn table_layouts(&self) -> std::collections::BTreeMap<String, String> {
        ListId::ALL.iter().map(|&id| (id.key().to_string(), self.list(id).table.to_setting())).collect()
    }

    /// Puts back the columns and the lower pane's height that the settings remember.
    pub fn apply_layout(&mut self, settings: &serde_json::Value) {
        if let Some(map) = settings.get("table_layouts").and_then(|v| v.as_object()) {
            for &id in ListId::ALL.iter() {
                if let Some(v) = map.get(id.key()).and_then(|v| v.as_str()) {
                    self.list_mut(id).table.apply_setting(v);
                }
            }
        }
        if let Some(h) = settings.get("thread_list_height").and_then(|v| v.as_f64()) {
            if h > 0.0 {
                self.split = Splitter::new(Hold::B(h as f32)).min(120.0, 90.0);
            }
        }
        self.lower_shown = settings.get("thread_list_visible").and_then(|v| v.as_bool()).unwrap_or(true);
    }

    /// The lower pane's height while it is held at a fixed size.
    pub fn lower_height(&self) -> Option<f32> {
        match self.split.hold() {
            Hold::B(h) => Some(h),
            _ => None,
        }
    }

    pub fn list(&self, id: ListId) -> &List {
        match id {
            ListId::Queue => &self.queue,
            ListId::Files => &self.files,
            ListId::Conns => &self.conns,
            ListId::Par2 => &self.par2,
            ListId::Log => &self.log,
            ListId::Rss => &self.rss,
            ListId::History => &self.history,
        }
    }

    pub fn list_mut(&mut self, id: ListId) -> &mut List {
        match id {
            ListId::Queue => &mut self.queue,
            ListId::Files => &mut self.files,
            ListId::Conns => &mut self.conns,
            ListId::Par2 => &mut self.par2,
            ListId::Log => &mut self.log,
            ListId::Rss => &mut self.rss,
            ListId::History => &mut self.history,
        }
    }

    /// The lists on show, the main one first.
    pub fn shown_lists(&self) -> Vec<ListId> {
        match self.tab {
            Tab::Queue if self.lower_shown => vec![ListId::Queue, if self.lower == 0 { ListId::Files } else { ListId::Conns }],
            Tab::Queue => vec![ListId::Queue],
            Tab::Par2 => vec![ListId::Par2],
            Tab::Log => vec![ListId::Log],
            Tab::Rss => vec![ListId::Rss],
        }
    }

    /// The menu bar, with its ticks as the engine stands now.
    pub fn menus(&self) -> MenuStrip<Cmd> {
        let s = &self.snap;
        let any = !self.queue.sel.is_empty();
        let one = self.queue.sel.len() == 1;
        let it = |c: Cmd, l: &str| Item::new(c, l);
        let file = TopMenu::new(
            "&File",
            vec![
                Node::new(it(Cmd::ImportNzb, "&Import NZB files...").hint("Ctrl+O")),
                Node::new(it(Cmd::OpenDownloadFolder, "Open &download folder")),
                Node::new(it(Cmd::Exit, "E&xit").hint("Alt+F4").sep()),
            ],
        );
        let custom = s.custom_speed_limit_mbs.is_some();
        let mut speed: Vec<_> = (0..10u8)
            .map(|t| {
                let tag = (t > 0).then_some(t);
                Node::new(it(Cmd::Speed(tag), &queue::limit_text(tag)).checked(!custom && s.speed_limit_tag == tag))
            })
            .collect();
        speed.push(Node::new(it(Cmd::SpeedCustom, "&Custom MB/s...").checked(custom).sep()));
        let queue_menu = TopMenu::new(
            "&Queue",
            vec![
                Node::new(it(Cmd::Connect, "&Connected").checked(s.connected)),
                Node::new(it(Cmd::Pause, "&Pause downloading").hint("F1").checked(s.paused)),
                Node::new(it(Cmd::PauseFor, "Pause &for...")),
                Node::submenu(it(Cmd::Submenu, "Speed &limit"), speed),
                Node::new(it(Cmd::Resume, "&Resume selected").hint("Ctrl+D").enabled(any).sep()),
                Node::new(it(Cmd::Hold, "P&ause selected").hint("Ctrl+P").enabled(any)),
                Node::new(it(Cmd::ResumeAll, "Resume a&ll")),
                Node::new(it(Cmd::PauseAll, "Pause all")),
                Node::new(it(Cmd::Top, "Move to &top").enabled(any).sep()),
                Node::new(it(Cmd::Up, "Move &up").hint("Ctrl+Up").enabled(any)),
                Node::new(it(Cmd::Down, "Move do&wn").hint("Ctrl+Down").enabled(any)),
                Node::new(it(Cmd::Bottom, "Move to &bottom").enabled(any)),
                Node::new(it(Cmd::Rename, "Re&name...").enabled(one).sep()),
                Node::new(it(Cmd::Password, "Archive pass&word...").enabled(one)),
                Node::new(it(Cmd::ExportNzb, "&Export NZB...").hint("Ctrl+E").enabled(one)),
                Node::new(it(Cmd::Unpack, "Unpac&k now").enabled(any)),
                Node::new(it(Cmd::Delete, "&Delete").hint("Del").enabled(any).sep()),
                Node::new(it(Cmd::Cleanup, "&Clean up finished")),
            ],
        );
        let view = TopMenu::new(
            "&View",
            vec![
                Node::new(it(Cmd::Tab(Tab::Queue), "Download &queue").checked(self.tab == Tab::Queue)),
                Node::new(it(Cmd::Tab(Tab::Par2), "&PAR2").checked(self.tab == Tab::Par2)),
                Node::new(it(Cmd::Tab(Tab::Log), "&Log").checked(self.tab == Tab::Log)),
                Node::new(it(Cmd::Tab(Tab::Rss), "&RSS").checked(self.tab == Tab::Rss)),
                Node::new(it(Cmd::LowerPane, "Files and &connections pane").hint("F9").checked(self.lower_shown).sep()),
                Node::new(it(Cmd::Columns, "Colu&mns...")),
                Node::new(it(Cmd::Statistics, "&Statistics...").sep()),
                Node::new(it(Cmd::Notes, "&Notes...")),
            ],
        );
        let tools = TopMenu::new(
            "&Tools",
            vec![
                Node::new(it(Cmd::Setup, "&Setup...").hint("Ctrl+S")),
                Node::new(it(Cmd::RssFeeds, "&RSS feeds...")),
                Node::new(it(Cmd::RssTimer, "Refresh RSS on a &timer").checked(s.rss_timer)),
                Node::new(it(Cmd::Scheduler, "Use the s&cheduler").checked(self.setting_bool("scheduler_enabled")).sep()),
                Node::new(it(Cmd::ShutdownWhenDone, "Shut &down when done...").checked(self.shutdown_armed)),
            ],
        );
        let help = TopMenu::new(
            "&Help",
            vec![
                Node::new(it(Cmd::Home, "&Home page")),
                Node::new(it(Cmd::CheckUpdates, "Check for &updates...")),
                Node::new(it(Cmd::About, &format!("&About {APP_NAME}")).sep()),
            ],
        );
        MenuStrip::new(vec![file, queue_menu, view, tools, help]).with_menu_look(MenuLook::ROUNDED)
    }

    /// The queue's context menu, for the selection.
    pub fn queue_menu(&self, x: f32, y: f32) -> Cascade<Cmd> {
        let sel = self.selected();
        let one = sel.len() == 1;
        let paused = sel.iter().all(|c| c.status == Some(mdnews_core::model::ItemStatus::Paused));
        let unrar = sel.first().is_some_and(|c| c.unrar);
        let it = |c: Cmd, l: &str| Item::new(c, l);
        let nodes = vec![
            Node::new(it(Cmd::Resume, "&Resume").hint("Ctrl+D").enabled(paused)),
            Node::new(it(Cmd::Hold, "&Pause").hint("Ctrl+P").enabled(!paused)),
            Node::new(it(Cmd::Top, "Move to &top").sep()),
            Node::new(it(Cmd::Up, "Move &up").hint("Ctrl+Up")),
            Node::new(it(Cmd::Down, "Move do&wn").hint("Ctrl+Down")),
            Node::new(it(Cmd::Bottom, "Move to &bottom")),
            Node::new(it(Cmd::UnrarToggle, "Unpack after &download").checked(unrar).sep()),
            Node::new(it(Cmd::Unpack, "Unpac&k now")),
            Node::new(it(Cmd::ChangeFolder, "Change download &folder...").enabled(one)),
            Node::new(it(Cmd::ChangeUnrarFolder, "Change unrar f&older...").enabled(one)),
            Node::new(it(Cmd::Password, "Archive pass&word...").enabled(one)),
            Node::new(it(Cmd::Execute, "E&xecute command...").enabled(one)),
            Node::new(it(Cmd::Rename, "Re&name...").enabled(one)),
            Node::new(it(Cmd::ExportNzb, "&Export NZB...").hint("Ctrl+E").enabled(one)),
            Node::new(it(Cmd::OpenFolder, "Open download f&older").enabled(one)),
            Node::new(it(Cmd::Eta, "Estimated time &left").enabled(one)),
            Node::new(it(Cmd::ResumeAll, "Resume a&ll").sep()),
            Node::new(it(Cmd::PauseAll, "Pause all")),
            Node::new(it(Cmd::Columns, "Colu&mns...")),
            Node::new(it(Cmd::Delete, "&Delete").hint("Del").sep()),
        ];
        Cascade::at(nodes, x, y).with_look(MenuLook::ROUNDED).access_keys(true)
    }

    /// The speed limit's menu, under its button.
    pub fn speed_menu(&self) -> Cascade<Cmd> {
        let custom = self.snap.custom_speed_limit_mbs.is_some();
        let mut nodes: Vec<_> = (0..10u8)
            .map(|t| {
                let tag = (t > 0).then_some(t);
                Node::new(Item::new(Cmd::Speed(tag), queue::limit_text(tag)).checked(!custom && self.snap.speed_limit_tag == tag))
            })
            .collect();
        nodes.push(Node::new(Item::new(Cmd::SpeedCustom, "Custom MB/s...").checked(custom).sep()));
        let r = self.speed_rect;
        Cascade::at(nodes, r.x, r.bottom() + 2.0).with_look(MenuLook::ROUNDED).access_keys(false)
    }

    /// The columns' menu of a list's header.
    pub fn columns_menu(&self, id: ListId, x: f32, y: f32) -> Cascade<ColumnCmd> {
        let items = self.list(id).table.column_menu("Reset columns", |c| ColumnCmd(id, c));
        Cascade::at(items.into_iter().map(Node::new).collect(), x, y).with_look(MenuLook::ROUNDED)
    }

    /// The engine commands for `cmd` on the selection; the window's own work (dialogs,
    /// pickers) is `app.rs`'s.
    pub fn engine_commands(&self, cmd: Cmd) -> Vec<Command> {
        let sel = self.selected();
        let ids = || sel.iter().map(|c| c.id);
        match cmd {
            Cmd::Connect if self.snap.connected => vec![Command::Disconnect],
            Cmd::Connect => vec![Command::Connect],
            Cmd::Pause => vec![Command::TogglePause],
            Cmd::Speed(tag) => vec![Command::SetSpeedLimit(tag)],
            Cmd::Resume => ids().map(|id| Command::Pause(id, false)).collect(),
            Cmd::Hold => ids().map(|id| Command::Pause(id, true)).collect(),
            Cmd::ResumeAll => vec![Command::PauseAll(false)],
            Cmd::PauseAll => vec![Command::PauseAll(true)],
            // Moving several keeps their order: the last first to the top, the first first down.
            Cmd::Top => ids().rev().map(|id| Command::Move(id, MoveDir::Top)).collect(),
            Cmd::Up => ids().map(|id| Command::Move(id, MoveDir::Up)).collect(),
            Cmd::Down => ids().rev().map(|id| Command::Move(id, MoveDir::Down)).collect(),
            Cmd::Bottom => ids().map(|id| Command::Move(id, MoveDir::Bottom)).collect(),
            Cmd::Unpack => ids().map(Command::Unpack).collect(),
            Cmd::UnrarToggle => {
                let on = !sel.first().is_some_and(|c| c.unrar);
                ids().map(|id| Command::SetUnrar(id, on)).collect()
            }
            Cmd::Cleanup => vec![Command::Cleanup],
            Cmd::Scheduler => {
                vec![Command::MergeSettings(serde_json::json!({ "scheduler_enabled": !self.setting_bool("scheduler_enabled") }))]
            }
            Cmd::RssRefresh => vec![Command::RefreshRss],
            Cmd::RssTimer => vec![Command::SetRssTimer(!self.snap.rss_timer)],
            Cmd::Par2Start => self.par2.sel.cursor().map(Command::StartPar2Set).into_iter().collect(),
            _ => vec![],
        }
    }

    /// The dialog `cmd` opens, if it opens one.
    /// Whether something sits over the window and takes its keys: a dialog, Setup, a sheet.
    pub fn sheet_open(&self) -> bool {
        self.dialog.is_some() || self.setup.is_some() || self.stats.is_some() || self.editor.is_some() || self.power.is_some()
    }

    pub fn dialog_for(&self, cmd: Cmd) -> Option<Dialog> {
        let sel = self.selected();
        let first = sel.first();
        Some(match cmd {
            Cmd::Delete => {
                if sel.is_empty() {
                    return None;
                }
                let text = match sel.as_slice() {
                    [c] => format!("Remove {} from the queue?", c.subject),
                    _ => format!("Remove {} collections from the queue?", sel.len()),
                };
                Dialog::confirm("Delete", text, "Delete", Kind::Destructive, Pending::Delete(sel.iter().map(|c| c.id).collect()))
            }
            Cmd::Rename => {
                let c = first?;
                Dialog::prompt("Rename", format!("New name for {}", c.subject), &c.subject, "Name", Pending::Rename(c.id))
            }
            Cmd::Password => {
                let c = first?;
                Dialog::password(&c.subject, Pending::Password(c.id))
            }
            Cmd::Execute => {
                let c = first?;
                Dialog::prompt("Execute command", "A command to run when the collection is done".into(), &c.execute, "Command", Pending::Execute(c.id))
            }
            Cmd::PauseFor => Dialog::prompt("Pause for", "Pause downloading for how many minutes?".into(), "15", "Minutes", Pending::PauseFor),
            Cmd::SpeedCustom => {
                let now = format!("{:.2}", self.snap.custom_speed_limit_mbs.unwrap_or(15.0));
                Dialog::prompt("Speed limit", "Limit downloading to how many MB/s?".into(), &now, "MB/s", Pending::SpeedCustom)
            }
            Cmd::Eta => {
                let c = first?;
                let eta = if self.snap.speed_bps > 0.0 {
                    mdnews_core::model::format_eta(c.remaining_bytes / self.snap.speed_bps)
                } else {
                    "Unknown".into()
                };
                Dialog::info("Estimated time left", format!("{}: {eta}", c.subject))
            }
            Cmd::About => Dialog::info(
                &format!("About {APP_NAME}"),
                format!("{APP_NAME} {VERSION}\nA Usenet downloader, drawn with the MD shared toolkit."),
            ),
            _ => return None,
        })
    }

    /// The engine commands for a dialog's Cancel (or Escape, or closing it).
    pub fn dialog_cancel_commands(pending: &Pending) -> Vec<Command> {
        match pending {
            Pending::AskedPassword(id) => vec![Command::CancelPassword(*id)],
            _ => vec![],
        }
    }

    /// The engine command for a dialog's OK, from what was typed.
    pub fn dialog_commands(pending: &Pending, value: &str) -> Vec<Command> {
        match pending {
            Pending::Delete(ids) => ids.iter().map(|id| Command::Delete(*id)).collect(),
            Pending::Rename(id) if !value.trim().is_empty() => vec![Command::Rename(*id, value.trim().to_string())],
            Pending::Password(id) | Pending::AskedPassword(id) if !value.is_empty() => vec![Command::SubmitPassword(*id, value.to_string())],
            Pending::AskedPassword(id) => vec![Command::CancelPassword(*id)],
            Pending::Execute(id) => vec![Command::SetExecute(*id, value.trim().to_string())],
            Pending::PauseFor => value.trim().parse::<u32>().ok().filter(|m| *m > 0).map(Command::PauseFor).into_iter().collect(),
            Pending::SpeedCustom => queue::parse_custom_speed(value).map(Command::SetCustomSpeedLimit).into_iter().collect(),
            _ => vec![],
        }
    }

    // ---------------------------------------------------------------- layout and drawing

    pub fn caption(w: f32, b: WinButton) -> Rect {
        let n = match b {
            WinButton::Close => 0,
            WinButton::Max => 1,
            WinButton::Min => 2,
        };
        chrome::win_button_rect(w, n)
    }

    /// The area below the tab row.
    pub fn content(env: &Env) -> Rect {
        let y = chrome::TITLE_H + TOOLBAR_H + UNDERLINE_H;
        Rect::new(0.0, y, env.w, (env.h - y).max(0.0))
    }

    /// Paints the whole window from the model.
    pub fn draw(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let window = Rect::new(0.0, 0.0, env.w, env.h);
        p.fill(window, pal.page);
        self.draw_title(p, env);
        self.draw_toolbar(p, env);
        self.draw_tabs(p, env);
        self.draw_content(p, env);
        if let Some((text, _)) = &self.note {
            let w = p.measure(Face::Ui, 12.5, text) + 24.0;
            let r = Rect::new(env.w - w - PAD, env.h - 36.0, w, 26.0);
            p.shadow(r, 6.0, pal.dark);
            p.frame(r, 6.0, pal.popup, pal.popup_line);
            p.text(Face::Ui, 12.5, r.x + 12.0, r.cy(), text, pal.text, w);
        }
        if self.stats.is_some() {
            self.draw_stats(p, env);
        }
        if self.editor.is_some() {
            self.draw_editor(p, env);
        }
        if let Some(w) = &mut self.power {
            w.form.set_high_contrast(env.high_contrast);
            w.form.draw(p, &pal, window, env.caret_on);
        }
        if self.dialog.is_some() {
            self.draw_dialog(p, env);
        }
        if let Some(s) = &mut self.setup {
            s.form.set_high_contrast(env.high_contrast);
            s.form.draw(p, &pal, window, env.caret_on);
            if let Some(e) = &mut s.server {
                e.form.set_high_contrast(env.high_contrast);
                e.form.draw(p, &pal, window, env.caret_on);
            }
        }
        menu_strip::draw_menus(p, &pal, &mut self.strip, window);
        if let Some(m) = &mut self.menu {
            m.set_high_contrast(env.high_contrast);
            m.draw_in(p, &pal, window);
        }
    }

    fn draw_title(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let title = Rect::new(0.0, 0.0, env.w, chrome::TITLE_H);
        p.fill(title, pal.title);
        let ink = if env.focused { pal.text } else { pal.muted };
        let x0 = if chrome::NATIVE_FRAME { chrome::TABS_LEFT } else { 14.0 };
        let name_w = p.measure(Face::Semibold, 13.0, APP_NAME);
        p.text(Face::Semibold, 13.0, x0, title.cy(), APP_NAME, ink, name_w + 2.0);
        let bar_x = x0 + name_w + 10.0;
        let right = if chrome::NATIVE_FRAME { env.w } else { env.w - 3.0 * chrome::WIN_BTN_W };
        self.refresh_menus();
        self.strip.set_high_contrast(env.high_contrast);
        self.strip.layout(p, Rect::new(bar_x, 0.0, (right - bar_x - chrome::DRAG_MIN).max(0.0), chrome::TITLE_H));
        menu_strip::draw_bar(p, &pal, &self.strip);
        if !chrome::NATIVE_FRAME {
            for b in [WinButton::Min, WinButton::Max, WinButton::Close] {
                let hot = self.hot == Some(Hot::Caption(b));
                let pressed = hot && self.pressed == Some(Hot::Caption(b));
                chrome::draw_win_button(p, &pal, b, Self::caption(env.w, b), env.maximized, hot, pressed);
            }
        }
    }

    fn look(&self, hot: Hot, env: &Env) -> Look {
        let hovered = self.hot == Some(hot);
        Look { hovered, pressed: hovered && self.pressed == Some(hot), high_contrast: env.high_contrast, ..Look::default() }
    }

    fn draw_toolbar(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let bar = Rect::new(0.0, chrome::TITLE_H, env.w, TOOLBAR_H);
        p.fill(bar, pal.bar);
        p.fill(Rect::new(0.0, bar.bottom() - 1.0, env.w, 1.0), pal.line);
        let y = bar.y + (TOOLBAR_H - icon_button::SIZE) / 2.0;
        let mut x = PAD;
        self.tools.clear();
        let paused = self.snap.paused;
        for t in MAIN_TOOLS {
            match t {
                Some(t) => {
                    let r = icon_button::rect(x, y);
                    let mut look = self.look(Hot::Tool(t), env);
                    look.open = match t {
                        Tool::Connect => self.snap.connected,
                        Tool::Scheduler => self.setting_bool("scheduler_enabled"),
                        _ => false,
                    };
                    icon_button::draw(p, &pal, r, t.glyph(paused), look);
                    self.tools.push((r, t));
                    x += icon_button::SIZE + 4.0;
                }
                None => {
                    p.fill(Rect::new(x + 4.0, y + 6.0, 1.0, icon_button::SIZE - 12.0), pal.line);
                    x += 13.0;
                }
            }
        }
        // The speed limit, a button that opens its menu.
        let label = queue::limit_label(self.snap.speed_limit_tag, self.snap.custom_speed_limit_mbs);
        // Two px over the measured width: at exactly the measured width the label is cut short.
        let w = menu_button::menu_button_w(p, &label, Kind::Subtle) + 2.0;
        self.speed_rect = Rect::new(x, y, w, button::HEIGHT);
        let mut look = self.look(Hot::Speed, env);
        look.open = self.menu.is_some() && self.hot_menu_is_speed();
        menu_button::draw(p, &pal, self.speed_rect, &label, Kind::Subtle, look);
        let left_edge = self.speed_rect.right() + 16.0;

        // Setup at the right end, the state badges before it, right-aligned.
        let setup = icon_button::rect(env.w - PAD - icon_button::SIZE, y);
        icon_button::draw(p, &pal, setup, Tool::Setup.glyph(paused), self.look(Hot::Tool(Tool::Setup), env));
        self.tools.push((setup, Tool::Setup));
        let state = queue::state(&self.snap);
        let state_text = queue::state_text(&state);
        let tone = match state {
            State::Connected(_) => StatusTone::Success,
            State::Paused | State::Hold => StatusTone::Warning,
            State::Offline => StatusTone::Neutral,
        };
        let mut badges: Vec<(String, StatusTone)> = vec![(state_text, tone), (queue::speed_text(&self.snap), StatusTone::Info)];
        badges.push((queue::left_text(&self.snap), StatusTone::Outline));
        if let Some(eta) = queue::eta_text(&self.snap) {
            badges.push((eta, StatusTone::Outline));
        }
        badges.push((queue::free_text(&self.snap), StatusTone::Outline));
        let mut rx = setup.x - 12.0;
        let by = bar.y + (TOOLBAR_H - display::STATUS_BADGE_H) / 2.0;
        for (text, tone) in badges.iter().rev() {
            let b = StatusBadge::new(text, *tone);
            let bw = display::status_badge_width(p, b);
            if rx - bw < left_edge {
                break;
            }
            rx -= bw;
            display::draw_status_badge(p, &pal, Rect::new(rx, by, bw, display::STATUS_BADGE_H), b, env.high_contrast);
            rx -= 6.0;
        }
    }

    fn hot_menu_is_speed(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.contains(self.speed_rect.x + 1.0, self.speed_rect.bottom() + 6.0))
    }

    fn draw_tabs(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let row = Rect::new(0.0, chrome::TITLE_H + TOOLBAR_H, env.w, UNDERLINE_H);
        p.fill(row, pal.page);
        let counts = [self.snap.queue.len(), self.snap.par2.len(), self.snap.log_tail.len(), self.snap.rss.len()];
        let segs: Vec<Segment> = TABS
            .iter()
            .zip(counts)
            .map(|(t, n)| if *t == Tab::Log { Segment::new(t.label()) } else { Segment::new(t.label()).with_count(n as u64) })
            .collect();
        let hovered = match self.hot {
            Some(Hot::Tab(i)) => Some(i),
            _ => None,
        };
        let state = UnderlineState {
            selected: Some(self.tab.index()),
            hovered,
            pressed: hovered.filter(|i| self.pressed == Some(Hot::Tab(*i))),
            focused: None,
        };
        let tabs_r = Rect::new(PAD - 4.0, row.y, row.w * 0.5, row.h);
        self.tab_rects = segments_underline::draw_segments_underline(p, &pal, tabs_r, &segs, state);
        p.fill(Rect::new(0.0, row.bottom() - 1.0, env.w, 1.0), pal.line);

        // The filter field at the right, and the buttons of the list on show before it.
        let fh = self.filter.height();
        self.filter_rect = Rect::new(env.w - PAD - FILTER_W, row.y + (row.h - fh) / 2.0, FILTER_W, fh);
        let look = field::Look { focused: self.filter_focused && env.focused, high_contrast: env.high_contrast, ..field::Look::default() };
        field::draw(p, &pal, self.filter_rect, &mut self.filter, look, env.caret_on && self.filter_focused);
        let tools: &[Tool] = match self.tab {
            Tab::Queue => &[Tool::Resume, Tool::Hold, Tool::Up, Tool::Down, Tool::Delete],
            Tab::Par2 => &[Tool::Par2Start],
            Tab::Rss => &[Tool::RssRefresh],
            Tab::Log => &[],
        };
        let y = row.y + (row.h - icon_button::SIZE) / 2.0;
        let mut x = self.filter_rect.x - 10.0 - tools.len() as f32 * (icon_button::SIZE + 2.0);
        let tabs_end = self.tab_rects.last().map(|r| r.right()).unwrap_or(0.0);
        let enabled = match self.tab {
            Tab::Queue => !self.queue.sel.is_empty(),
            Tab::Par2 => self.par2.sel.cursor().is_some(),
            _ => true,
        };
        if x > tabs_end + 8.0 {
            for t in tools {
                let r = icon_button::rect(x, y);
                let mut look = self.look(Hot::Tool(*t), env);
                look.disabled = !enabled && *t != Tool::RssRefresh;
                icon_button::draw(p, &pal, r, t.glyph(false), look);
                self.tools.push((r, *t));
                x += icon_button::SIZE + 2.0;
            }
        }
    }

    fn draw_content(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let mut area = Self::content(env);
        self.update_rect = Rect::default();
        self.update_parts = Parts::default();
        if let Some(bar) = &self.update_bar {
            let w = (area.w - 2.0 * PAD).max(0.0);
            let h = bar.height(p, w);
            let r = Rect::new(area.x + PAD, area.y + PAD, w, h);
            let hover = match self.hot {
                Some(Hot::UpdateBar(h)) => Some(h),
                _ => None,
            };
            p.fill(Rect::new(area.x, area.y, area.w, h + 2.0 * PAD), pal.page);
            infobar::draw_infobar(p, &pal, r, bar, hover);
            self.update_parts = bar.parts(p, r);
            self.update_rect = r;
            let used = (h + 2.0 * PAD).min(area.h);
            area = Rect::new(area.x, area.y + used, area.w, area.h - used);
        }
        self.split_area = area;
        let lists = self.shown_lists();
        match lists.as_slice() {
            [main, lower] => {
                let (a, grip, b) = self.split.rects(area, Axis::Vertical);
                self.place(*main, a);
                // The lower pane: its two tabs, then its list.
                let head = Rect::new(b.x, b.y, b.w, UNDERLINE_H.min(b.h));
                p.fill(b, pal.pane);
                let files = match self.current() {
                    Some(c) => format!("Files of {}", ellipsize(&c.subject, 60)),
                    None => "Files".to_string(),
                };
                let segs = [Segment::new(&files), Segment::new("Connections").with_count(self.snap.threads.len() as u64)];
                let hovered = match self.hot {
                    Some(Hot::Lower(i)) => Some(i),
                    _ => None,
                };
                let st = UnderlineState { selected: Some(self.lower), hovered, pressed: None, focused: None };
                self.lower_rects = segments_underline::draw_segments_underline(p, &pal, Rect::new(head.x + PAD - 4.0, head.y, head.w - PAD, head.h), &segs, st);
                p.fill(Rect::new(b.x, head.bottom() - 1.0, b.w, 1.0), pal.line);
                self.place(*lower, Rect::new(b.x, head.bottom(), b.w, (b.h - head.h).max(0.0)));
                self.draw_list(p, *main, env);
                self.draw_list(p, *lower, env);
                splitter::draw(p, &pal, (a, grip, b), Axis::Vertical, self.hot == Some(Hot::Split));
            }
            [main] => {
                self.lower_rects.clear();
                self.place(*main, area);
                self.draw_list(p, *main, env);
            }
            _ => {}
        }
    }

    pub(crate) fn place(&mut self, id: ListId, r: Rect) {
        let l = self.list_mut(id);
        l.header = Rect::new(r.x, r.y, r.w, table::HEADER_H.min(r.h));
        l.body = Rect::new(r.x, l.header.bottom(), r.w, (r.h - l.header.h).max(0.0));
        l.table.layout(r.w);
        let rows = l.rows();
        l.scroll = rows.scroll;
    }

    pub(crate) fn draw_list(&mut self, p: &mut Painter, id: ListId, env: &Env) {
        let pal = self.pal;
        let hot_header = match self.hot {
            Some(Hot::Header(l, h)) if l == id => Some(h),
            _ => None,
        };
        let hot_row = match self.hot {
            Some(Hot::Row(l, i)) if l == id => Some(i),
            _ => None,
        };
        let pressed = self.pressed.is_some() && self.pressed == self.hot;
        let list = self.list(id);
        let (header, body) = (list.header, list.body);
        if header.h <= 0.0 {
            return;
        }
        p.fill(body, pal.page);
        let clip = p.clip(Rect::new(header.x, header.y, header.w, header.h + body.h));
        let hot = list.table.moving().map(|m| HeaderHit::Title(m.column)).or(hot_header);
        table::draw_header(p, &pal, &list.table, header, hot, pressed && hot_header.is_some());
        let rows = list.rows();
        let body_clip = p.clip(body);
        for i in rows.visible() {
            let r = rows.rect(body, i);
            let selected = list.sel.contains(i);
            pane::draw_row_fill(p, &pal, r, hot_row == Some(i), false, selected);
            for k in list.table.shown() {
                let col = &list.table.columns()[k];
                let cell = list.table.cell(r, k);
                self.draw_cell(p, id, i, col.id, col.align, cell);
            }
            if list.sel.cursor() == Some(i) && env.focused && !self.filter_focused && selected {
                p.fill(Rect::new(r.x, r.y, 2.0, r.h), pal.accent);
            }
        }
        p.restore(body_clip);
        if list.count == 0 {
            let empty = match id {
                ListId::Queue if !self.filter.is_empty() => "Nothing in the queue matches the filter",
                ListId::Queue => "The queue is empty. Import NZB files with Ctrl+O or drop them here.",
                ListId::Files => "Select a collection to see its files",
                ListId::Conns => "No connections",
                ListId::Par2 => "No PAR2 sets",
                ListId::Log => "Nothing logged",
                ListId::Rss => "No RSS items",
                ListId::History if self.snap.history.is_empty() => "Nothing downloaded yet",
                ListId::History => "Nothing in the history matches the search",
            };
            p.text_center(Face::Ui, 13.0, Rect::new(body.x, body.y, body.w, 60.0), empty, pal.muted);
        }
        if let Some((_, thumb)) = rows.thumb(body) {
            p.rbox(Rect::new(thumb.right() - 6.0, thumb.y, 4.0, thumb.h), 2.0, pal.thumb);
        }
        table::draw_header_move(p, &pal, &list.table, header);
        p.restore(clip);
    }

    fn draw_cell(&self, p: &mut Painter, id: ListId, row: usize, col: u32, align: Align, cell: Rect) {
        let pal = self.pal;
        let s = &self.snap;
        let (text, ink) = match id {
            ListId::Queue => {
                let Some(c) = self.queue_rows.get(row).and_then(|&i| s.queue.get(i)) else { return };
                let (frac, kind) = queue::bar(c);
                let ink = if kind == Bar::Done { pal.muted } else { pal.text };
                if col == queue::COL_STATUS {
                    // The status's words over a thin bar of the progress.
                    let ink = match kind {
                        Bar::Error => pal.danger,
                        Bar::Paused => pal.warn,
                        _ => ink,
                    };
                    let bar = Rect::new(cell.x + table::CELL_PAD, cell.bottom() - 7.0, (cell.w - 2.0 * table::CELL_PAD).max(0.0), 3.0);
                    let with_bar = bar.w > 8.0 && kind != Bar::Done;
                    let lift = if with_bar { 3.0 } else { 0.0 };
                    let text_r = Rect::new(cell.x, cell.y - lift, cell.w, cell.h);
                    table::draw_cell_text(p, text_r, align, &queue::status_text(c), ink);
                    if with_bar {
                        slider::draw_progress(p, &pal, bar, frac);
                    }
                    return;
                }
                (queue::cell(c, col), ink)
            }
            ListId::Files => {
                let Some(f) = self.current().and_then(|c| c.file_rows.get(row)) else { return };
                (queue::file_cell(f, col), if f.done { pal.muted } else { pal.text })
            }
            ListId::Conns => {
                let Some(t) = s.threads.get(row) else { return };
                (queue::conn_cell(t, col), if t.server.is_empty() { pal.muted } else { pal.text })
            }
            ListId::Par2 => {
                let Some(r) = s.par2.get(row) else { return };
                (queue::par2_cell(r, col), pal.text)
            }
            ListId::Log => {
                let Some(l) = self.log_rows.get(row).and_then(|&i| s.log_tail.get(i)) else { return };
                let ink = match l.level.as_str() {
                    "Error" => pal.danger,
                    "Warning" | "Shutdown" => pal.warn,
                    "Par2" | "Unrar" => pal.accent,
                    _ => pal.text,
                };
                (queue::log_cell(l, col), if col == 0 { pal.muted } else { ink })
            }
            ListId::History => {
                let Some(h) = self.history_rows.get(row).and_then(|&i| s.history.get(i)) else { return };
                let ink = match h.status.as_str() {
                    "Failed" => pal.danger,
                    "Incomplete" => pal.warn,
                    _ => pal.text,
                };
                (queue::history_cell(h, col), if col == 3 { ink } else { pal.text })
            }
            ListId::Rss => {
                let Some(r) = self.rss_rows.get(row).and_then(|&i| s.rss.get(i)) else { return };
                (queue::rss_cell(r, col), if col == 0 { pal.text } else { pal.muted })
            }
        };
        table::draw_cell_text(p, cell, align, &text, ink);
    }

    fn draw_dialog(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let hot = self.hot;
        let pressed = self.pressed;
        let Some(d) = &mut self.dialog else { return };
        let window = Rect::new(0.0, 0.0, env.w, env.h);
        sheet::draw_scrim(p, &pal, window, 0.0, 1.0);
        let cw = 440.0f32.min(env.w - 32.0);
        let text_w = cw - 48.0;
        let text_h = p.paragraph_height(Face::Ui, 13.0, text_w, &d.text);
        let field_h = if d.field.is_some() { field::HEIGHT + 16.0 } else { 0.0 };
        let ch = 24.0 + 24.0 + 12.0 + text_h + 16.0 + field_h + button::HEIGHT + 24.0;
        let card = sheet::sheet_card(window, cw, ch);
        d.card = card;
        display::draw_card(p, &pal, card, env.high_contrast);
        let mut y = card.y + 24.0;
        p.text(Face::Semibold, 15.0, card.x + 24.0, y + 12.0, &d.title, pal.text, text_w);
        y += 24.0 + 12.0;
        p.paragraph(Face::Ui, 13.0, card.x + 24.0, y, text_w, &d.text, pal.text);
        y += text_h + 16.0;
        if let Some(f) = &mut d.field {
            d.field_rect = Rect::new(card.x + 24.0, y, text_w, field::HEIGHT);
            let look = field::Look { focused: env.focused, high_contrast: env.high_contrast, ..field::Look::default() };
            field::draw(p, &pal, d.field_rect, f, look, env.caret_on);
            y += field_h;
        }
        // The buttons at the bottom right, the default rightmost.
        let mut x = card.right() - 24.0;
        d.button_rects = vec![Rect::default(); d.buttons.len()];
        for (i, (label, kind)) in d.buttons.iter().enumerate() {
            let w = button::width(p, label, *kind).max(88.0);
            x -= w;
            let r = Rect::new(x, y, w, button::HEIGHT);
            let hovered = hot == Some(Hot::DialogButton(i));
            let look = Look {
                hovered,
                pressed: hovered && pressed == Some(Hot::DialogButton(i)),
                default: i == 0,
                high_contrast: env.high_contrast,
                ..Look::default()
            };
            button::draw(p, &pal, r, label, *kind, look);
            d.button_rects[i] = r;
            x -= 8.0;
        }
    }

    // ---------------------------------------------------------------- hit tests

    /// What is under `x`, `y`, as last drawn.
    pub fn hit(&self, env: &Env, x: f32, y: f32) -> Option<Hot> {
        if let Some(d) = &self.dialog {
            return d.button_rects.iter().position(|r| r.contains(x, y)).map(Hot::DialogButton);
        }
        if let Some(e) = &self.editor {
            return e.button_at(x, y).map(Hot::EditorButton);
        }
        if let Some(s) = &self.stats {
            if let Some(i) = s.tab_rects.iter().position(|r| r.contains(x, y)) {
                return Some(Hot::StatsTab(i));
            }
            if s.close_rect.contains(x, y) {
                return Some(Hot::StatsClose);
            }
            if s.retry_rect.contains(x, y) {
                return Some(Hot::StatsRetry);
            }
            if s.search_rect.contains(x, y) {
                return Some(Hot::StatsSearch);
            }
            if s.page == crate::stats::HISTORY {
                let l = &self.history;
                if let Some(h) = l.table.hit(l.header, x, y) {
                    return Some(Hot::Header(ListId::History, h));
                }
                if l.body.contains(x, y) {
                    if let Some(i) = l.rows().row_at(l.body, x, y) {
                        return Some(Hot::Row(ListId::History, i));
                    }
                }
            }
            return None;
        }
        if y < chrome::TITLE_H {
            if !chrome::NATIVE_FRAME {
                for b in [WinButton::Close, WinButton::Max, WinButton::Min] {
                    if Self::caption(env.w, b).contains(x, y) {
                        return Some(Hot::Caption(b));
                    }
                }
            }
            return Some(Hot::Title);
        }
        if let Some((_, t)) = self.tools.iter().find(|(r, _)| r.contains(x, y)) {
            return Some(Hot::Tool(*t));
        }
        if self.update_rect.contains(x, y) {
            if let Some((id, _)) = self.update_parts.actions.iter().find(|(_, r)| r.contains(x, y)) {
                return Some(Hot::UpdateBar(infobar::Hit::Action(*id)));
            }
            if self.update_parts.close.is_some_and(|r| r.contains(x, y)) {
                return Some(Hot::UpdateBar(infobar::Hit::Close));
            }
            return None;
        }
        if self.speed_rect.contains(x, y) {
            return Some(Hot::Speed);
        }
        if self.filter_rect.contains(x, y) {
            return Some(Hot::Filter);
        }
        if let Some(i) = self.tab_rects.iter().position(|r| r.contains(x, y)) {
            return Some(Hot::Tab(i));
        }
        if let Some(i) = self.lower_rects.iter().position(|r| r.contains(x, y)) {
            return Some(Hot::Lower(i));
        }
        if self.shown_lists().len() == 2 && self.split.hit(self.split_area, Axis::Vertical, x, y) {
            return Some(Hot::Split);
        }
        for id in self.shown_lists() {
            let l = self.list(id);
            if let Some(h) = l.table.hit(l.header, x, y) {
                return Some(Hot::Header(id, h));
            }
            if l.body.contains(x, y) {
                if let Some(i) = l.rows().row_at(l.body, x, y) {
                    return Some(Hot::Row(id, i));
                }
            }
        }
        None
    }

    /// The list under `x`, `y`.
    pub fn list_at(&self, x: f32, y: f32) -> Option<ListId> {
        if self.stats.is_some() {
            let l = &self.history;
            return (l.body.contains(x, y) || l.header.contains(x, y)).then_some(ListId::History);
        }
        self.shown_lists().into_iter().find(|id| {
            let l = self.list(*id);
            l.body.contains(x, y) || l.header.contains(x, y)
        })
    }

    pub fn say(&mut self, text: impl Into<String>, now: Instant) {
        self.note = Some((text.into(), now));
    }
}

/// A choice in a header's columns menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnCmd(pub ListId, pub table::ColumnChoice);

fn ellipsize(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).chain(std::iter::once('…')).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdnews_core::engine::showcase_engine;
    use mdnews_core::host::EngineHost;
    use mdshared_text::bitmap::Bitmap;
    use mdshared_ui::gfx::Gfx;
    use mdshared_ui::theme::{DARK, LIGHT};

    fn demo() -> Ui {
        let mut host = EngineHost::new(showcase_engine());
        host.pump_local();
        Ui::new(LIGHT, host.handle().snapshot())
    }

    fn paint(ui: &mut Ui, w: f32, h: f32) -> Env {
        let env = Env { w, h, focused: true, maximized: false, high_contrast: false, caret_on: true };
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(w as u32, h as u32);
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        ui.draw(&mut p, &env);
        ui.draw(&mut p, &env);
        env
    }

    #[test]
    fn every_tab_menu_and_dialog_paints_in_both_looks_and_small_sizes() {
        for pal in [LIGHT, DARK] {
            for (w, h) in [(1280.0, 800.0), (760.0, 480.0), (300.0, 200.0)] {
                for tab in TABS {
                    let mut ui = demo();
                    ui.pal = pal;
                    ui.tab = tab;
                    ui.queue.sel.select_only(0);
                    ui.rebuild();
                    paint(&mut ui, w, h);
                    for k in 0..5 {
                        ui.strip.open_menu(k);
                        paint(&mut ui, w, h);
                        ui.strip.close();
                    }
                    ui.menu = Some(ui.queue_menu(40.0, 200.0));
                    paint(&mut ui, w, h);
                    ui.menu = None;
                    for cmd in [Cmd::Delete, Cmd::Rename, Cmd::Password, Cmd::Execute, Cmd::PauseFor, Cmd::SpeedCustom, Cmd::About, Cmd::Eta] {
                        ui.dialog = ui.dialog_for(cmd);
                        assert!(ui.dialog.is_some(), "{cmd:?} opens a dialog");
                        paint(&mut ui, w, h);
                    }
                }
            }
        }
    }

    #[test]
    fn the_pointer_finds_what_was_drawn() {
        let mut ui = demo();
        let env = paint(&mut ui, 1280.0, 800.0);
        let (r, t) = ui.tools[0];
        assert_eq!(ui.hit(&env, r.cx(), r.cy()), Some(Hot::Tool(t)));
        let row = ui.queue.rows().rect(ui.queue.body, 1);
        assert_eq!(ui.hit(&env, row.x + 20.0, row.cy()), Some(Hot::Row(ListId::Queue, 1)));
        let tab = ui.tab_rects[2];
        assert_eq!(ui.hit(&env, tab.cx(), tab.cy()), Some(Hot::Tab(2)));
        assert_eq!(ui.hit(&env, 5.0, 5.0), Some(Hot::Title));
    }

    #[test]
    fn the_selection_follows_its_collection_when_the_queue_changes() {
        let mut ui = demo();
        ui.queue.sel.select_only(2);
        let id = ui.selected()[0].id;
        let mut snap = ui.snap.clone();
        snap.queue.reverse();
        ui.set_snapshot(snap);
        assert_eq!(ui.selected().len(), 1);
        assert_eq!(ui.selected()[0].id, id);
        assert_eq!(ui.queue.sel.cursor(), Some(0));
    }

    #[test]
    fn commands_go_to_the_selected_collections() {
        let mut ui = demo();
        ui.queue.sel.select_all(ui.queue.count);
        let ids: Vec<u64> = ui.selected().iter().map(|c| c.id).collect();
        assert_eq!(ui.engine_commands(Cmd::Hold), ids.iter().map(|id| Command::Pause(*id, true)).collect::<Vec<_>>());
        // Several moved down keep their order: the last moves first.
        let down = ui.engine_commands(Cmd::Down);
        assert_eq!(down.first(), Some(&Command::Move(*ids.last().unwrap(), MoveDir::Down)));
        assert_eq!(ui.engine_commands(Cmd::Speed(Some(3))), vec![Command::SetSpeedLimit(Some(3))]);
        let Some(Dialog { pending: Pending::Delete(del), .. }) = ui.dialog_for(Cmd::Delete) else { panic!("no delete dialog") };
        assert_eq!(del, ids);
    }

    #[test]
    fn a_dialog_sends_only_what_makes_sense() {
        assert_eq!(Ui::dialog_commands(&Pending::Rename(4), "  New  "), vec![Command::Rename(4, "New".into())]);
        assert!(Ui::dialog_commands(&Pending::Rename(4), "   ").is_empty());
        assert_eq!(Ui::dialog_commands(&Pending::PauseFor, "30"), vec![Command::PauseFor(30)]);
        assert!(Ui::dialog_commands(&Pending::PauseFor, "soon").is_empty());
        assert!(Ui::dialog_commands(&Pending::PauseFor, "0").is_empty());
        assert_eq!(Ui::dialog_commands(&Pending::SpeedCustom, "12.5"), vec![Command::SetCustomSpeedLimit(12.5)]);
        assert!(Ui::dialog_commands(&Pending::SpeedCustom, "-1").is_empty());
        assert!(Ui::dialog_commands(&Pending::Password(1), "").is_empty());
    }

    #[test]
    fn the_filter_narrows_the_queue_and_the_log() {
        let mut ui = demo();
        let all = ui.queue.count;
        ui.filter.field_mut().set_text("harbor");
        ui.rebuild();
        assert_eq!(ui.queue.count, 1);
        assert!(ui.queue.count < all);
        ui.filter.field_mut().set_text("no such thing at all");
        ui.rebuild();
        assert_eq!(ui.queue.count, 0);
        assert_eq!(ui.log.count, 0);
    }
}
