use std::borrow::Cow;

use dmm_lib::flags::StatusFlags;
use dmm_lib::protocol::{MeterKey, command};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Ui};

use super::meter_buttons::{self, MeterRow};
use crate::app::{App, PANEL_TEXT_SIZE, Sizing};
use crate::layout::{
    AsNode as _, Button, Len, Node, Part, Text, button, em, filler, parts, pt, row, rule, space,
    text, wrap,
};

/// A context key's tooltip: a press of the key, or the key's own words when
/// that wouldn't be true.
fn context_key_hover(l10n: &Localizer, key: &MeterKey) -> String {
    match key.hover {
        Some(hover) => l10n.label(TextKind::KeyHover, hover).into_owned(),
        None => tr!(
            l10n,
            "remote-press-key",
            key = l10n.label(TextKind::Key, key.label)
        )
        .into_owned(),
    }
}

/// A shared button's tooltip: the model's own where the generic one isn't true
/// of it.
fn shared_hover<'a>(
    l10n: &'a Localizer,
    keys: &dmm_lib::protocol::MeterKeys,
    command: &str,
    generic: Cow<'a, str>,
) -> Cow<'a, str> {
    match keys.button_hover(command) {
        Some(hover) => l10n.label(TextKind::KeyHover, hover),
        None => generic,
    }
}

/// A shared button's generic tooltip; the flag is whether the model has the
/// × that leaves the button's mode.
type GenericHover = for<'a> fn(&'a Localizer, bool) -> Cow<'a, str>;

/// One of the buttons every family names alike ([`command`]).
pub(in crate::app) struct SharedButton {
    pub(in crate::app) command: &'static str,
    /// The generic word, shown unless the model has its own
    /// ([`MeterKeys::button_label`]).
    pub(in crate::app) label: &'static str,
    /// The command of the "x" that leaves the button's state.
    pub(in crate::app) exit: Option<&'static str>,
    /// Whether a reading's flags light the button; `None` for a button with
    /// no state to show.
    pub(in crate::app) lit: Option<fn(&StatusFlags) -> bool>,
    /// What multimeters generally do on the button; a model it isn't true
    /// of says so in its `ButtonLabel`.
    pub(in crate::app) hover: GenericHover,
}

/// MAX/MIN's generic tooltip: it promises the × only on a model that has one.
fn min_max_hover(l10n: &Localizer, has_exit: bool) -> Cow<'_, str> {
    if has_exit {
        tr!(l10n, "remote-min-max-exit.hover")
    } else {
        tr!(l10n, "remote-min-max-no-exit.hover")
    }
}

/// PEAK's generic tooltip, as [`min_max_hover`]'s.
fn peak_hover(l10n: &Localizer, has_exit: bool) -> Cow<'_, str> {
    if has_exit {
        tr!(l10n, "remote-peak.hover")
    } else {
        tr!(l10n, "remote-peak-no-exit.hover")
    }
}

/// The shared buttons in the order the row draws them: the ones that light
/// with their state, then SELECT and LIGHT. The MAX/MIN word puts MAX first,
/// as on the meters with no label of their own.
///
/// A press is the key's short press, which on MAX/MIN and Peak cycles on
/// most meters and never exits there, and on the Voltcraft meters' REL sets
/// a new zero. The "x" joined to the button exits the mode (like the real
/// device's long-press).
pub(in crate::app) static SHARED: [SharedButton; 8] = [
    SharedButton {
        command: command::HOLD,
        label: "HOLD",
        exit: None,
        lit: Some(|f| f.hold),
        hover: |l10n, _| tr!(l10n, "remote-hold.hover"),
    },
    SharedButton {
        command: command::REL,
        label: "REL",
        exit: Some(command::EXIT_REL),
        lit: Some(|f| f.rel),
        hover: |l10n, _| tr!(l10n, "remote-rel.hover"),
    },
    SharedButton {
        command: command::RANGE,
        label: "RANGE",
        exit: None,
        lit: Some(|f| !f.auto_range),
        hover: |l10n, _| tr!(l10n, "remote-range.hover"),
    },
    SharedButton {
        command: command::AUTO,
        label: "AUTO",
        exit: None,
        lit: Some(|f| f.auto_range),
        hover: |l10n, _| tr!(l10n, "remote-auto.hover"),
    },
    SharedButton {
        command: command::MINMAX,
        label: "MAX/MIN",
        exit: Some(command::EXIT_MINMAX),
        lit: Some(|f| f.min || f.max || f.avg),
        hover: min_max_hover,
    },
    SharedButton {
        command: command::PEAK,
        label: "PEAK",
        exit: Some(command::EXIT_PEAK),
        lit: Some(|f| f.peak_min || f.peak_max),
        hover: peak_hover,
    },
    SharedButton {
        command: command::SELECT,
        label: "SELECT",
        exit: None,
        lit: None,
        hover: |l10n, _| tr!(l10n, "remote-select.hover"),
    },
    SharedButton {
        command: command::LIGHT,
        label: "LIGHT",
        exit: None,
        lit: None,
        hover: |l10n, _| tr!(l10n, "remote-light.hover"),
    },
];

