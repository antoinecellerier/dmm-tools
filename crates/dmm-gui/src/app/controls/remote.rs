use std::borrow::Cow;

use dmm_lib::flags::StatusFlags;
use dmm_lib::protocol::command;
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, RichText, Ui};

use super::meter_buttons;
use crate::app::{App, Sizing};
use crate::layout::{
    Button, Draw, Kept, Len, Measure, Node, Slot, button, em, least, nothing, pt, row, rule, text,
    wrap, wrap_led,
};
use crate::text_marks::{MarkStyle, show_judged};

/// A context key's tooltip: a press of the key, or the key's own words when
/// that wouldn't be true.
fn context_key_hover(l10n: &Localizer, key: &dmm_lib::protocol::MeterKey) -> String {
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

/// The caret a row chip ends with: folded, and open.
const FOLDED: &str = "\u{25B8}";
const OPEN: &str = "\u{25BE}";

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
        let caret = if open { OPEN } else { FOLDED };
        let face = text(caret, size).hover(self.fields_hover);
        let unfold = self.unfold;
        let caret = button((self.name.as_ref(), "caret"), face, move |app, _| {
            unfold(app)
        })
        .selected(self.active)
        .min_size(Sizing::of(ui.ctx()).glyph())
        .a11y_label(self.fields_name)
        .expanded(open);
        joined(ui, body, caret)
    }
}

/// `body` with `tail` at its end, drawn as one shape; the two stay on one line.
fn joined(ui: &Ui, body: Button, tail: Button) -> Node {
    let (left, right) = split_corners(ui, true);
    let pair = vec![body.corners(left).into(), tail.corners(right).into()];
    row(pair).gap(pt(split_gap(ui)))
}

/// Text size of the buttons and of the rows of fields, in points before zoom.
pub(in crate::app) const FONT_SIZE: f32 = 12.0;

/// The hairline between a split chip's body and its caret, and between a
/// MAX/MIN or PEAK button and its "x".
const SPLIT_GAP: f32 = 1.0;
/// The gap between a split chip's halves at the density in force: under
/// Touch wide enough that the two read as two targets for a finger.
pub(in crate::app) fn split_gap(ui: &Ui) -> f32 {
    Sizing::of(ui.ctx()).split(SPLIT_GAP)
}

/// Width of each field in a split chip's row, in points before zoom.
const FIELD_WIDTH: f32 = 50.0;

/// What marks an entry, and why ([`crate::text_marks`]).
type Judge = Box<dyn Fn(&App, &str) -> Option<(MarkStyle, String)>>;

/// One field in a split chip's row (**Scale**'s factor, **Alarm**'s limits),
/// its entry marked when it won't be used as typed.
pub(in crate::app) struct RowField {
    /// The field's own id. Fixed rather than counted from the widgets
    /// before it, which can change while the soft keyboard comes up: a
    /// field whose id moved loses the focus, and the keyboard with it.
    pub(in crate::app) id: &'static str,
    /// The caption before the field ("Low", "×").
    pub(in crate::app) caption: String,
    /// The placeholder while the field is empty.
    pub(in crate::app) hint: String,
    /// Put the caret in it this frame.
    pub(in crate::app) focus: bool,
    /// The hover text, before the line saying why the entry is marked.
    pub(in crate::app) hover: Option<String>,
    /// What is typed so far, and where it is kept.
    pub(in crate::app) typed: String,
    pub(in crate::app) draft: fn(&mut App) -> &mut String,
    pub(in crate::app) judge: Judge,
    /// What Enter does.
    ///
    /// Enter, never `.changed()`: a value taken per keystroke would rescale the
    /// readings, or raise an alarm at 1, on the way to typing 12.
    pub(in crate::app) apply: fn(&mut App),
    /// The size of its text.
    pub(in crate::app) size: f32,
}

impl RowField {
    /// The field behind its caption: a caption left at the end of a line reads
    /// as labelling nothing.
    pub(in crate::app) fn captioned(self, gap: f32) -> Node {
        let caption = text(&*self.caption, pt(self.size));
        row(vec![caption.into(), Node::from(self).into()])
            .gap(pt(gap))
            .align(crate::layout::Align::Center)
    }

    fn font(&self) -> egui::FontId {
        egui::FontId::proportional(self.size)
    }

    /// Wider for what is typed, a limit with its unit ("4980 mV"), so the
    /// field shows all of it, an em to spare for the caret.
    fn width(&self, ui: &Ui) -> f32 {
        let least = FIELD_WIDTH * self.size / FONT_SIZE;
        let typed = least_width(ui, &self.typed, self.size);
        (typed + self.size).clamp(least, 3.0 * least)
    }
}

fn least_width(ui: &Ui, words: &str, size: f32) -> f32 {
    let words: Node = text(words, pt(size)).into();
    least(ui, &words, 0.0, &Kept::default()).w
}

impl From<RowField> for Node {
    fn from(field: RowField) -> Self {
        crate::layout::piece(field)
    }
}

