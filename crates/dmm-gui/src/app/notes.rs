//! The notes under the reading: the help while there is nothing to read, and
//! what is asked or offered while there is. The reading column and the
//! meter-only view draw them; the big-meter modes don't
//! ([`App::connection_notice`]).

use dmm_lib::text::TextKind;
use dmm_shared::tr;
use eframe::egui::{self, TextStyle, Ui};

use super::bluetooth_device::Heard;
use super::connection_issue::{ConnectionNotice, NoticeKind, SetupSection, Unsupported};
use super::toast::{ERROR_GLYPH, Toast, note_dismiss_button, note_dismissed};
use super::{App, Sizing};
use crate::layout::{
    Align, Cx, Draw, FOLDS_AT, Id, Measure, Node, Slot, Text, button, column, id, link,
    measure_text, parts, piece, row, said, space, text_size, wrap,
};

/// Where the capture ask sends a reader for how to run one.
const CAPTURE_GUIDE_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/CONTRIBUTING.md#running-a-capture";

/// `node` with `by` over it, beside the usual gap.
fn under(by: f32, node: impl Into<Node>) -> Node {
    column![space(0.0, by), node.into()]
}

impl App {
    /// Every note there is, `notice` being what is wrong with the link.
    pub(super) fn notes(&self, ui: &Ui, notice: Option<&ConnectionNotice>) -> Vec<Node> {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let cx = &Cx::new(ui, &self.l10n, &tc);
        let notes = [
            notice.map(|notice| connection_help(cx, notice)),
            self.bluetooth_offers(cx),
            self.screen_only_note(cx),
            self.late_readings(cx),
            self.capture_ask(cx),
        ];
        notes.into_iter().flatten().collect()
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
            return Some(under(4.0, auto));
        }
        if !self.offers_other_devices() {
            return None;
        }
        let (count, unfolded) = (self.bluetooth.offered.len(), self.bluetooth.unfolded);
        let heading = piece(OthersHeard {
            heading: tr!(cx.l10n, "connection-others-heard", count = count).into_owned(),
            unfolded,
        });
        let devices = unfolded.then(|| {
            let indent = space(cx.ui.spacing().indent, 0.0);
            let devices = self.others_heard(cx).grow(1.0).least(FOLDS_AT);
            row![indent, devices].align(Align::Start)
        });
        let offers = column![heading, devices].gap(cx.line_gap());
        Some(under(4.0, offers))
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
        let note = || cx.note(cx.l10n.help().screen_only_reading()).folds();
        self.screen_only_note_shown().then(|| under(4.0, note()))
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
        let note = column![
            note_title(cx, title, "late readings", |app| {
                app.connection.late_readings = None;
            }),
            cx.small(cx.l10n.late_readings_advice(notice)).folds(),
            command.map(|command| under(4.0, command_line(cx, command))),
            notice.report.then(|| under(4.0, report())),
        ];
        Some(under(8.0, note.gap(cx.line_gap())))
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
        let note = if cfg!(target_os = "android") {
            let advice = tr!(
                l10n,
                "connection-capture-ask-body-computer",
                warning = warning
            );
            column![title, cx.small(advice).folds(), under(4.0, guide)]
        } else {
            let advice = tr!(l10n, "connection-capture-ask-body", warning = warning);
            // One program reads the meter at a time, and this one has it.
            let first = tr!(l10n, "connection-capture-ask-disconnect");
            let command = dmm_shared::help::capture_command(listing);
            column![
                title,
                cx.small(advice).folds(),
                under(4.0, cx.small(first).folds()),
                command_line(cx, &command),
                guide,
            ]
        };
        Some(under(8.0, note.gap(cx.line_gap())))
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
        parts![
            under(4.0, cx.small(label).strong().folds()),
            cx.note(steps.join("\n")).folds(),
        ]
    };
    let sections: Vec<_> = notice.sections.iter().map(section).collect();
    let over_body = if sections.is_empty() { 0.0 } else { 4.0 };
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
    let all = column![
        cx.text(&notice.title).color(warning).folds(),
        unsupported(true),
        sections,
        body.map(|body| under(over_body, body)),
        feedback,
        unsupported(false),
    ];
    // The transient notices sit closer to the reading than an error does:
    // they replace themselves within seconds.
    let over = match notice.kind {
        NoticeKind::Detecting | NoticeKind::Waiting | NoticeKind::Ended => 4.0,
        _ => 8.0,
    };
    under(over, all.gap(cx.line_gap()))
}

