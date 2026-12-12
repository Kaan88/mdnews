//! Shut down when done: the toolkit's settings form on one page, with the method, the switch
//! that arms it and the countdown under it, and Abort while it is armed. The countdown itself
//! is the core's [`Countdown`]; the window ticks it with each snapshot.

use std::time::Instant;

use mdnews_core::shutdown::{Countdown, COUNTDOWN_SECS};
use mdshared_ui::settings::{Form, Outcome, Row, Value};

/// The setting's values, in the order the drop-down shows them.
pub const METHODS: [&str; 4] = ["Shutdown Windows", "Hibernate", "Sleep", "Exit"];
const METHOD: u32 = 1;
const ARMED: u32 = 2;
const ABORT: u32 = 9;

/// The drop-down's words for each method.
fn labels() -> [&'static str; 4] {
    if cfg!(windows) {
        ["Shut down Windows", "Hibernate", "Sleep", "Exit mdnews"]
    } else {
        ["Shut down the computer", "Hibernate", "Sleep", "Exit mdnews"]
    }
}

pub fn method_index(method: &str) -> usize {
    METHODS.iter().position(|m| m.eq_ignore_ascii_case(method.trim())).unwrap_or(3)
}

/// The line under the switch.
pub fn status(countdown: &Countdown, method: usize, now: Instant) -> String {
    match countdown.remaining(now) {
        Some(secs) => format!("{} in {secs} s", labels()[method]),
        None if countdown.armed => "Waiting for every collection to finish".into(),
        None => format!("After the last collection, mdnews waits {COUNTDOWN_SECS} seconds, then runs the method above."),
    }
}

pub struct Power {
    pub form: Form,
    method: usize,
    shown: (bool, String),
}

/// What the window does with an outcome.
#[derive(Debug, PartialEq)]
pub enum PowerAct {
    None,
    Redraw,
    Closed,
    Method(&'static str),
    Arm(bool),
    Abort,
}

impl Power {
    pub fn open(method: &str, countdown: &Countdown, now: Instant) -> Power {
        let method = method_index(method);
        let mut p = Power { form: Form::new("Shut down when done", Vec::new()).single_page(), method, shown: (false, String::new()) };
        p.sync(countdown, now);
        p
    }

    fn rows(&self, armed: bool, status: &str) -> Vec<Row> {
        vec![
            Row::choice(METHOD, "When everything is done", &labels(), self.method),
            Row::toggle(ARMED, "Run it when all collections finish", armed).help(status),
        ]
    }

    /// Shows the countdown as it stands: the switch, its line and Abort.
    pub fn sync(&mut self, countdown: &Countdown, now: Instant) {
        let shown = (countdown.armed, status(countdown, self.method, now));
        if shown == self.shown {
            return;
        }
        self.form.set_rows(self.rows(shown.0, &shown.1));
        self.form.set_footer_action(countdown.armed.then(|| (ABORT, "Abort".to_string())));
        self.shown = shown;
    }

    pub fn outcome(&mut self, out: Outcome) -> PowerAct {
        match out {
            Outcome::Closed => PowerAct::Closed,
            Outcome::Changed { id: METHOD, value: Value::Choice(i) } => {
                self.method = i.min(3);
                self.shown.1.clear();
                PowerAct::Method(METHODS[self.method])
            }
            Outcome::Changed { id: ARMED, value: Value::Bool(on) } => PowerAct::Arm(on),
            Outcome::Action(ABORT) => PowerAct::Abort,
            Outcome::None | Outcome::Unused => PowerAct::None,
            _ => PowerAct::Redraw,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_read_from_the_setting_and_unknown_is_exit() {
        assert_eq!(method_index("Shutdown Windows"), 0);
        assert_eq!(method_index("sleep"), 2);
        assert_eq!(method_index(""), 3);
    }

    #[test]
    fn the_line_follows_the_countdown() {
        let now = Instant::now();
        let mut c = Countdown::default();
        assert!(status(&c, 3, now).contains("waits"));
        c.armed = true;
        assert_eq!(status(&c, 3, now), "Waiting for every collection to finish");
        c.until = Some(now + std::time::Duration::from_secs(COUNTDOWN_SECS));
        assert_eq!(status(&c, 3, now), format!("Exit mdnews in {COUNTDOWN_SECS} s"));
    }

    #[test]
    fn the_switch_and_abort_come_back_as_acts() {
        let now = Instant::now();
        let mut p = Power::open("Exit", &Countdown::default(), now);
        assert_eq!(p.outcome(Outcome::Changed { id: ARMED, value: Value::Bool(true) }), PowerAct::Arm(true));
        assert_eq!(p.outcome(Outcome::Changed { id: METHOD, value: Value::Choice(2) }), PowerAct::Method("Sleep"));
        assert_eq!(p.outcome(Outcome::Action(ABORT)), PowerAct::Abort);
        assert_eq!(p.outcome(Outcome::Closed), PowerAct::Closed);
    }
}
