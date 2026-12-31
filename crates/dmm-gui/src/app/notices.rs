//! The notices under the reading: the help while there is nothing to read, and
//! what is asked or offered while there is. The reading column and the
//! meter-only view draw them; the big-meter modes don't
//! ([`App::connection_notice`]).

use dmm_lib::text::TextKind;
use dmm_shared::tr;
use eframe::egui::{self, TextStyle, Ui};

use super::bluetooth_device::Heard;
use super::connection_issue::{ConnectionNotice, SetupSection, Unsupported};
use super::controls::remote::caret;
use super::toast::{ERROR_GLYPH, Toast, note_dismiss_button, note_dismissed};
use super::{App, Sizing};
use crate::layout::{
    Align, Cx, Draw, FOLDS_AT, Id, Measure, Node, Part, Slot, Text, button, column, id, link,
    measure_text, parts, piece, pt, row, said, space, text_size, wrap,
};

/// Where the capture ask sends a reader for how to run one.
const CAPTURE_GUIDE_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/CONTRIBUTING.md#running-a-capture";

/// A notice's `blocks`, as far from each other as from what is over it.
fn spaced(blocks: Vec<Part>) -> Node {
    let apart = 6.0;
    column![space(0.0, apart), column![blocks].gap(pt(apart))]
}

impl App {
    /// Every notice there is, `link` being what is wrong with the connection.
    pub(super) fn notices(&self, ui: &Ui, link: Option<&ConnectionNotice>) -> Vec<Node> {
        let cx = &self.cx(ui);
        let notices = [
            link.map(|link| connection_help(cx, link)),
            self.bluetooth_offers(cx),
            self.screen_only_note(cx),
            self.late_readings(cx),
            self.capture_ask(cx),
        ];
        notices.into_iter().flatten().collect()
    }

    /// Under a connection notice, what the **Bluetooth device** setting
    /// can do about it. Under one about the chosen device, a button that
    /// sets the row back to Auto and connects, which looks for the meter by
    /// name again. Under one that found no meter by name, the other named
    /// devices that Connect's scan heard, folded into one line: a meter
    /// going by a name no entry lists is among them, and picking it chooses
    /// it and connects.
    fn bluetooth_offers(&self, cx: &Cx) -> Option<Node> {
        if self.offers_bluetooth_auto() {
            let auto = cx.button(said!(cx, "connection-chosen-auto")).folds();
            let auto = auto.does(|app| {
                app.choose_bluetooth_device(None);
                app.connection.needs_reconnect = true;
            });
            return Some(spaced(parts![auto]));
        }
        if !self.offers_other_devices() {
            return None;
        }
        let (count, unfolded) = (self.bluetooth.offered.len(), self.bluetooth.unfolded);
        let words = tr!(cx.l10n, "connection-others-heard", count = count);
        let face = cx.small(format!("{} {words}", caret(unfolded)));
        let heading = button("bluetooth others", face.folds(), |app, _| {
            app.bluetooth.unfolded = !app.bluetooth.unfolded;
        });
        let heading = heading.quiet().expanded(unfolded).a11y_label(&*words);
        let devices = unfolded.then(|| {
            let indent = space(cx.ui.spacing().indent, 0.0);
            let devices = self.others_heard(cx).grow(1.0).least(FOLDS_AT);
            row![indent, devices].align(Align::Start)
        });
        let offers = column![row![heading], devices].gap(cx.line_gap());
        Some(spaced(parts![offers]))
    }

    /// The other devices heard, each a button that opens it.
    fn others_heard(&self, cx: &Cx) -> Node {
        let offered = &self.bluetooth.offered;
        let hint = match self.picked_listing() {
            Some(listing) => {
                let meter = cx.l10n.label(TextKind::Model, listing.display_name());
                tr!(cx.l10n, "connection-others-pick", meter = meter)
            }
            None => tr!(cx.l10n, "connection-others-pick-auto"),
        };
        let hover = tr!(cx.l10n, "connection-others-pick.hover");
        let device = |(i, device): (usize, &Heard)| {
            let words = device.label(cx.l10n, offered.iter());
            let face = cx.on_button(words).folds().hover(&*hover);
            let device = device.clone();
            button(("bluetooth other", i), face, move |app, _| {
                app.pick_offered(device.clone());
            })
        };
        let devices: Vec<_> = offered.iter().enumerate().map(device).collect();
        column![cx.note(hint).folds(), devices].gap(cx.line_gap())
    }

