//! Notes and RSS feeds: a card over the window holding one or two of the toolkit's text areas,
//! with Save and Cancel. Notes is one free text kept in the settings; RSS feeds is the list of
//! feed addresses (one a line) above the filters, with the filter help a button away.

use mdshared_ui::controls::button::{self, Kind, Look};
use mdshared_ui::controls::display;
use mdshared_ui::controls::field::{self, FrameState, FrameStyle};
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::overlay as sheet;
use mdshared_ui::textarea::{Area, AreaColors, TabKey, TextArea};

use crate::ui::{Env, Hot, Ui};

const PAD: f32 = 24.0;
const LABEL_H: f32 = 28.0;
const INSET: f32 = 8.0;

pub const FILTER_HELP: &str = "Each filter compares the item name with a wildcard pattern.\n\n\
pattern | A    adds a match to the queue\n\
pattern | D    denies a match\n\n\
Optional letters after A: F (add as first), P (add paused), R (use the release name).\n\n\
The last matching filter wins. Lines starting with ; are comments.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKind {
    Notes,
    RssFeeds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Save,
    Cancel,
    Help,
}

pub struct Pane {
    pub label: &'static str,
    pub area: TextArea,
    /// Where the text is drawn, inside the frame.
    pub rect: Rect,
}

pub struct Editor {
    pub kind: EditorKind,
    pub panes: Vec<Pane>,
    pub focus: usize,
    pub card: Rect,
    pub buttons: Vec<(Rect, Btn)>,
    pub scale: f32,
}

/// What the editor asks the window to do.
#[derive(Debug, PartialEq)]
pub enum Done {
    Saved(Vec<mdnews_core::command::Command>, &'static str),
    Closed,
}

impl Editor {
    pub fn notes(text: &str) -> Editor {
        let area = TextArea::with_text(text).tab_key(TabKey::MoveFocus).placeholder("Anything you want to keep with mdnews").timer_name("editor-0");
        Editor::new(EditorKind::Notes, vec![Pane { label: "Notes", area, rect: Rect::default() }])
    }

    pub fn rss_feeds(urls: &[String], filters: &str) -> Editor {
        let urls = TextArea::with_text(&urls.join("\n"))
            .tab_key(TabKey::MoveFocus)
            .wrap(false)
            .placeholder("One feed address a line")
            .timer_name("editor-0");
        let filters = TextArea::with_text(filters).tab_key(TabKey::MoveFocus).wrap(false).placeholder("pattern | A").timer_name("editor-1");
        Editor::new(
            EditorKind::RssFeeds,
            vec![
                Pane { label: "Feed addresses, one a line", area: urls, rect: Rect::default() },
                Pane { label: "Filters", area: filters, rect: Rect::default() },
            ],
        )
    }

    fn new(kind: EditorKind, panes: Vec<Pane>) -> Editor {
        Editor { kind, panes, focus: 0, card: Rect::default(), buttons: Vec::new(), scale: 1.0 }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            EditorKind::Notes => "Notes",
            EditorKind::RssFeeds => "RSS feeds",
        }
    }

    pub fn face(&self) -> Face {
        match self.kind {
            EditorKind::Notes => Face::Ui,
            EditorKind::RssFeeds => Face::Mono,
        }
    }

    pub fn area(&self, i: usize) -> Area {
        Area::new(self.panes[i].rect, self.face(), 13.0, self.scale)
    }

    /// The engine commands that save what was typed.
    pub fn save(&self) -> Done {
        use mdnews_core::command::Command;
        match self.kind {
            EditorKind::Notes => {
                let text = self.panes[0].area.text().to_string();
                Done::Saved(vec![Command::MergeSettings(serde_json::json!({ "notes": text }))], "Notes saved")
            }
            EditorKind::RssFeeds => {
                let urls: Vec<String> = self.panes[0].area.text().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
                let filters = self.panes[1].area.text().to_string();
                Done::Saved(
                    vec![Command::SetRssUrls(urls), Command::MergeSettings(serde_json::json!({ "rss_filters": filters }))],
                    "RSS feeds saved",
                )
            }
        }
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons.iter().position(|(r, _)| r.contains(x, y))
    }

    /// Moves the keyboard to the next or previous text area.
    pub fn cycle(&mut self, back: bool) {
        let n = self.panes.len();
        self.focus = if back { (self.focus + n - 1) % n } else { (self.focus + 1) % n };
    }
}

