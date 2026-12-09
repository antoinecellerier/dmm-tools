//! The one line a capture rewrites while it reads the meter.
//!
//! A slow mode can take many seconds to settle and sample with nothing new on
//! screen. The line ticks per reading rather than on a timer, so it stops if
//! the meter does, and it is cleared afterwards, leaving the scrollback as it
//! would be without it.

use super::SampleData;
use super::input::Input;
use console::{Term, style};
use dmm_lib::measurement::Measurement;
use dmm_shared::tr;

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

pub(super) struct Progress {
    /// `None` on a piped run, which keeps its plain output, and in tests,
    /// where `Term` would write past the test harness's capture.
    term: Option<Term>,
    frames: usize,
    drawn: bool,
}

impl Progress {
    pub(super) fn new(input: &Input) -> Self {
        Progress {
            term: (input.is_tty() && !cfg!(test)).then(Term::stderr),
            frames: 0,
            drawn: false,
        }
    }

    /// A reading arrived while the run watches the meter.
    pub(super) fn waiting(&mut self, m: &Measurement) {
        self.tick(m, |reading, frame| {
            tr!(
                crate::l10n::get(),
                "capture-progress-watching",
                reading = reading,
                frame = frame,
            )
            .into_owned()
        });
    }

    /// Reading `done` of the step's `total` arrived.
    pub(super) fn reading(&mut self, done: usize, total: usize, m: &Measurement) {
        self.tick(m, |reading, _| {
            tr!(
                crate::l10n::get(),
                "capture-progress-reading",
                done = done,
                total = total,
                reading = reading,
            )
            .into_owned()
        });
    }

    fn tick(&mut self, m: &Measurement, text: impl FnOnce(String, usize) -> String) {
        let Some(term) = &self.term else { return };
        self.frames += 1;
        let spinner = SPINNER[self.frames % SPINNER.len()];
        let text = text(SampleData::from_measurement(m).summary(), self.frames);
        let line = format!("  {spinner} {text}");
        let line = fit(&line, term.size().1);
        // The cursor goes back to the line's start, so a frame error or a
        // library warning printed meanwhile writes over the line instead of
        // running on after it. The line is decoration: a failed write must
        // not end the run.
        let _ = term.clear_line();
        let _ = term.write_str(&format!("{}\r", style(line).dim()));
        self.drawn = true;
    }

    /// Take the line off the screen, before printing something that stays.
    pub(super) fn clear(&mut self) {
        if let (Some(term), true) = (&self.term, self.drawn) {
            let _ = term.clear_line();
        }
        self.drawn = false;
    }
}

/// `line` cut to a terminal `columns` wide, one column short: a line that
/// fills the last column wraps on some terminals, and `clear_line` then
/// misses its first row. A terminal of one column has room for nothing.
fn fit(line: &str, columns: u16) -> std::borrow::Cow<'_, str> {
    match usize::from(columns).saturating_sub(1) {
        // `truncate_str` keeps its `…` even at no width.
        0 => std::borrow::Cow::Borrowed(""),
        width => console::truncate_str(line, width, "…"),
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line never reaches the terminal's last column.
    #[test]
    fn the_line_stops_short_of_the_last_column() {
        let full = "  ⠋ reading 3 of 10: 1.6109 V";
        let columns = full.chars().count() as u16;
        assert_eq!(fit(full, columns + 1), full, "it fits");
        let cut = fit(full, columns);
        assert_eq!(console::measure_text_width(&cut), usize::from(columns) - 1);
        assert!(cut.ends_with('…'), "{cut}");
        assert_eq!(fit(full, 1), "", "no room at all");
        assert_eq!(fit(full, 0), "");
    }
}
