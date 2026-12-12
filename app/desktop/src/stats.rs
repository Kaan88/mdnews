//! Statistics: a card over the window with four pages under underline tabs. Today (transfer
//! per hour), This year (per month), History (the download history as a table, with a search
//! and Retry) and Totals. The speed graph of the Win32 window waits for a chart in the toolkit.

use mdnews_core::model::format_bytes_auto;
use mdshared_ui::controls::button::{self, Kind, Look};
use mdshared_ui::controls::display;
use mdshared_ui::controls::field::{self, FramedField};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::glyph;
use mdshared_ui::overlay as sheet;
use mdshared_ui::segments::{self as segments_underline, Segment, UnderlineState, UNDERLINE_H};
use mdshared_ui::slider;
use mdshared_ui::textfield::FieldInput;

use crate::ui::{Env, Hot, ListId, Ui};

pub const PAGES: [&str; 4] = ["Today", "This year", "History", "Totals"];
pub const HISTORY: usize = 2;
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const PAD: f32 = 24.0;
const ROW_H: f32 = 26.0;
const MB: f64 = 1024.0 * 1024.0;

pub struct StatsView {
    pub page: usize,
    pub search: FramedField,
    pub input: FieldInput,
    pub search_focused: bool,
    pub card: Rect,
    pub tab_rects: Vec<Rect>,
    pub search_rect: Rect,
    pub close_rect: Rect,
    pub retry_rect: Rect,
}

impl StatsView {
    pub fn new(page: usize) -> StatsView {
        StatsView {
            page,
            search: FramedField::new().with_icon(glyph::SEARCH).with_placeholder("Search the history"),
            input: FieldInput::new(),
            search_focused: false,
            card: Rect::default(),
            tab_rects: Vec::new(),
            search_rect: Rect::default(),
            close_rect: Rect::default(),
            retry_rect: Rect::default(),
        }
    }
}

fn hm(secs: u64) -> String {
    format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
}

impl Ui {
    /// The history rows the search lets through, as indexes into the snapshot's history.
    pub fn history_matches(&self) -> Vec<usize> {
        let f = self.stats.as_ref().map(|s| s.search.text().to_lowercase()).unwrap_or_default();
        (0..self.snap.history.len()).filter(|&i| f.is_empty() || self.snap.history[i].name.to_lowercase().contains(&f)).collect()
    }

    /// The history row selected, as an index into the snapshot's history.
    pub fn history_selected(&self) -> Option<usize> {
        self.history.sel.cursor().filter(|i| self.history.sel.contains(*i)).and_then(|i| self.history_rows.get(i).copied())
    }