/// The caret of what is folded and of what is open.
const FOLDED: &str = "\u{25B8}";
const OPEN: &str = "\u{25BE}";

/// The caret of what is folded, or `open`.
pub(in crate::app) fn caret(open: bool) -> &'static str {
    if open { OPEN } else { FOLDED }
}

/// The corners of a button and of the one `joined` to it, drawn as one shape:
/// square where they meet across [`SPLIT_GAP`].
pub(in crate::app) fn split_corners(
    ui: &Ui,
    joined: bool,
) -> (egui::CornerRadius, egui::CornerRadius) {
    let r = ui.visuals().widgets.inactive.corner_radius;
    if joined {
        (
            egui::CornerRadius { ne: 0, se: 0, ..r },
            egui::CornerRadius { nw: 0, sw: 0, ..r },
        )
    } else {
        (r, r)
    }
}

/// One of the app's own chips beside the meter's buttons (**Scale**,
/// **Alarm**): a body that switches the feature on or off, joined to a caret
/// that shows or hides its row of fields.
///
/// The body does the same in every layout; the big meter, which has no
/// room for the row, leaves the caret out.
pub(in crate::app) struct SplitChip<'a> {
    pub(in crate::app) name: Cow<'a, str>,
    /// In force: the chip's fill.
    pub(in crate::app) active: bool,
    /// There are values to switch on, or it is on: else the body opens the
    /// row instead, or with no row to open it is greyed out.
    pub(in crate::app) ready: bool,
    /// Whether the row is open; `None` where there is no row (the big meter).
    pub(in crate::app) open: Option<bool>,
    /// The body's hover text.
    pub(in crate::app) hover: Cow<'a, str>,
    /// The caret's name for a screen reader: "Scale settings".
    pub(in crate::app) fields_name: Cow<'a, str>,
    /// The caret's hover text: what the fields take.
    pub(in crate::app) fields_hover: Cow<'a, str>,
    /// The greyed body's hover: where the row can be opened.
    pub(in crate::app) unready_hover: String,
    /// Switches the feature on or off.
    pub(in crate::app) switch: fn(&mut App),
    /// Shows or hides the row.
    pub(in crate::app) unfold: fn(&mut App),
}

impl SplitChip<'_> {
    /// Spoken as two controls: the body by its name, `active` as selected,
    /// and the caret by its `fields_name`, expanded or collapsed.
    fn node(self, ui: &Ui, size: Len) -> Node {
        let usable = self.ready || self.open.is_some();
        let hover = if usable {
            self.hover
        } else {
            self.unready_hover.into()
        };
        let face = text(self.name.as_ref(), size).hover(hover);
        let switch = self.switch;
        let body = button((self.name.as_ref(), "chip"), face, move |app, _| {
            switch(app)
        })
        .selected(self.active)
        .enabled(usable);
        let Some(open) = self.open else {
            return body.into();
        };
        let face = text(caret(open), size).hover(self.fields_hover);
        let unfold = self.unfold;
        let caret = button((self.name.as_ref(), "caret"), face, move |app, _| {
            unfold(app)
        })
        .selected(self.active)
        .a11y_label(self.fields_name)
        .expanded(open);
        joined(ui, body, caret)
    }
}

/// `body` with `tail` at its end, a sign alone and as large as a finger needs,
/// drawn as one shape; the two stay on one line.
pub(in crate::app) fn joined(ui: &Ui, body: Button, tail: Button) -> Node {
    let (left, right) = split_corners(ui, true);
    let least = Sizing::of(ui.ctx()).glyph();
    let tail = tail.corners(right).min_size(least);
    // As wide whatever the size of its text.
    let tail = tail.with_room_for(space(least.x, 0.0));
    row![body.corners(left), tail].gap(pt(split_gap(ui)))
}

/// The hairline between a split chip's body and its caret, and between a
/// MAX/MIN or PEAK button and its "x".
const SPLIT_GAP: f32 = 1.0;
/// The gap between a split chip's halves at the density in force: under
/// Touch wide enough that the two read as two targets for a finger.
pub(in crate::app) fn split_gap(ui: &Ui) -> f32 {
    Sizing::of(ui.ctx()).split(SPLIT_GAP)
}