    /// A muted line under a reading the meter shows on its own screen only,
    /// as a CMS's oscilloscope: the readout's dashes alone read as a fault.
    fn screen_only_note(&self, cx: &Cx) -> Option<Node> {
        let words = || cx.note(cx.l10n.help().screen_only_reading()).folds();
        self.screen_only_note_shown()
            .then(|| spaced(parts![words()]))
    }

    /// Whether [`Self::screen_only_note`] draws its line.
    fn screen_only_note_shown(&self) -> bool {
        self.last_measurement
            .as_ref()
            .is_some_and(|m| m.screen_only)
    }

    /// The notice for readings arriving two at a time, until dismissed: the
    /// title, what happens and, where there is one, the command that fixes the
    /// link.
    fn late_readings(&self, cx: &Cx) -> Option<Node> {
        let notice = self.connection.late_readings.as_ref()?;
        let title = format!("{ERROR_GLYPH} {}", cx.l10n.late_readings_title());
        let title = cx.text(title).color(cx.tc.status_warning());
        let command = notice.command.as_deref();
        let report = || cx.small(tr!(cx.l10n, "connection-late-report")).folds();
        let title = note_title(cx, title, "late readings", |app| {
            app.connection.late_readings = None;
        });
        let advice = cx.small(cx.l10n.late_readings_advice(notice)).folds();
        Some(spaced(parts![
            column![title, advice].gap(cx.line_gap()),
            command.map(|command| command_line(cx, command)),
            notice.report.then(report),
        ]))
    }

    /// The ask for a capture of an experimental meter, until dismissed, which
    /// is for good: what a capture is for, the command that runs one, and a
    /// link to the guide. A phone has no `dmm-cli`, so there the text says
    /// where to run it and the command is left out.
    fn capture_ask(&self, cx: &Cx) -> Option<Node> {
        if !self.capture_ask_shown() {
            return None;
        }
        let listing = self.connection.capture_ask?;
        let meter = self.connection.meter.as_ref()?;
        let l10n = cx.l10n;
        let model = l10n.label(TextKind::Model, listing.display_name());
        let warning = l10n.help().stability_warning(&model, meter.stability);
        let title = cx.text(tr!(l10n, "connection-capture-ask-title")).strong();
        let title = note_title(cx, title, "capture ask", Self::dismiss_capture_ask);
        let guide = cx
            .link(said!(cx, "connection-capture-ask-link"), CAPTURE_GUIDE_URL)
            .style(cx.small_style())
            .folds();
        let blocks = if cfg!(target_os = "android") {
            let advice = tr!(
                l10n,
                "connection-capture-ask-body-computer",
                warning = warning
            );
            parts![title, cx.small(advice).folds(), guide]
        } else {
            let advice = tr!(l10n, "connection-capture-ask-body", warning = warning);
            // One program reads the meter at a time, and this one has it.
            let first = tr!(l10n, "connection-capture-ask-disconnect");
            let command = dmm_shared::help::capture_command(listing);
            let steps = column![cx.small(first).folds(), command_line(cx, &command), guide];
            parts![title, cx.small(advice).folds(), steps.gap(cx.line_gap())]
        };
        Some(spaced(blocks))
    }

    /// Whether [`Self::capture_ask`] draws its note: not over a link
    /// that has a problem to tell, which comes first. A missed read is not
    /// one yet, and the note going and coming back with it would resize the
    /// reading of the meter-only view.
    pub(super) fn capture_ask_shown(&self) -> bool {
        self.connection.capture_ask.is_some()
            && self.connection.last_error.is_none()
            && self.connection.late_readings.is_none()
    }

    fn dismiss_capture_ask(&mut self) {
        if let Some(listing) = self.connection.capture_ask.take()
            && let Some(ask) = self.settings.capture_asks.get_mut(listing.device.id)
        {
            ask.dismissed = true;
        }
    }
}