/// The unsupported instruments a failed Connect found on USB, as a section
/// like the steps', with the link that reports one.
fn unsupported(cx: &Cx, found: &Unsupported) -> Node {
    let help = cx.l10n.help();
    let instrument = |name| cx.note(format!("  {name}")).folds();
    let instruments: Vec<_> = found.instruments.iter().map(instrument).collect();
    let report = said!(cx, "connection-unsupported-report");
    let section = column![
        cx.small(help.unsupported_heading()).strong().folds(),
        instruments,
        cx.note(help.unsupported_question()).folds(),
        cx.link(report, found.report_url())
            .style(cx.small_style())
            .folds(),
        cx.note(help.unsupported_help()).folds(),
    ];
    let after = if found.leads { 4.0 } else { 0.0 };
    column![under(4.0, section.gap(cx.line_gap())), space(0.0, after)]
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

/// The line that unfolds the other Bluetooth devices heard.
struct OthersHeard {
    heading: String,
    unfolded: bool,
}

impl OthersHeard {
    /// The heading, folded in a line `width` wide with the sign.
    fn words(&self, ui: &Ui, width: f32, color: egui::Color32) -> std::sync::Arc<egui::Galley> {
        let font = TextStyle::Small.resolve(ui.style());
        let room = width - ui.spacing().indent;
        ui.painter().layout(self.heading.clone(), font, color, room)
    }
}

impl Draw for OthersHeard {
    fn id(&self) -> Option<Id> {
        Some(id("bluetooth others"))
    }
    fn measure(&self, ui: &Ui) -> Measure {
        let size = text_size(ui, &TextStyle::Small);
        let words = measure_text(ui, &self.heading, size, &egui::FontFamily::Proportional);
        Measure {
            pad: crate::layout::Size {
                w: ui.spacing().indent + ui.spacing().button_padding.x,
                h: 0.0,
            },
            high: ui.spacing().interact_size.y,
            least: Some(FOLDS_AT),
            folds: true,
            ..words
        }
    }
    fn folded(&self, ui: &Ui, _text: f32, width: f32) -> f32 {
        let words = self.words(ui, width, egui::Color32::PLACEHOLDER);
        words.size().y.max(ui.spacing().interact_size.y)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let (ui, rect) = (at.ui, at.rect);
        let response = ui.allocate_rect(rect, egui::Sense::click());
        response.widget_info(|| {
            let role = egui::Role::DisclosureTriangle;
            egui::WidgetInfo::labeled(role, ui.is_enabled(), &self.heading)
        });
        let expanded = |node: &mut egui::accesskit::Node| node.set_expanded(self.unfolded);
        ui.ctx().accesskit_node_builder(response.id, expanded);
        let color = ui.style().interact(&response).text_color();
        let indent = ui.spacing().indent;
        let words = self.words(ui, rect.width(), color);
        let place = egui::Align2::LEFT_CENTER.align_size_within_rect(words.size(), rect);
        let place = place.min + egui::vec2(indent, 0.0);
        ui.painter().galley(place, words, color);
        let sign = egui::Vec2::splat(ui.spacing().icon_width_inner);
        let sign =
            egui::Rect::from_center_size(rect.left_center() + egui::vec2(indent / 2.0, 0.0), sign);
        let openness = if self.unfolded { 1.0 } else { 0.0 };
        let icon = response.clone().with_new_rect(sign);
        egui::collapsing_header::paint_default_icon(ui, openness, &icon);
        crate::a11y::paint_focus_ring(ui, &response);
        if response.clicked() {
            app.bluetooth.unfolded = !self.unfolded;
        }
    }
}