    pub fn draw_stats(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let hot = self.hot;
        let pressed = self.pressed;
        let window = Rect::new(0.0, 0.0, env.w, env.h);
        let history_n = self.snap.history.len();
        let Some(s) = &mut self.stats else { return };
        sheet::draw_scrim(p, &pal, window, 0.0, 1.0);
        let cw = 820.0f32.min(env.w - 32.0);
        let ch = 600.0f32.min(env.h - 32.0);
        let card = sheet::sheet_card(window, cw, ch);
        s.card = card;
        display::draw_card(p, &pal, card, env.high_contrast);
        p.text(Face::Semibold, 17.0, card.x + PAD, card.y + PAD + 10.0, "Statistics", pal.text, cw - 2.0 * PAD);

        // The pages.
        let segs: Vec<Segment> = PAGES
            .iter()
            .enumerate()
            .map(|(i, t)| if i == HISTORY { Segment::new(*t).with_count(history_n as u64) } else { Segment::new(*t) })
            .collect();
        let hovered = match hot {
            Some(Hot::StatsTab(i)) => Some(i),
            _ => None,
        };
        let state = UnderlineState {
            selected: Some(s.page),
            hovered,
            pressed: hovered.filter(|i| pressed == Some(Hot::StatsTab(*i))),
            focused: None,
        };
        let tabs_r = Rect::new(card.x + PAD - 4.0, card.y + 56.0, cw * 0.6, UNDERLINE_H);
        s.tab_rects = segments_underline::draw_segments_underline(p, &pal, tabs_r, &segs, state);

        // The footer: Retry at the left on History, Close at the right.
        let by = card.bottom() - PAD - button::HEIGHT;
        p.fill(Rect::new(card.x, by - PAD + 4.0, cw, 1.0), pal.line);
        let look = |h: Hot, default: bool| {
            let hovered = hot == Some(h);
            Look { hovered, pressed: hovered && pressed == Some(h), default, high_contrast: env.high_contrast, ..Look::default() }
        };
        let close_w = button::width(p, "Close", Kind::Primary).max(88.0);
        s.close_rect = Rect::new(card.right() - PAD - close_w, by, close_w, button::HEIGHT);
        button::draw(p, &pal, s.close_rect, "Close", Kind::Primary, look(Hot::StatsClose, true));
        s.retry_rect = Rect::default();
        s.search_rect = Rect::default();

        let body = Rect::new(card.x + PAD, tabs_r.bottom() + 16.0, cw - 2.0 * PAD, by - PAD - 12.0 - tabs_r.bottom() - 16.0);
        let st = self.snap.stats.clone();
        let page = s.page;
        match page {
            0 => {
                let today: f64 = st.daily.iter().sum();
                let avg = if st.session_secs > 0 { st.session_bytes as f64 * 8.0 / st.session_secs as f64 / 1e6 } else { 0.0 };
                let tiles = [
                    ("Today", format_bytes_auto(today * MB)),
                    ("This session", format_bytes_auto(st.session_bytes as f64)),
                    ("Session average", format!("{avg:.1} Mbit/s")),
                    ("Collections this session", st.session_collections.to_string()),
                ];
                let y = self.draw_tiles(p, body, &tiles);
                let rows: Vec<(String, f64)> =
                    st.daily.iter().enumerate().rev().filter(|(_, mb)| **mb > 0.0).map(|(h, mb)| (format!("{h:02}:00 to {:02}:00", (h + 1) % 24), *mb)).collect();
                self.draw_bars(p, Rect::new(body.x, y, body.w, body.bottom() - y), "Hour", &rows, "Nothing downloaded today");
            }
            1 => {
                let year: f64 = st.monthly.iter().sum();
                let busiest = st.monthly.iter().enumerate().filter(|(_, mb)| **mb > 0.0).max_by(|a, b| a.1.total_cmp(b.1)).map(|(m, _)| MONTHS[m]).unwrap_or("None yet");
                let tiles = [
                    ("This year", format_bytes_auto(year * MB)),
                    ("Busiest month", busiest.to_string()),
                    ("Collections downloaded", st.total_collections.to_string()),
                    ("Startups", st.startups.to_string()),
                ];
                let y = self.draw_tiles(p, body, &tiles);
                let rows: Vec<(String, f64)> =
                    st.monthly.iter().enumerate().filter(|(_, mb)| **mb > 0.0).map(|(m, mb)| (MONTHS[m].to_string(), *mb)).collect();
                self.draw_bars(p, Rect::new(body.x, y, body.w, body.bottom() - y), "Month", &rows, "Nothing downloaded this year");
            }
            HISTORY => {
                let Some(s) = &mut self.stats else { return };
                let fh = s.search.height();
                s.search_rect = Rect::new(body.x, body.y, 300.0f32.min(body.w), fh);
                let look = field::Look { focused: s.search_focused && env.focused, high_contrast: env.high_contrast, ..field::Look::default() };
                field::draw(p, &pal, s.search_rect, &mut s.search, look, env.caret_on && s.search_focused);
                let retry_w = button::width(p, "Retry", Kind::Secondary).max(88.0);
                s.retry_rect = Rect::new(card.x + PAD, by, retry_w, button::HEIGHT);
                let mut l = look_for(hot, pressed, Hot::StatsRetry, env.high_contrast);
                l.disabled = self.history_selected().is_none();
                let retry_rect = self.stats.as_ref().map(|s| s.retry_rect).unwrap_or_default();
                button::draw(p, &pal, retry_rect, "Retry", Kind::Secondary, l);
                let top = body.y + fh + 12.0;
                self.place(ListId::History, Rect::new(card.x + 1.0, top, cw - 2.0, body.bottom() - top));
                self.draw_list(p, ListId::History, env);
            }
            _ => {
                let lines = [
                    ("Current session uptime", hm(st.session_secs)),
                    ("Current session transfer", format_bytes_auto(st.session_bytes as f64)),
                    ("Collections this session", st.session_collections.to_string()),
                    ("Total collections downloaded", st.total_collections.to_string()),
                    ("Total startups", st.startups.to_string()),
                    ("Longest uptime", hm(st.longest_uptime_secs.max(st.session_secs))),
                ];
                let mut y = body.y;
                for (label, value) in lines {
                    p.text(Face::Ui, 13.0, body.x, y + ROW_H / 2.0, label, pal.muted, body.w * 0.5);
                    p.text(Face::Semibold, 13.0, body.x + 260.0, y + ROW_H / 2.0, &value, pal.text, body.w - 260.0);
                    y += ROW_H + 4.0;
                    p.fill(Rect::new(body.x, y - 2.0, body.w, 1.0), pal.line);
                }
            }
        }
    }

    /// Four tiles across the top of a page; returns where the rest starts.
    fn draw_tiles(&self, p: &mut Painter, body: Rect, tiles: &[(&str, String)]) -> f32 {
        let pal = self.pal;
        let gap = 12.0;
        let w = (body.w - gap * (tiles.len() as f32 - 1.0)) / tiles.len() as f32;
        for (i, (label, value)) in tiles.iter().enumerate() {
            let r = Rect::new(body.x + i as f32 * (w + gap), body.y, w, 64.0);
            p.frame(r, 8.0, pal.pane, pal.line);
            p.text(Face::Ui, 12.0, r.x + 12.0, r.y + 18.0, label, pal.muted, w - 24.0);
            p.text(Face::Semibold, 19.0, r.x + 12.0, r.y + 42.0, value, pal.text, w - 24.0);
        }
        body.y + 64.0 + 20.0
    }