/// The whole notice: title, steps, and the support-level feedback link
/// where there is one.
fn connection_help(cx: &Cx, notice: &ConnectionNotice) -> Node {
    let warning = cx.tc.status_warning();
    let help = cx.l10n.help();
    // One section per link, each under its own bold label, so the cable
    // steps and the Bluetooth steps are never read as one list.
    let section = |section: &SetupSection| {
        let label = help.section_label(&section.link, &section.check);
        let steps: Vec<_> = section.steps.iter().map(|s| format!("  {s}")).collect();
        column![
            cx.small(label).strong().folds(),
            cx.note(steps.join("\n")).folds(),
        ]
        .gap(cx.line_gap())
    };
    let sections: Vec<_> = notice.sections.iter().map(section).collect();
    let body = (!notice.body.is_empty()).then(|| cx.note(&notice.body).folds());
    let feedback = notice.feedback_link.as_ref().map(|(shown, url)| {
        let face = cx.small(shown).color(warning).folds();
        let face = face.hover(tr!(cx.l10n, "connection-feedback.hover"));
        link("connection feedback", face, url)
    });
    let unsupported = |leads| {
        let found = notice.unsupported.as_ref();
        let found = found.filter(|found| found.leads == leads);
        found.map(|found| unsupported(cx, found))
    };
    spaced(parts![
        cx.text(&notice.title).color(warning).folds(),
        unsupported(true),
        sections,
        body,
        feedback,
        unsupported(false),
    ])
}

/// The unsupported instruments a failed Connect found on USB, as a section
/// like the steps', with the link that reports one.
fn unsupported(cx: &Cx, found: &Unsupported) -> Node {
    let help = cx.l10n.help();
    let instrument = |name| cx.note(format!("  {name}")).folds();
    let instruments: Vec<_> = found.instruments.iter().map(instrument).collect();
    let report = said!(cx, "connection-unsupported-report");
    column![
        cx.small(help.unsupported_heading()).strong().folds(),
        instruments,
        cx.note(help.unsupported_question()).folds(),
        cx.link(report, found.report_url())
            .style(cx.small_style())
            .folds(),
        cx.note(help.unsupported_help()).folds(),
    ]
    .gap(cx.line_gap())
}

/// The title of a note, and the × that does `close`: inset by a scrollbar's
/// width, as the column's bar floats over its right edge when it scrolls.
fn note_title(cx: &Cx, title: Text, name: &'static str, close: fn(&mut App)) -> Node {
    let bar = &cx.ui.spacing().scroll;
    row![
        Node::from(title.folds()).grow(1.0).least(FOLDS_AT),
        piece(Dismiss { name, close }),
        space(bar.bar_width + bar.bar_outer_margin, 0.0)
    ]
    .gap(cx.gap())
    .align(Align::Start)
}

/// A command to run in a terminal, and the button that copies it.
fn command_line(cx: &Cx, command: &str) -> Node {
    let copied = command.to_owned();
    let copy = cx.button(said!(cx, "connection-late-copy"));
    let copy = copy.does_with(move |app, response| {
        response.ctx.copy_text(copied.clone());
        let message = tr!(app.l10n, "connection-late-copied");
        app.toasts.push(Toast::info(message));
    });
    // Small beside the command's small text; under Touch a button of the
    // usual height, which a finger can hit.
    let copy = if Sizing::of(cx.ui.ctx()).touch {
        copy
    } else {
        copy.small()
    };
    wrap![cx.small(command).mono().folds(), copy]
        .gap(cx.gap())
        .line_gap(cx.line_gap())
}

/// The × at the end of a note's title.
struct Dismiss {
    /// The note's.
    name: &'static str,
    close: fn(&mut App),
}

impl Draw for Dismiss {
    fn id(&self) -> Option<Id> {
        Some(id(("dismiss", self.name)))
    }
    fn measure(&self, ui: &Ui) -> Measure {
        let size = text_size(ui, &TextStyle::Small);
        let sign = measure_text(ui, "\u{00D7}", size, &egui::FontFamily::Proportional);
        let pad = ui.spacing().button_padding * 2.0;
        let high = ui.spacing().interact_size.y;
        Measure::fixed(size.at(0.0) * sign.width + pad.x, high)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let close = note_dismiss_button(at.ui, &app.l10n);
        if note_dismissed(at.ui, &close) {
            (self.close)(app);
        }
    }
}