impl Ui {
    pub fn draw_editor(&mut self, p: &mut Painter, env: &Env) {
        let pal = self.pal;
        let hot = self.hot;
        let pressed = self.pressed;
        let window = Rect::new(0.0, 0.0, env.w, env.h);
        let Some(e) = &mut self.editor else { return };
        e.scale = p.scale;
        sheet::draw_scrim(p, &pal, window, 0.0, 1.0);
        let cw = 720.0f32.min(env.w - 32.0);
        let ch = if e.kind == EditorKind::Notes { 480.0 } else { 600.0f32 }.min(env.h - 32.0);
        let card = sheet::sheet_card(window, cw, ch);
        e.card = card;
        display::draw_card(p, &pal, card, env.high_contrast);
        p.text(Face::Semibold, 17.0, card.x + PAD, card.y + PAD + 10.0, e.title(), pal.text, cw - 2.0 * PAD);

        // The footer.
        let by = card.bottom() - PAD - button::HEIGHT;
        p.fill(Rect::new(card.x, by - PAD + 4.0, cw, 1.0), pal.line);
        let look = |i: usize, default: bool| {
            let hovered = hot == Some(Hot::EditorButton(i));
            Look { hovered, pressed: hovered && pressed == Some(Hot::EditorButton(i)), default, high_contrast: env.high_contrast, ..Look::default() }
        };
        e.buttons.clear();
        let save_w = button::width(p, "Save", Kind::Primary).max(88.0);
        let cancel_w = button::width(p, "Cancel", Kind::Secondary).max(88.0);
        let save = Rect::new(card.right() - PAD - save_w, by, save_w, button::HEIGHT);
        let cancel = Rect::new(save.x - 8.0 - cancel_w, by, cancel_w, button::HEIGHT);
        e.buttons.push((save, Btn::Save));
        e.buttons.push((cancel, Btn::Cancel));
        if e.kind == EditorKind::RssFeeds {
            let w = button::width(p, "Filter help", Kind::Subtle);
            e.buttons.push((Rect::new(card.x + PAD, by, w, button::HEIGHT), Btn::Help));
        }
        for (i, (r, b)) in e.buttons.iter().enumerate() {
            let (text, kind) = match b {
                Btn::Save => ("Save", Kind::Primary),
                Btn::Cancel => ("Cancel", Kind::Secondary),
                Btn::Help => ("Filter help", Kind::Subtle),
            };
            button::draw(p, &pal, *r, text, kind, look(i, *b == Btn::Save));
        }

        // The text areas, sharing the height between the title and the footer.
        let top = card.y + 60.0;
        let bottom = by - PAD;
        let n = e.panes.len();
        let gap = 12.0;
        let each = ((bottom - top - gap * (n - 1) as f32) / n as f32).max(0.0);
        let face = e.face();
        let colors = AreaColors::from_palette(&pal);
        let caret_on = env.caret_on;
        for (i, pane) in e.panes.iter_mut().enumerate() {
            let y = top + i as f32 * (each + gap);
            p.text(Face::Semibold, 12.0, card.x + PAD, y + 10.0, pane.label, pal.muted, cw - 2.0 * PAD);
            let frame = Rect::new(card.x + PAD, y + LABEL_H - 6.0, cw - 2.0 * PAD, (each - LABEL_H + 6.0).max(0.0));
            let focused = i == e.focus;
            let state = FrameState { focused, high_contrast: env.high_contrast, ..FrameState::default() };
            field::draw_frame(p, &pal, frame, FrameStyle::Toolkit, state);
            pane.rect = Rect::new(frame.x + INSET, frame.y + INSET * 0.5, (frame.w - 2.0 * INSET).max(0.0), (frame.h - INSET).max(0.0));
            let area = Area::new(pane.rect, face, 13.0, p.scale);
            if area.valid() {
                pane.area.draw(p, area, &colors, focused, focused && caret_on);
                pane.area.draw_bars(p, &pal, area, false);
            }
        }
        for pane in e.panes.iter_mut() {
            pane.area.draw_menu(p, &pal, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdnews_core::command::Command;

    #[test]
    fn notes_save_the_text_as_typed() {
        let mut e = Editor::notes("one");
        e.panes[0].area.set_text("one\ntwo");
        assert_eq!(e.save(), Done::Saved(vec![Command::MergeSettings(serde_json::json!({ "notes": "one\ntwo" }))], "Notes saved"));
    }

    #[test]
    fn feeds_drop_blank_lines_and_keep_the_filters() {
        let mut e = Editor::rss_feeds(&[], "x | A");
        e.panes[0].area.set_text(" https://feed.invalid/a \n\n  \nhttps://feed.invalid/b");
        match e.save() {
            Done::Saved(cmds, _) => {
                assert_eq!(cmds[0], Command::SetRssUrls(vec!["https://feed.invalid/a".into(), "https://feed.invalid/b".into()]));
                assert_eq!(cmds[1], Command::MergeSettings(serde_json::json!({ "rss_filters": "x | A" })));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tab_moves_between_the_two_areas() {
        let mut e = Editor::rss_feeds(&[], "");
        e.cycle(false);
        assert_eq!(e.focus, 1);
        e.cycle(false);
        assert_eq!(e.focus, 0);
        e.cycle(true);
        assert_eq!(e.focus, 1);
    }
}