    /// One row per entry: its name, the megabytes, and a bar against the largest.
    fn draw_bars(&self, p: &mut Painter, r: Rect, what: &str, rows: &[(String, f64)], empty: &str) {
        let pal = self.pal;
        let top = r.y + 30.0;
        let avail = (r.bottom() - top).max(0.0);
        // One column while the rows fit; past that, two side by side, a little tighter.
        let cols = if rows.len() as f32 * ROW_H <= avail { 1 } else { 2 };
        let per = rows.len().div_ceil(cols).max(1);
        let row_h = (avail / per as f32).min(ROW_H).max(18.0);
        let gap = 32.0;
        let cw = (r.w - gap * (cols - 1) as f32) / cols as f32;
        let (label_w, value_w) = if cols == 1 { (170.0, 120.0) } else { (110.0, 90.0) };
        for c in 0..cols {
            let x = r.x + c as f32 * (cw + gap);
            p.text(Face::Semibold, 12.0, x, r.y + 10.0, what, pal.muted, label_w - 10.0);
            p.text(Face::Semibold, 12.0, x + label_w, r.y + 10.0, "Downloaded", pal.muted, value_w);
            p.fill(Rect::new(x, r.y + 24.0, cw, 1.0), pal.line);
        }
        if rows.is_empty() {
            p.text(Face::Ui, 13.0, r.x, r.y + 44.0, empty, pal.muted, r.w);
            return;
        }
        let max = rows.iter().map(|(_, mb)| *mb).fold(0.0, f64::max).max(1.0);
        for (i, (label, mb)) in rows.iter().enumerate() {
            let x = r.x + (i / per) as f32 * (cw + gap);
            let y = top + (i % per) as f32 * row_h;
            if y + row_h > r.bottom() + 0.5 {
                continue;
            }
            let cy = y + row_h / 2.0;
            p.text(Face::Ui, 13.0, x, cy, label, pal.text, label_w - 10.0);
            p.text(Face::Ui, 13.0, x + label_w, cy, &format_bytes_auto(mb * MB), pal.text, value_w - 10.0);
            let bx = x + label_w + value_w;
            let bar = Rect::new(bx, cy - 2.0, (x + cw - bx).max(0.0), 4.0);
            slider::draw_progress(p, &pal, bar, (mb / max) as f32);
        }
    }
}

fn look_for(hot: Option<Hot>, pressed: Option<Hot>, h: Hot, high_contrast: bool) -> Look {
    let hovered = hot == Some(h);
    Look { hovered, pressed: hovered && pressed == Some(h), high_contrast, ..Look::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Env;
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

    #[test]
    fn every_page_paints_in_both_looks_and_small_sizes() {
        for pal in [LIGHT, DARK] {
            for (w, h) in [(1280.0, 800.0), (760.0, 480.0), (300.0, 200.0)] {
                for page in 0..PAGES.len() {
                    let mut ui = demo();
                    ui.pal = pal;
                    ui.stats = Some(StatsView::new(page));
                    ui.rebuild();
                    let env = Env { w, h, focused: true, maximized: false, high_contrast: false, caret_on: true };
                    let mut gfx = Gfx::new();
                    let mut bmp = Bitmap::new(w as u32, h as u32);
                    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
                    ui.draw(&mut p, &env);
                    ui.draw(&mut p, &env);
                }
            }
        }
    }

    #[test]
    fn the_search_narrows_the_history_and_the_selection_maps_back() {
        let mut ui = demo();
        ui.stats = Some(StatsView::new(HISTORY));
        ui.rebuild();
        let all = ui.snap.history.len();
        assert!(all >= 2);
        assert_eq!(ui.history.count, all);
        let last = ui.snap.history[all - 1].name.clone();
        ui.stats.as_mut().unwrap().search.field_mut().set_text(&last.to_uppercase());
        ui.rebuild();
        assert_eq!(ui.history.count, 1);
        ui.history.sel.select_only(0);
        assert_eq!(ui.history_selected(), Some(all - 1));
        ui.stats.as_mut().unwrap().search.field_mut().set_text("no such thing at all");
        ui.rebuild();
        assert_eq!(ui.history.count, 0);
        assert_eq!(ui.history_selected(), None);
    }

    #[test]
    fn hours_and_minutes_read_plainly() {
        assert_eq!(hm(0), "0h 00m");
        assert_eq!(hm(3 * 3600 + 7 * 60 + 59), "3h 07m");
    }
}
