//! The notes under the reading: the help while there is nothing to read, and
//! what is asked or offered while there is. The reading column and the
//! meter-only view draw them; the big-meter modes don't
//! ([`App::connection_notice`]).

use dmm_lib::text::TextKind;
use dmm_shared::tr;
use eframe::egui::{self, TextStyle, Ui};

use super::connection_issue::{ConnectionNotice, NoticeKind, Unsupported};
use super::toast::{ERROR_GLYPH, Toast, note_dismiss_button, note_dismissed};
use super::{App, Sizing};
use crate::layout::{
    Align, Draw, FOLDS_AT, Id, Item, Kept, Measure, Node, Piece, Slot, Text, button, column, id,
    link, measure_text, piece, pt, row, show_across, space, text, text_size, wrap,
};

/// Where the capture ask sends a reader for how to run one.
const CAPTURE_GUIDE_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/CONTRIBUTING.md#running-a-capture";

type Items = Vec<Item<Piece>>;

/// `node` with `by` over it, beside the usual gap.
fn under(by: f32, node: impl Into<Node>) -> Node {
    column(vec![space(0.0, by).into(), node.into().into()])
}

fn small(ui: &Ui, shown: impl Into<String>) -> Text {
    text(shown, text_size(ui, &TextStyle::Small)).folds()
}

fn weak(ui: &Ui, shown: impl Into<String>) -> Text {
    small(ui, shown).color(ui.visuals().weak_text_color())
}

fn body(ui: &Ui, shown: impl Into<String>) -> Text {
    text(shown, text_size(ui, &TextStyle::Body)).folds()
}

/// Lines one under another, the usual gap between them.
fn stack(ui: &Ui, items: Items) -> Node {
    column(items).gap(pt(ui.spacing().item_spacing.y))
}

impl App {
    /// Draw every note there is, `notice` being what is wrong with the link.
    pub(super) fn show_notes(&mut self, ui: &mut Ui, notice: Option<&ConnectionNotice>) {
        let notes: Vec<_> = self.notes(ui, notice).into_iter().map(Into::into).collect();
        if !notes.is_empty() {
            show_across(self, ui, &stack(ui, notes), &mut Kept::default());
        }
    }

    /// Every note there is, `notice` being what is wrong with the link.
    pub(super) fn notes(&self, ui: &Ui, notice: Option<&ConnectionNotice>) -> Vec<Node> {
        let notes = [
            notice.map(|notice| self.connection_help(ui, notice)),
            self.bluetooth_offers(ui),
            self.screen_only_note(ui),
            self.late_readings(ui),
            self.capture_ask(ui),
        ];
        notes.into_iter().flatten().collect()
    }

    /// The whole notice: title, steps, and the support-level feedback link
    /// where there is one.
    fn connection_help(&self, ui: &Ui, notice: &ConnectionNotice) -> Node {
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let warning = tc.status_warning();
        let mut items: Items = vec![body(ui, &notice.title).color(warning).into()];
        let unsupported = notice.unsupported.as_ref();
        if let Some(found) = unsupported.filter(|found| found.leads) {
            items.push(self.unsupported(ui, found).into());
        }
        // One section per link, each under its own bold label, so the cable
        // steps and the Bluetooth steps are never read as one list.
        for section in &notice.sections {
            let help = self.l10n.help();
            let label = help.section_label(&section.link, &section.check);
            items.push(under(4.0, small(ui, label).strong()).into());
            let steps: Vec<_> = section.steps.iter().map(|s| format!("  {s}")).collect();
            items.push(weak(ui, steps.join("\n")).into());
        }
        if !notice.body.is_empty() {
            let over = if notice.sections.is_empty() { 0.0 } else { 4.0 };
            items.push(under(over, weak(ui, &notice.body)).into());
        }
        if let Some((shown, url)) = &notice.feedback_link {
            let face = small(ui, shown).color(warning);
            let face = face.hover(tr!(self.l10n, "connection-feedback.hover"));
            items.push(link("connection feedback", face, url).into());
        }
        if let Some(found) = unsupported.filter(|found| !found.leads) {
            items.push(self.unsupported(ui, found).into());
        }
        // The transient notices sit closer to the reading than an error does:
        // they replace themselves within seconds.
        let over = match notice.kind {
            NoticeKind::Detecting | NoticeKind::Waiting | NoticeKind::Ended => 4.0,
            _ => 8.0,
        };
        under(over, stack(ui, items))
    }