impl App {
    /// The meter's buttons, with the **Scale** and **Alarm** chips on the end
    /// of their last line when they fit and on a line of their own otherwise,
    /// and with `toggle` the big meter's at the end of that line.
    pub(in crate::app) fn remote_controls(&self, ui: &Ui, size: Len, toggle: bool) -> Node {
        let gap = Sizing::of(ui.ctx()).gap(3.0);
        let gap = em(size.em * gap / PANEL_TEXT_SIZE, gap);
        let line_gap = pt(ui.spacing().item_spacing.y);
        let scale = self.scale_chip(ui.ctx()).node(ui, size);
        let alarm = self.alarm_chip(ui.ctx()).node(ui, size);
        let chips = if toggle {
            // Together on a line, unless the column is too narrow even for
            // one of their own.
            let toggle = row![filler(), self.big_meter_toggle(ui)];
            wrap![scale, alarm, toggle].line_gap(line_gap).last_fills()
        } else {
            row![scale, alarm]
        };
        // Scale and Alarm, set apart by a rule: they change nothing on
        // the meter, and sitting them among the buttons with no
        // boundary would suggest the meter knows about the factor or
        // the limits. On a line of their own the line break is the boundary.
        let apart = rule(ui.spacing().interact_size.y).beside(size);
        wrap![self.meter_controls(ui, size), chips.gap(gap).led_by(apart),]
            .gap(gap)
            .line_gap(line_gap)
            .last_fills()
    }

    /// The meter's buttons, while there are some to offer
    /// ([`App::meter_row`]). Without, the app's chips are still drawn, so an
    /// active scale or alarm can be turned off while disconnected.
    ///
    /// Which buttons there are, which "x" and which keys the reading brings,
    /// and what a click sends are the row's answers (`MeterRow::press`), the
    /// ones a key bound to a button gets.
    fn meter_controls(&self, ui: &Ui, size: Len) -> Option<Vec<Part>> {
        let row = &self.meter_row().ok()?;
        let shared = |shared| self.shared_button(ui, row, shared, size);
        let context = |key| self.context_button(ui, row, key, size);
        Some(parts![
            SHARED.iter().map(shared).collect::<Vec<_>>(),
            // Last, as they come and go with the mode: a SELECT press that
            // brings one in leaves SELECT where it was, for the next press.
            row.buttons
                .keys
                .context
                .iter()
                .map(context)
                .collect::<Vec<_>>(),
        ])
    }

    /// A button most meters have, joined with the "x" that ends what it
    /// starts, which alone on a line would read as belonging to nothing.
    fn shared_button(
        &self,
        ui: &Ui,
        row: &MeterRow<'_>,
        shared: &SharedButton,
        size: Len,
    ) -> Option<Node> {
        let l10n = self.l10n.as_ref();
        let sends = row.press(shared.command).ok()?;
        let label = row.buttons.shown(shared);
        let has_exit = shared.exit.is_some_and(|exit| row.buttons.has(exit));
        let hover = (shared.hover)(l10n, has_exit);
        let hover = shared_hover(l10n, &row.buttons.keys, sends, hover);
        let body = self.press_button(ui, shared.command, sends, text(label, size), hover);
        let body = match shared.lit {
            Some(lit) => body.selected(lit(&row.reading.flags)),
            None => body,
        };
        let exit = shared.exit;
        let Some((exit, sends)) = exit.and_then(|exit| Some((exit, row.press(exit).ok()?))) else {
            return Some(body.into());
        };
        let hover = tr!(l10n, "remote-exit.hover", mode = label);
        let x = self
            .press_button(ui, exit, sends, text("x", size), hover)
            .a11y_label(tr!(l10n, "remote-exit.a11y", mode = label))
            .filled();
        Some(joined(ui, body, x))
    }

    /// One of the meter's context keys (ZOTEK's ZERO in capacitance, the
    /// 121GW's 1kHz in AC, OWON's Hz/Duty, Inrush and the rest, the CM2100B's
    /// ZERO, the UT61+'s Hz/%, the UT181A's SAVE), only while the reading is
    /// one it applies to.
    fn context_button(
        &self,
        ui: &Ui,
        row: &MeterRow<'_>,
        key: &'static MeterKey,
        size: Len,
    ) -> Option<Button> {
        let button = meter_buttons::Button::Context(key);
        let word = self.l10n.label(TextKind::Key, key.label);
        let hover = context_key_hover(&self.l10n, key).into();
        button.applies(row.reading).then(|| {
            let sends = button.command();
            let body = self.press_button(ui, key.command, sends, text(word, size), hover);
            match row.buttons.keys.lit_by(key.command) {
                Some(flag) => body.selected(row.reading.flags.get(flag)),
                None => body,
            }
        })
    }

    /// A button that `sends` a command to the meter, with the keys bound to
    /// `command` in its hover.
    fn press_button(
        &self,
        ui: &Ui,
        command: &'static str,
        sends: &'static str,
        face: Text,
        hover: Cow<'_, str>,
    ) -> Button {
        let bound = self.meter_button_keys(ui.ctx(), command);
        let face = face.hover(self.l10n.with_keys(hover, &bound));
        button(("meter", command), face, move |app, _| {
            app.send_command(sends)
        })
    }
}

#[cfg(test)]
mod tests;