impl Draw for RowField {
    fn measure(&self, ui: &Ui) -> Measure {
        let padding = ui.spacing().button_padding;
        let row = ui.fonts_mut(|f| f.row_height(&self.font()));
        let high = (row + 2.0 * padding.y).max(ui.spacing().interact_size.y);
        // The width a text edit is asked for has its margin in it.
        Measure::fixed(self.width(ui), high)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let font = self.font();
        let hint = RichText::new(&*self.hint).font(font.clone());
        let width = self.width(at.ui);
        // As the buttons it stands beside, a finger's height under Touch.
        let padding = at.ui.spacing().button_padding;
        let error = app
            .settings
            .theme_colors(at.ui.visuals().dark_mode)
            .status_error();
        let mut typed = std::mem::take((self.draft)(app));
        let (output, why) = show_judged(
            at.ui,
            &mut typed,
            |edit| {
                edit.id(egui::Id::unique(self.id))
                    .desired_width(width)
                    .margin(padding)
                    .font(font.clone())
                    .hint_text(hint)
            },
            &font,
            error,
            &|entry| (self.judge)(app, entry),
        );
        *(self.draft)(app) = typed;
        let mut resp = output.response.response;
        if self.focus {
            resp.request_focus();
            app.transform_editor.focus = false;
            app.alarm_editor.focus = false;
        }
        let hover: Vec<&str> = self
            .hover
            .as_deref()
            .into_iter()
            .chain(why.as_deref())
            .collect();
        if !hover.is_empty() {
            resp = resp.on_hover_text(hover.join("\n"));
        }
        // egui's own focused frame is invisible under a pinned Accent; the ring
        // is the field's only keyboard cue then.
        crate::a11y::paint_focus_ring(at.ui, &resp);
        if resp.lost_focus() && at.ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            (self.apply)(app);
        }
    }
}

impl App {
    /// The meter's buttons, with the **Scale** and **Alarm** chips on the end
    /// of their last line when they fit and on a line of their own otherwise,
    /// and with `toggle` the big meter's at the end of that line.
    pub(in crate::app) fn remote_controls(&self, ui: &Ui, size: Len, toggle: bool) -> Node {
        let gap = Sizing::of(ui.ctx()).gap(3.0);
        let gap = em(size.em * gap / FONT_SIZE, gap);
        let buttons = self.meter_controls(ui, size);
        let line_gap = pt(ui.spacing().item_spacing.y);
        let mut chips = vec![
            self.scale_chip(ui.ctx()).node(ui, size),
            self.alarm_chip(ui.ctx()).node(ui, size),
        ];
        if toggle {
            let at_the_end = vec![nothing().grow(1.0), self.big_meter_toggle(ui).into()];
            chips.push(row(at_the_end));
        }
        let chips = if toggle {
            // Together on a line, unless the column is too narrow even for
            // one of their own.
            wrap(chips).gap(gap).line_gap(line_gap).last_fills()
        } else {
            row(chips.into_iter().map(Into::into).collect()).gap(gap)
        };
        // Scale and Alarm, set apart by a rule: they change nothing on
        // the meter, and sitting them among the buttons with no
        // boundary would suggest the meter knows about the factor or
        // the limits. On a line of their own the line break is the boundary.
        let high = ui.spacing().interact_size.y;
        let apart = (!buttons.is_empty()).then(|| rule(high).beside(size).into());
        let mut items: Vec<(Option<Node>, Node)> =
            buttons.into_iter().map(|button| (None, button)).collect();
        items.push((apart, chips));
        wrap_led(items).gap(gap).line_gap(line_gap).last_fills()
    }

    /// The meter's buttons, while there are some to offer
    /// ([`App::meter_row`]). Without, the app's chips are still drawn, so an
    /// active scale or alarm can be turned off while disconnected.
    ///
    /// Which buttons there are, which "x" and which keys the reading brings,
    /// and what a click sends are the row's answers (`MeterRow::press`), the
    /// ones a key bound to a button gets.
    fn meter_controls(&self, ui: &Ui, size: Len) -> Vec<Node> {
        let Ok(row) = self.meter_row() else {
            return Vec::new();
        };
        let l10n = self.l10n.as_ref();
        let keys = row.buttons.keys;
        let press =
            |command: &'static str, sends: &'static str, word: &str, hover: Cow<'_, str>| {
                let bound = self.meter_button_keys(ui.ctx(), command);
                let face = text(word, size).hover(l10n.with_keys(hover, &bound));
                button(("meter", command), face, move |app, _| {
                    app.send_command(sends)
                })
            };

        let mut out: Vec<Node> = Vec::new();
        for shared in &SHARED {
            let Ok(cmd) = row.press(shared.command) else {
                continue;
            };
            let label = row.buttons.shown(shared);
            let has_exit = shared.exit.is_some_and(|exit| row.buttons.has(exit));
            let hover = shared_hover(l10n, &keys, cmd, (shared.hover)(l10n, has_exit));
            let mut body = press(shared.command, cmd, label, hover);
            if let Some(lit) = shared.lit {
                body = body.selected(lit(&row.reading.flags));
            }
            let exit = shared
                .exit
                .and_then(|exit| Some((exit, row.press(exit).ok()?)));
            out.push(match exit {
                None => body.into(),
                // A joined "x" alone on a line would read as belonging to
                // nothing.
                Some((exit, sends)) => {
                    let hover = tr!(l10n, "remote-exit.hover", mode = label);
                    let x = press(exit, sends, "x", hover)
                        .min_size(Sizing::of(ui.ctx()).glyph())
                        .a11y_label(tr!(l10n, "remote-exit.a11y", mode = label))
                        .filled();
                    joined(ui, body, x)
                }
            });
        }
        // The meter's context keys (ZOTEK's ZERO in capacitance, the
        // 121GW's 1kHz in AC, OWON's Hz/Duty, Inrush and the rest, the
        // CM2100B's ZERO, the UT61+'s Hz/%, the UT181A's SAVE), each only
        // while the reading is one it applies to. Last, as they come and
        // go with the mode: a SELECT press that brings one in leaves SELECT
        // where it was, for the next press.
        for key in keys.context {
            let key_button = meter_buttons::Button::Context(key);
            if key_button.applies(row.reading) {
                let word = l10n.label(TextKind::Key, key.label);
                let hover = context_key_hover(l10n, key).into();
                let mut body = press(key.command, key_button.command(), &word, hover);
                if let Some(flag) = keys.lit_by(key.command) {
                    body = body.selected(row.reading.flags.get(flag));
                }
                out.push(body.into());
            }
        }
        out
    }
}