    /// The unsupported instruments a failed Connect found on USB, as a section
    /// like the steps', with the link that reports one.
    fn unsupported(&self, ui: &Ui, found: &Unsupported) -> Node {
        let help = self.l10n.help();
        let mut items: Items = vec![small(ui, help.unsupported_heading()).strong().into()];
        for instrument in &found.instruments {
            items.push(weak(ui, format!("  {instrument}")).into());
        }
        items.push(weak(ui, help.unsupported_question()).into());
        let face = small(ui, tr!(self.l10n, "connection-unsupported-report"))
            .hover(tr!(self.l10n, "connection-unsupported-report.hover"));
        items.push(link("unsupported report", face, found.report_url()).into());
        items.push(weak(ui, help.unsupported_help()).into());
        let after = if found.leads { 4.0 } else { 0.0 };
        let section = under(4.0, stack(ui, items));
        column(vec![section.into(), space(0.0, after).into()])
    }

    /// Under a connection notice, what the **Bluetooth device** setting
    /// can do about it. Under one about the chosen device, a button that
    /// sets the row back to Auto and connects, which looks for the meter by
    /// name again. Under one that found no meter by name, the other named
    /// devices that Connect's scan heard, folded into one line: a meter
    /// going by a name no entry lists is among them, and picking it chooses
    /// it and connects.
    fn bluetooth_offers(&self, ui: &Ui) -> Option<Node> {
        let l10n = &self.l10n;
        let at = text_size(ui, &TextStyle::Button);
        if self.offers_bluetooth_auto() {
            let face = text(tr!(l10n, "connection-chosen-auto"), at)
                .folds()
                .hover(tr!(l10n, "connection-chosen-auto.hover"));
            let auto = button("bluetooth auto", face, |app, _| {
                app.choose_bluetooth_device(None);
                app.connection.needs_reconnect = true;
            });
            return Some(under(4.0, auto));
        }
        if !self.offers_other_devices() {
            return None;
        }
        let offered = &self.bluetooth.offered;
        let heading = tr!(l10n, "connection-others-heard", count = offered.len());
        let unfolded = self.bluetooth.unfolded;
        let mut items: Items = vec![
            piece(OthersHeard {
                heading: heading.into_owned(),
                unfolded,
            })
            .into(),
        ];
        if unfolded {
            let hint = match self.picked_listing() {
                Some(listing) => tr!(
                    l10n,
                    "connection-others-pick",
                    meter = l10n.label(TextKind::Model, listing.display_name())
                ),
                None => tr!(l10n, "connection-others-pick-auto"),
            };
            let mut inside: Items = vec![weak(ui, hint).into()];
            for (i, device) in offered.iter().enumerate() {
                let face = text(device.label(l10n, offered.iter()), at)
                    .folds()
                    .hover(tr!(l10n, "connection-others-pick.hover"));
                let device = device.clone();
                let pick = button(("bluetooth other", i), face, move |app, _| {
                    app.pick_offered(device.clone());
                });
                inside.push(pick.into());
            }
            let indent = space(ui.spacing().indent, 0.0).into();
            let inside = stack(ui, inside).grow(1.0).least(FOLDS_AT);
            items.push(row(vec![indent, inside]).align(Align::Start).into());
        }
        Some(under(4.0, stack(ui, items)))
    }

    /// A muted line under a reading the meter shows on its own screen only,
    /// as a CMS's oscilloscope: the readout's dashes alone read as a fault.
    fn screen_only_note(&self, ui: &Ui) -> Option<Node> {
        let note = || weak(ui, self.l10n.help().screen_only_reading());
        self.screen_only_note_shown().then(|| under(4.0, note()))
    }

    /// The title of a note, and the × that does `close`: inset by a
    /// scrollbar's width, as the column's bar floats over its right edge when
    /// it scrolls.
    fn note_title(ui: &Ui, title: Text, name: &'static str, close: fn(&mut App)) -> Node {
        let bar = &ui.spacing().scroll;
        row(vec![
            Node::from(title).grow(1.0).least(FOLDS_AT),
            piece(Dismiss { name, close }).into(),
            space(bar.bar_width + bar.bar_outer_margin, 0.0).into(),
        ])
        .gap(pt(ui.spacing().item_spacing.x))
        .align(Align::Start)
    }

    /// A command to run in a terminal, and the button that copies it.
    fn command(&self, ui: &Ui, command: &str) -> Node {
        let face = text(
            tr!(self.l10n, "connection-late-copy"),
            text_size(ui, &TextStyle::Button),
        );
        let copied = command.to_owned();
        let copy = button("note copy", face, move |app, response| {
            response.ctx.copy_text(copied.clone());
            let message = tr!(app.l10n, "connection-late-copied");
            app.toasts.push(Toast::info(message));
        });
        // Small beside the command's small text; under Touch a button of the
        // usual height, which a finger can hit.
        let copy = if Sizing::of(ui.ctx()).touch {
            copy
        } else {
            copy.small()
        };
        wrap(vec![small(ui, command).mono().into(), copy.into()])
            .gap(pt(ui.spacing().item_spacing.x))
            .line_gap(pt(ui.spacing().item_spacing.y))
    }

    /// The notice for readings arriving two at a time, until dismissed: the
    /// title, what happens and, where there is one, the command that fixes the
    /// link.
    fn late_readings(&self, ui: &Ui) -> Option<Node> {
        let notice = self.connection.late_readings.as_ref()?;
        let tc = self.settings.theme_colors(ui.visuals().dark_mode);
        let title = format!("{ERROR_GLYPH} {}", self.l10n.late_readings_title());
        let title = body(ui, title).color(tc.status_warning());
        let close = |app: &mut App| app.connection.late_readings = None;
        let mut items: Items = vec![
            Self::note_title(ui, title, "late readings", close).into(),
            small(ui, self.l10n.late_readings_advice(notice)).into(),
        ];
        if let Some(command) = &notice.command {
            items.push(under(4.0, self.command(ui, command)).into());
        }
        if notice.report {
            let report = small(ui, tr!(self.l10n, "connection-late-report"));
            items.push(under(4.0, report).into());
        }
        Some(under(8.0, stack(ui, items)))
    }

    /// The ask for a capture of an experimental meter, until dismissed, which
    /// is for good: what a capture is for, the command that runs one, and a
    /// link to the guide. A phone has no `dmm-cli`, so there the text says
    /// where to run it and the command is left out.
    fn capture_ask(&self, ui: &Ui) -> Option<Node> {
        if !self.capture_ask_shown() {
            return None;
        }
        let listing = self.connection.capture_ask?;
        let meter = self.connection.meter.as_ref()?;
        let l10n = &self.l10n;
        let model = l10n.label(TextKind::Model, listing.display_name());
        let warning = l10n.help().stability_warning(&model, meter.stability);
        let no_cli = cfg!(target_os = "android");
        let advice = if no_cli {
            tr!(
                l10n,
                "connection-capture-ask-body-computer",
                warning = warning
            )
        } else {
            tr!(l10n, "connection-capture-ask-body", warning = warning)
        };
        let title = body(ui, tr!(l10n, "connection-capture-ask-title")).strong();
        let mut items: Items = vec![
            Self::note_title(ui, title, "capture ask", App::dismiss_capture_ask).into(),
            small(ui, advice).into(),
        ];
        if !no_cli {
            // One program reads the meter at a time, and this one has it.
            let first = small(ui, tr!(l10n, "connection-capture-ask-disconnect"));
            items.push(under(4.0, first).into());
            let command = dmm_shared::help::capture_command(listing);
            items.push(self.command(ui, &command).into());
        }
        let face = small(ui, tr!(l10n, "connection-capture-ask-link"))
            .hover(tr!(l10n, "connection-capture-ask-link.hover"));
        let guide = link("capture guide", face, CAPTURE_GUIDE_URL);
        items.push(if no_cli {
            under(4.0, guide).into()
        } else {
            guide.into()
        });
        Some(under(8.0, stack(ui, items)))
    }

    fn dismiss_capture_ask(&mut self) {
        if let Some(listing) = self.connection.capture_ask.take()
            && let Some(ask) = self.settings.capture_asks.get_mut(listing.device.id)
        {
            ask.dismissed = true;
        }
    }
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