/// The row of fields under the buttons: `items` are the fields, what else is
/// said between them, and its Apply and Off buttons.
pub(in crate::app) fn field_row(ui: &Ui, items: Vec<Node>, gap: f32) -> Node {
    wrap(items)
        .gap(pt(gap))
        .line_gap(pt(ui.spacing().item_spacing.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{
        a11y, click_frames, connected_app, connected_to, headless_frame, node_rect, test_app,
        to_rect,
    };
    use crate::layout::show_plain;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use dmm_lib::protocol::{DeviceFamily, DeviceProfile, registry};
    use std::collections::BTreeMap;

    /// A focused row field keeps its focus when more widgets come before it
    /// than last frame: a soft keyboard that shortens the window can lay
    /// the column out that way, and a field that lost its focus closed the
    /// keyboard as it opened.
    #[test]
    fn a_row_field_keeps_its_focus_when_the_layout_before_it_changes() {
        let ctx = crate::app::styled_context();
        let mut app = test_app();
        app.toggle_transform_editor();
        let mut frame = |before: usize| {
            headless_frame(&ctx, None, None, vec![], |ui| {
                for _ in 0..before {
                    ui.label("above");
                }
                let editor = app.transform_editor(ui).expect("open");
                show_plain(&mut app, ui, &editor);
            });
        };
        frame(1);
        frame(1);
        let focused = ctx.memory(|m| m.focused());
        assert!(focused.is_some(), "the field took the focus");
        frame(2);
        frame(2);
        assert_eq!(ctx.memory(|m| m.focused()), focused, "focus kept");
    }

    /// The fields and the buttons of the Scale and Alarm rows keep clear of
    /// each other by the density's gap, whatever lines the width breaks them in.
    #[test]
    fn the_rows_fields_keep_off_each_other() {
        let touch = crate::app::styled_context_touch();
        for ctx in [crate::app::styled_context(), touch] {
            ctx.enable_accesskit();
            for width in [180.0, 223.0, 400.0] {
                for open in [App::toggle_transform_editor, App::toggle_alarm_editor] {
                    let mut app = test_app();
                    open(&mut app);
                    let screen =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0));
                    let mut placed = Vec::new();
                    for _ in 0..2 {
                        placed.clear();
                        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                            let scale = app.transform_editor(ui);
                            let editor = scale.or(app.alarm_editor(ui)).expect("open");
                            show_plain(&mut app, ui, &editor);
                        });
                        let (nodes, _) = a11y(&out);
                        use egui::accesskit::Role::{Button, TextInput};
                        let nodes = nodes.iter().map(|(_, n)| n);
                        let nodes = nodes.filter(|n| [Button, TextInput].contains(&n.role()));
                        placed.extend(nodes.filter_map(|n| n.bounds()).map(to_rect));
                    }
                    assert!(placed.len() >= 4, "drawn: {placed:?}");
                    for (i, a) in placed.iter().enumerate() {
                        for b in &placed[i + 1..] {
                            // A finger's gap between two on a line.
                            let gap = Sizing::of(&ctx).gap(3.0) - 1.0;
                            let over = a.expand2(egui::vec2(gap, 0.0)).intersect(*b);
                            let clear = over.width() <= 0.0 || over.height() <= 0.0;
                            assert!(clear, "{a:?} over {b:?} at {width}");
                        }
                    }
                }
            }
        }
    }

    /// The carets draw from the bundled fonts, not as a box.
    #[test]
    fn the_carets_have_glyphs() {
        crate::app::test_support::assert_glyphs_drawn(
            egui::FontId::proportional(14.0),
            &[FOLDED, OPEN],
        );
    }

    /// The body with nothing typed opens the row to type in; with limits
    /// typed it switches the alarm on, and again off, the fields kept.
    #[test]
    fn the_alarm_body_switches_with_its_fields() {
        let mut app = test_app();
        app.toggle_alarm();
        assert!(app.alarm_editor.open && app.alarm.is_none());
        app.alarm_editor.open = false;
        app.alarm_editor.set_drafts("", "5");
        app.toggle_alarm();
        assert!(app.alarm.is_some() && !app.alarm_editor.open);
        app.toggle_alarm();
        assert!(app.alarm.is_none());
        assert!(
            app.alarm_chip(&crate::app::styled_context()).ready,
            "the limits are kept for the next click"
        );
    }

    #[test]
    fn the_scale_body_switches_with_its_fields() {
        let mut app = test_app();
        app.toggle_scale();
        assert!(app.transform_editor.open && app.transform.is_identity());
        app.transform_editor.scale = "100".to_string();
        app.toggle_scale();
        assert!(!app.transform.is_identity());
        app.toggle_scale();
        assert!(app.transform.is_identity());
        assert_eq!(app.transform_editor.scale, "100");
    }

    /// The big meter has no row: no caret, and nothing to switch on greys
    /// the body out rather than opening a row it can't show.
    #[test]
    fn the_big_meter_chips_have_no_caret() {
        let mut app = test_app();
        app.big_meter_mode = crate::app::BigMeterMode::Full;
        let ctx = crate::app::styled_context();
        let chip = app.alarm_chip(&ctx);
        assert_eq!((chip.open, chip.ready), (None, false));
        app.alarm_editor.set_drafts("3", "");
        assert!(app.alarm_chip(&ctx).ready);
    }

    /// The greyed chip names the way to a row: Ctrl+B out of the big meter,
    /// but with the graph and recording hidden in Settings, Ctrl+B only
    /// cycles big-meter views that have none.
    #[test]
    fn the_greyed_chip_names_the_way_to_its_row() {
        let mut app = test_app();
        app.big_meter_mode = crate::app::BigMeterMode::Full;
        let ctx = crate::app::styled_context();
        let chip = app.scale_chip(&ctx);
        assert!(
            chip.unready_hover.contains(&app.keymap.keys(
                crate::app::shortcuts::Shortcut::CycleBigMeter,
                &ctx,
                &crate::l10n::english()
            )),
            "{}",
            chip.unready_hover
        );
        app.big_meter_mode = crate::app::BigMeterMode::Off;
        app.settings.set_shown(crate::settings::Panel::Graph, false);
        app.settings
            .set_shown(crate::settings::Panel::Recording, false);
        let chip = app.scale_chip(&ctx);
        assert_eq!(chip.open, None);
        assert!(
            chip.unready_hover.contains("Settings"),
            "{}",
            chip.unready_hover
        );
    }

    /// One row under the chips: opening either closes the other.
    #[test]
    fn opening_a_row_closes_the_other() {
        let mut app = test_app();
        app.toggle_transform_editor();
        app.toggle_alarm_editor();
        assert!(app.alarm_editor.open && !app.transform_editor.open);
        app.toggle_transform_editor();
        assert!(app.transform_editor.open && !app.alarm_editor.open);
        app.toggle_transform_editor();
        assert!(!app.transform_editor.open && !app.alarm_editor.open);
    }

    /// Clicking a chip's caret opens its row with the cursor in the row's
    /// first field, in the scrolled reading column the window draws: the
    /// column's scroll-to-focus must not drop a focus the click gave.
    #[test]
    fn a_caret_opens_its_row_with_the_cursor_in_the_first_field() {
        for (caret, first_field) in [
            ("Scale settings", "Scale factor"),
            ("Alarm settings", "none"),
        ] {
            let mut app = connected_app(&["hold"], "V");
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let mut frame = |events| {
                let out = headless_frame(&ctx, None, None, events, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
                    });
                });
                a11y(&out)
            };
            let (nodes, _) = frame(vec![]);
            let at = node_rect(&nodes, |n| n.label() == Some(caret))
                .unwrap_or_else(|| panic!("{caret:?} is drawn"))
                .center();
            for events in click_frames(at, egui::PointerButton::Primary) {
                frame(events);
            }
            let (nodes, focus) = frame(vec![]);
            let focused = nodes
                .iter()
                .find(|(id, _)| Some(*id) == focus)
                .map(|(_, n)| (n.role(), n.placeholder().map(str::to_string)));
            assert_eq!(
                focused,
                Some((
                    egui::accesskit::Role::TextInput,
                    Some(first_field.to_string())
                )),
                "after a click on {caret:?}"
            );
        }
    }

    /// A context key offered in farads only.
    const ZERO_IN_FARADS: &[dmm_lib::protocol::MeterKey] = &[dmm_lib::protocol::MeterKey {
        command: "zero",
        label: "ZERO",
        in_words: false,
        hover: None,
        applies: |m| m.unit.ends_with('F'),
    }];

    /// The labels of the buttons the connected reading column draws for a
    /// reading in `unit`, on a meter with HOLD and [`ZERO_IN_FARADS`].
    fn chips_for(unit: &'static str) -> Vec<String> {
        let mut app = connected_app(&["hold", "zero"], unit);
        let meter = app.connection.meter.as_mut().expect("a connected meter");
        meter.meter_keys = dmm_lib::protocol::MeterKeys {
            context: ZERO_IN_FARADS,
            ..dmm_lib::protocol::MeterKeys::NONE
        };
        buttons_of(&mut app)
    }

    /// The labels of the buttons `app`'s reading column draws.
    fn buttons_of(app: &mut App) -> Vec<String> {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let out = headless_frame(&ctx, None, None, vec![], |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
            });
        });
        a11y(&out)
            .0
            .into_iter()
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
            .filter_map(|(_, n)| n.label().map(str::to_string))
            .collect()
    }

    /// A context key whose state the reading shows is lit with it, and says
    /// so to a screen reader; one that shows none is a plain button.
    #[test]
    fn a_context_key_lights_with_its_flag() {
        use egui::accesskit::Toggled;

        let mut app = connected_to("opendm40");
        for (on, toggled) in [(false, Toggled::False), (true, Toggled::True)] {
            let mut reading = Measurement::test_fixture(
                MeasuredValue::Normal(1.234),
                "W",
                StatusFlags {
                    at_load: on,
                    ..Default::default()
                },
            );
            // The power meter's: the key shows on its readings only.
            reading.mode_raw = 15;
            app.last_measurement = Some(reading);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let out = headless_frame(&ctx, None, None, vec![], |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
                });
            });
            let nodes = a11y(&out).0;
            let button = |label: &str| {
                let found = nodes.iter().find(|(_, n)| {
                    n.role() == egui::accesskit::Role::Button && n.label() == Some(label)
                });
                found
                    .unwrap_or_else(|| panic!("no {label} button"))
                    .1
                    .toggled()
            };
            assert_eq!(button("At load"), Some(toggled));
            assert_eq!(button("AutoHold"), None);
        }
    }

    /// What can be clicked in `app`'s single-line reading column, buttons and
    /// dropdowns, and its plain text.
    fn narrow_column(app: &mut App) -> (Vec<String>, Vec<String>) {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let out = headless_frame(&ctx, None, None, vec![], |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                app.show_column(ui, 0, crate::app::layout::ONE_COLUMN);
            });
        });
        let nodes = a11y(&out).0;
        use egui::accesskit::Role;
        let of = |roles: &[Role]| -> Vec<String> {
            nodes
                .iter()
                .filter(|(_, n)| roles.contains(&n.role()))
                .filter_map(|(_, n)| n.label().or(n.value()).map(str::to_string))
                .collect()
        };
        (of(&[Role::Button, Role::ComboBox]), of(&[Role::Label]))
    }

    /// A replay refuses every press, so it draws none of the meter's buttons or
    /// dropdowns: the mode and range stay as text where they were, and the
    /// app's chips stay. The contributor flag brings them back; a live meter
    /// never loses them.
    #[test]
    fn a_replay_draws_no_meter_controls_unless_asked() {
        use dmm_lib::protocol::{Choice, Setting};
        let choices = |n: &[(&'static str, bool)]| -> Vec<Choice> {
            n.iter()
                .enumerate()
                .map(|(id, &(label, current))| Choice {
                    id: id as u16,
                    label: label.into(),
                    current,
                })
                .collect()
        };
        let app_with_lists = || {
            let mut app = connected_to("ut61eplus");
            app.connection
                .choices
                .set(Setting::Mode, choices(&[("DC V", true), ("AC V", false)]));
            app.connection
                .choices
                .set(Setting::Range, choices(&[("Auto", true), ("22V", false)]));
            let reading = app.last_measurement.as_mut().expect("a reading");
            reading.mode = "DC V".into();
            reading.range_label = "22V".into();
            app
        };
        let has = |list: &[String], text: &str| list.iter().any(|l| l.contains(text));

        let (buttons, _) = narrow_column(&mut app_with_lists());
        assert!(has(&buttons, "HOLD"), "{buttons:?}");
        assert!(has(&buttons, "Range"), "{buttons:?}");

        let mut replay = app_with_lists();
        replay.source.replay = Some(crate::ReplaySource::fixture());
        let (buttons, labels) = narrow_column(&mut replay);
        for gone in ["HOLD", "Range", "Mode"] {
            assert!(!has(&buttons, gone), "{gone}: {buttons:?}");
        }
        for kept in ["Scale", "Alarm"] {
            assert!(has(&buttons, kept), "{kept}: {buttons:?}");
        }
        for text in ["22V", "DC V"] {
            assert!(has(&labels, text), "{text}: {labels:?}");
        }

        replay.source.replay = Some(crate::ReplaySource {
            draws_keys: true,
            asks_capture: false,
            ..crate::ReplaySource::fixture()
        });
        let (buttons, _) = narrow_column(&mut replay);
        assert!(has(&buttons, "HOLD"), "{buttons:?}");
        assert!(has(&buttons, "Range"), "{buttons:?}");
    }

    /// A model that names a shared button shows that instead of the generic
    /// word; the rest keep it.
    #[test]
    fn a_shared_button_shows_what_the_model_calls_it() {
        for (id, shown, absent) in [
            (
                "vc880",
                ["RANGE", "AUTO", "MAX/MIN/AVG", "SHIFT"].as_slice(),
                ["MAX/MIN", "SELECT"].as_slice(),
            ),
            (
                "vc890",
                &["RANGE", "AUTO", "MAX/MIN/AVG", "SHIFT"],
                &["MAX/MIN", "SELECT"],
            ),
            (
                "vc650bt",
                &["RANGE", "AUTO", "MAX/MIN/AVG", "SHIFT"],
                &["MAX/MIN", "SELECT"],
            ),
            (
                "121gw",
                &["RANGE", "MIN/MAX/AVG", "MODE"],
                &["MAX/MIN", "SELECT"],
            ),
            ("121gw", &["HOLD/AutoHOLD", "1ms PEAK"], &["HOLD", "PEAK"]),
            ("cms101", &["MAX/MIN", "SELECT", "HOLD"], &["MaxMin"]),
            ("ut61b+", &["MAX/MIN", "SELECT"], &["PEAK"]),
            ("ut161b", &["MAX/MIN", "SELECT"], &["PEAK"]),
            (
                "ut61eplus",
                &["MAX/MIN", "SELECT"],
                &["MIN/MAX", "MAX/MIN/AVG", "MODE"],
            ),
        ] {
            let buttons = buttons_of(&mut connected_to(id));
            for label in shown {
                assert!(buttons.iter().any(|b| b == label), "{id}: {buttons:?}");
            }
            for label in absent {
                assert!(!buttons.iter().any(|b| b == label), "{id}: {buttons:?}");
            }
        }
    }

    /// Scale, Alarm and the big meter's button stay inside the narrowest
    /// column, in the languages with the longest names for them too.
    #[test]
    fn the_chips_stay_in_a_narrow_column() {
        for language in dmm_shared::l10n::languages() {
            for touch in [false, true] {
                for width in (180..=420).step_by(20) {
                    let mut app = connected_to("ut61eplus");
                    app.l10n = crate::l10n::startup(language.id).into();
                    let (ctx, size) = if touch {
                        (crate::app::styled_context_touch(), "Touch")
                    } else {
                        (crate::app::styled_context(), "Compact")
                    };
                    ctx.enable_accesskit();
                    let screen = egui::vec2(width as f32, 900.0);
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, screen);
                    let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
                        });
                    });
                    for (_, node) in a11y(&out).0 {
                        let Some(rect) = node.bounds().map(crate::app::test_support::to_rect)
                        else {
                            continue;
                        };
                        assert!(
                            node.role() != egui::accesskit::Role::Button
                                || rect.right() <= screen.right(),
                            "{} {size} {width}: {:?} at {rect:?}",
                            language.id,
                            node.label()
                        );
                    }
                }
            }
        }
    }

    /// The × is one shape with its button, wherever the row wraps: on the
    /// button's line, a hairline from it.
    #[test]
    fn the_exit_button_stays_joined_to_its_button() {
        let rects = |width: f32| {
            let mut app = connected_to("121gw");
            app.last_measurement = Some(dmm_lib::measurement::Measurement::test_fixture(
                dmm_lib::measurement::MeasuredValue::Normal(1.234),
                "V",
                dmm_lib::flags::StatusFlags {
                    avg: true,
                    ..Default::default()
                },
            ));
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0));
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
                });
            });
            let (nodes, _) = a11y(&out);
            let exit = nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Exit MIN/MAX/AVG mode"));
            if let Some((_, exit)) = exit {
                assert_eq!(exit.toggled(), None, "the x is an action");
            }
            let rect = |label: &str| node_rect(&nodes, |n| n.label() == Some(label));
            (
                rect("MIN/MAX/AVG").expect("the button"),
                rect("Exit MIN/MAX/AVG mode"),
            )
        };
        for width in (200..=500).step_by(10) {
            let width = width as f32;
            let (body, exit) = rects(width);
            let exit = exit.unwrap_or_else(|| panic!("the x at {width}"));
            assert_eq!(body.min.y, exit.min.y, "the x wrapped at {width}");
            assert_eq!(body.height(), exit.height(), "at {width}");
            assert!(
                (exit.min.x - body.max.x - super::SPLIT_GAP).abs() < 0.5,
                "at {width}"
            );
        }
    }

    /// The × names the mode by the label beside it.
    #[test]
    fn the_exit_button_names_the_models_label() {
        let mut app = connected_to("vc880");
        app.last_measurement = Some(dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.234),
            "V",
            dmm_lib::flags::StatusFlags {
                avg: true,
                ..Default::default()
            },
        ));
        let buttons = buttons_of(&mut app);
        assert!(
            buttons.iter().any(|b| b == "Exit MAX/MIN/AVG mode"),
            "{buttons:?}"
        );
    }

    /// The Voltcraft meters leave REL only with a long press, so theirs has
    /// an x, on its line, while REL is on. The other OWON meters leave it
    /// with a second press.
    #[test]
    fn rel_has_an_x_only_where_a_long_press_leaves_it() {
        let rel_on = |id: &str| {
            let mut app = connected_to(id);
            app.last_measurement = Some(Measurement::test_fixture(
                MeasuredValue::Normal(1.234),
                "V",
                StatusFlags {
                    rel: true,
                    ..Default::default()
                },
            ));
            app
        };
        let exit = "Exit REL mode".to_string();
        for id in ["vc871", "vc891", "vc915", "vc925pv"] {
            assert!(!buttons_of(&mut connected_to(id)).contains(&exit), "{id}");
            assert!(buttons_of(&mut rel_on(id)).contains(&exit), "{id}");
        }
        for id in ["ow65b", "ow67b", "ow69b", "cms061", "b35t+", "ut61eplus"] {
            assert!(!buttons_of(&mut rel_on(id)).contains(&exit), "{id}");
        }
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut app = rel_on("vc915");
        let out = headless_frame(&ctx, None, None, vec![], |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
            });
        });
        let (nodes, _) = a11y(&out);
        let rect = |label: &str| node_rect(&nodes, |n| n.label() == Some(label)).expect(label);
        let (body, x) = (rect("REL"), rect("Exit REL mode"));
        assert_eq!(body.min.y, x.min.y);
        assert!((x.min.x - body.max.x - SPLIT_GAP).abs() < 0.5);
    }

    /// AVG is one of the states the MAX/MIN key steps through, so the
    /// button stays on in it and keeps its way out.
    #[test]
    fn min_max_stays_on_while_the_meter_shows_avg() {
        let mut app = connected_app(&["minmax", "exit_minmax"], "V");
        let exit = "Exit MAX/MIN mode".to_string();
        assert!(!buttons_of(&mut app).contains(&exit));
        app.last_measurement = Some(dmm_lib::measurement::Measurement::test_fixture(
            dmm_lib::measurement::MeasuredValue::Normal(1.234),
            "V",
            dmm_lib::flags::StatusFlags {
                avg: true,
                ..Default::default()
            },
        ));
        assert!(buttons_of(&mut app).contains(&exit));
    }

    /// A context key joins the meter's buttons only while it applies to the
    /// reading: ZERO in capacitance, and nowhere else.
    #[test]
    fn a_context_key_shows_only_while_it_applies() {
        let farads = chips_for("nF");
        assert!(farads.iter().any(|l| l == "HOLD"), "{farads:?}");
        assert!(farads.iter().any(|l| l == "ZERO"), "{farads:?}");
        let volts = chips_for("V");
        assert!(volts.iter().any(|l| l == "HOLD"), "{volts:?}");
        assert!(!volts.iter().any(|l| l == "ZERO"), "{volts:?}");
    }

    /// The UT61+'s Hz/% shows where the key does something: AC V, not DC V.
    #[test]
    fn the_hz_percent_key_follows_the_mode() {
        let at = |id: &str, mode_raw: u16| {
            let mut app = connected_to(id);
            let reading = app.last_measurement.as_mut().expect("a reading");
            reading.mode_raw = mode_raw;
            buttons_of(&mut app)
        };
        let (ac_v, dc_v) = (0x00, 0x02);
        let label = "Hz/%".to_string();
        for id in [
            "ut61eplus",
            "ut61b+",
            "ut61d+",
            "ut161b",
            "ut161d",
            "ut161e",
            "mock",
        ] {
            assert!(at(id, ac_v).contains(&label), "{id} in AC V");
            assert!(!at(id, dc_v).contains(&label), "{id} in DC V");
        }
        for id in ["ut60bt", "ut202bt"] {
            assert!(!at(id, ac_v).contains(&label), "{id} takes no select2");
        }
    }

    /// SELECT stays where it was when the mode it picks brings a key in, so a
    /// second press presses SELECT again.
    #[test]
    fn a_context_key_coming_in_leaves_select_where_it_was() {
        let select_at = |mode_raw: u16| {
            let mut app = connected_to("ut61eplus");
            let reading = app.last_measurement.as_mut().expect("a reading");
            reading.mode_raw = mode_raw;
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let out = headless_frame(&ctx, None, None, vec![], |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
                });
            });
            node_rect(&a11y(&out).0, |n| n.label() == Some("SELECT")).expect("SELECT")
        };
        let (dc_mv, ac_mv) = (0x03, 0x01);
        assert_eq!(select_at(dc_mv), select_at(ac_mv));
    }

    /// The UT181A's SAVE, whatever the reading, names what it does.
    #[test]
    fn the_ut181a_offers_save() {
        assert!(buttons_of(&mut connected_to("ut181a")).contains(&"SAVE".to_string()));
        let keys = connected_to("ut181a").connection.meter_keys();
        assert_eq!(
            super::context_key_hover(&crate::l10n::english(), &keys.context[0]),
            "Save the reading to the meter's memory"
        );
    }

    /// A tooltip promises the × only where the model has one, and the average
    /// only where the meter reports one: on every model, its own words or not.
    #[test]
    fn a_hover_promises_only_what_the_model_does() {
        let l10n = crate::l10n::english();
        type Generic = for<'a> fn(&'a Localizer, bool) -> Cow<'a, str>;
        fn rel_hover(l10n: &Localizer, _has_exit: bool) -> Cow<'_, str> {
            tr!(l10n, "remote-rel.hover")
        }
        let rows: [(&str, &str, Generic); 3] = [
            (command::REL, command::EXIT_REL, rel_hover),
            (command::MINMAX, command::EXIT_MINMAX, min_max_hover),
            (command::PEAK, command::EXIT_PEAK, peak_hover),
        ];
        for device in registry::DEVICES {
            let protocol = (device.new_protocol)();
            let profile = protocol.profile();
            let has = |command: &str| profile.supported_commands.contains(&command);
            for (cycle, exit, generic) in rows {
                if !has(cycle) {
                    continue;
                }
                let hover =
                    shared_hover(&l10n, &profile.meter_keys, cycle, generic(&l10n, has(exit)));
                assert_eq!(hover.contains('×'), has(exit), "{}: {hover}", device.id);
            }
        }
        let hover = |id: &str| {
            let keys = connected_to(id).connection.meter_keys();
            shared_hover(&l10n, &keys, command::MINMAX, min_max_hover(&l10n, true)).into_owned()
        };
        assert!(!hover("ut61eplus").contains("average"));
        assert!(hover("vc880").contains("average"));
        assert!(hover("121gw").contains("average"));
        assert!(hover("ut181a").contains("average"));
        assert!(!hover("ut181a").contains("cycle"));
        assert!(!hover("cms101").contains("cycle"));
        assert!(!hover("zt5566se").contains("cycle"));
        assert!(hover("zt300ab").contains("cycle"));
    }

    /// A context key's tooltip names the key to press, or says how the
    /// meter does it when no key carries its label.
    #[test]
    fn a_context_key_tooltip_says_how_the_meter_does_it() {
        assert_eq!(
            super::context_key_hover(&crate::l10n::english(), &ZERO_IN_FARADS[0]),
            "Press the meter's ZERO key"
        );
        let long_press = dmm_lib::protocol::MeterKey {
            hover: Some("Hold the meter's REL key"),
            ..ZERO_IN_FARADS[0]
        };
        assert_eq!(
            super::context_key_hover(&crate::l10n::english(), &long_press),
            "Hold the meter's REL key"
        );
    }

    /// What a family advertises that is no keypress on the meter, so no button
    /// presses it, and why.
    const NOT_A_BUTTON: &[(DeviceFamily, &str, &str)] = &[
        (
            DeviceFamily::Ut181a,
            "monitor",
            "SET_MONITOR switches the stream on, and goes out at open",
        ),
        (
            DeviceFamily::Ut171,
            "connect",
            "starts the stream, and goes out at open",
        ),
        (
            DeviceFamily::Ut171,
            "pause",
            "stops the stream the app reads",
        ),
    ];

    /// The × that leaves a mode, drawn only with its button and the mode on:
    /// the button's command, and the flags that light it.
    fn parent_of_exit(command: &str) -> Option<(&'static str, StatusFlags)> {
        match command {
            command::EXIT_REL => Some((
                command::REL,
                StatusFlags {
                    rel: true,
                    ..Default::default()
                },
            )),
            command::EXIT_MINMAX => Some((
                command::MINMAX,
                StatusFlags {
                    max: true,
                    ..Default::default()
                },
            )),
            command::EXIT_PEAK => Some((
                command::PEAK,
                StatusFlags {
                    peak_max: true,
                    ..Default::default()
                },
            )),
            _ => None,
        }
    }

    /// Every button drawn for `commands`, the app's own included.
    fn row_buttons_for(commands: &[&'static str], flags: StatusFlags) -> Vec<String> {
        let mut app = connected_app(commands, "V");
        app.last_measurement = Some(Measurement::test_fixture(
            MeasuredValue::Normal(1.234),
            "V",
            flags,
        ));
        buttons_of(&mut app)
    }

    /// Whether `key`'s `applies` holds for any reading: a context key that
    /// never applies is never drawn.
    fn applies_to_some_reading(key: &dmm_lib::protocol::MeterKey) -> bool {
        let units = ["V", "mV", "A", "mA", "F", "nF", "Hz", "%", "Ω", "°C"];
        (0..=u16::from(u8::MAX)).any(|mode_raw| {
            units.iter().any(|unit| {
                let mut reading = Measurement::test_fixture(
                    MeasuredValue::Normal(1.234),
                    unit,
                    StatusFlags::default(),
                );
                reading.mode_raw = mode_raw;
                (key.applies)(&reading)
            })
        })
    }

    /// Why `command`, advertised by `profile`, has no way onto the screen;
    /// `None` when it has one. `row_only` is what the row alone draws for a
    /// lone command, past the buttons it draws for none.
    fn gap(
        profile: &DeviceProfile,
        command: &'static str,
        row_only: &mut impl FnMut(&'static str) -> usize,
    ) -> Option<String> {
        let keys = profile.meter_keys;
        // A function key is drawn in the mode dropdown, unless the family also
        // offers mode choices: none that lists these keys does.
        if keys.functions.iter().any(|k| k.command == command) {
            return None;
        }
        if let Some(key) = keys.context.iter().find(|k| k.command == command) {
            return (!applies_to_some_reading(key)).then(|| "its key never applies".to_string());
        }
        if let Some((parent, flags)) = parent_of_exit(command) {
            if !profile.supported_commands.contains(&parent) {
                return Some(format!("{parent} isn't advertised, so no x is drawn"));
            }
            let exit_drawn = row_buttons_for(&[parent, command], flags)
                .iter()
                .any(|label| label.starts_with("Exit "));
            return (!exit_drawn).then(|| "no x is drawn".to_string());
        }
        match row_only(command) {
            1 => None,
            0 => Some("no button or key".to_string()),
            n => Some(format!("{n} buttons for one command")),
        }
    }

    /// Every keypress a model advertises reaches the GUI. Each command is a
    /// key the family lists, a button the row draws, the × of one, or on a
    /// list here; an entry on a list that no longer needs it fails too.
    #[test]
    fn every_advertised_command_reaches_the_gui() {
        let none = row_buttons_for(&["no_such_command"], StatusFlags::default()).len();
        let mut drawn: BTreeMap<String, usize> = BTreeMap::new();
        let mut row_only = |command: &'static str| {
            *drawn.entry(command.to_string()).or_insert_with(|| {
                row_buttons_for(&[command], StatusFlags::default())
                    .len()
                    .saturating_sub(none)
            })
        };
        let listed = |family: DeviceFamily, command: &str| {
            NOT_A_BUTTON
                .iter()
                .any(|&(f, c, _)| (f, c) == (family, command))
        };
        let mut gaps = Vec::new();
        let mut seen = Vec::new();
        for device in registry::DEVICES {
            let protocol = (device.new_protocol)();
            let profile = protocol.profile();
            for &command in profile.supported_commands {
                let gap = gap(profile, command, &mut row_only);
                if listed(device.family, command) {
                    seen.push((device.family, command));
                    if gap.is_none() {
                        gaps.push(format!(
                            "{}: {command} is listed, but has a way onto the screen",
                            device.id
                        ));
                    }
                } else if let Some(gap) = gap {
                    gaps.push(format!("{}: {command}: {gap}", device.id));
                }
            }
        }
        for &(family, command, _) in NOT_A_BUTTON {
            if !seen.contains(&(family, command)) {
                gaps.push(format!(
                    "{family:?} lists {command}, which nothing advertises"
                ));
            }
        }
        assert!(gaps.is_empty(), "{gaps:#?}");
    }
}
