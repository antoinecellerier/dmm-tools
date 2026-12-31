use dmm_lib::specs::{AccuracyBand, ModeSpecInfo, SpecInfo};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Color32, FontFamily, FontId, Ui};
use std::borrow::Cow;

use crate::app::{App, PANEL_TEXT_SIZE, SMALL_TEXT_SIZE, Sizing};
use crate::layout::{
    AsNode as _, Cx, Draw, Len, Link, Measure, Node, Part, Slot, Text, column, link, measure_text,
    parts, piece, pt, text, wrap,
};
use crate::settings::SpecFields;

/// Spec text `english` of `kind` in `l10n`'s language, or as the library
/// wrote it when `l10n` is `None`. A translation shows only where it keeps
/// the English's numbers ([`Localizer::spec_text`]).
fn spec_text<'a>(l10n: Option<&'a Localizer>, kind: TextKind, english: &'a str) -> Cow<'a, str> {
    match l10n {
        Some(l10n) => l10n.spec_text(kind, english),
        None => Cow::Borrowed(english),
    }
}

/// The English of spec text drawn translated, for its hover: the guard on
/// numbers can't catch a flipped comparison or a lost "typical". `None`
/// where the text is drawn as the library wrote it.
fn english_hover(shown: &str, english: &str) -> Option<String> {
    (shown != english).then(|| english.to_string())
}

/// An accuracy as the manual prints it: a figure as `±(0.1%+5)`, a word
/// accuracy ("Not specified", "Only for reference") as it stands, in
/// `l10n`'s language ([`spec_text`]). So does a response in dB ("3dB"): a
/// bandwidth limit, not a tolerance either side.
fn accuracy_text(l10n: Option<&Localizer>, accuracy: &str) -> String {
    if accuracy.starts_with(|c: char| c.is_ascii_digit()) && !accuracy.ends_with("dB") {
        format!("\u{00B1}({accuracy})")
    } else {
        spec_text(l10n, TextKind::Band, accuracy).into_owned()
    }
}

/// Build a compact single-line accuracy string from the spec's accuracy bands.
/// For a single band: `±(0.1%+5)`. For multiple bands: first band only with its
/// frequency range appended, e.g. `±(0.1%+5) 45Hz~1kHz`. In `l10n`'s
/// language, or as the library wrote it for `None`.
///
/// Returns `None` when the spec carries no accuracy bands — modes such as
/// continuity and diode have no accuracy figure in the manual and ship an
/// empty slice.
fn compact_accuracy_str(l10n: Option<&Localizer>, spec: &SpecInfo) -> Option<String> {
    let (first, rest) = spec.accuracy.split_first()?;
    if rest.is_empty() {
        Some(accuracy_text(l10n, first.accuracy))
    } else {
        let freq = spec_text(l10n, TextKind::Band, first.freq_range.unwrap_or(""));
        Some(format!("{} {freq}", accuracy_text(l10n, first.accuracy)))
    }
}

/// What the one-line summary says of `spec`, each with its hover: the
/// resolution and accuracy only, as an unlabelled impedance reads as noise
/// on one line; the side panel carries the rest. A field turned off in
/// Settings is left out here too. A reading with no range row (`spec` is
/// `None`) has no parts.
fn summary_parts(
    l10n: &Localizer,
    spec: Option<&SpecInfo>,
    fields: SpecFields,
) -> Vec<(String, Option<String>)> {
    let Some(spec) = spec else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    // An empty resolution is one the manual doesn't print.
    if fields.resolution && !spec.resolution.is_empty() {
        let resolution = spec.resolution;
        let shown = tr!(l10n, "specs-resolution-short", resolution = resolution);
        parts.push((shown.into_owned(), None));
    }
    if fields.accuracy
        && let Some(accuracy) = compact_accuracy_str(Some(l10n), spec)
    {
        let shown = tr!(l10n, "specs-accuracy-short", accuracy = &accuracy);
        let english = compact_accuracy_str(None, spec);
        let hover = english.and_then(|english| english_hover(&accuracy, &english));
        parts.push((shown.into_owned(), hover));
    }
    parts
}

/// Before the link at the end of a summary.
const SEPARATOR: &str = "  |  ";

/// What the specifications say of a reading.
pub(crate) struct Specs<'a> {
    pub(crate) cx: Cx<'a>,
    /// The range's row; a reading without one has its mode's impedance and
    /// notes only.
    pub(crate) spec: Option<&'static SpecInfo>,
    pub(crate) mode_spec: Option<&'static ModeSpecInfo>,
    pub(crate) manual_url: Option<&'static str>,
    /// The fields picked in Settings.
    pub(crate) fields: SpecFields,
}

impl Specs<'_> {
    /// Muted words at `size`.
    fn note(&self, shown: impl Into<String>, size: Len) -> Text {
        text(shown, size).color(self.cx.weak())
    }

    fn link(&self, size: Len) -> Option<Link> {
        let face = self.note(tr!(self.cx.l10n, "specs-manual"), size);
        let face = face.hover(tr!(self.cx.l10n, "specs-manual.hover"));
        Some(link("manual", face, self.manual_url?))
    }

    /// The resolution, the accuracy and the link on one line, or on a line
    /// more each where they don't fit.
    pub(crate) fn line(&self, size: Len) -> Node {
        let parts = summary_parts(self.cx.l10n, self.spec, self.fields);
        let part = |(shown, hover): (String, Option<String>)| {
            let part = self.note(shown, size).folds();
            part.hover(hover.unwrap_or_default())
                .led_by(self.note("  ", size).silent())
        };
        let parts: Vec<_> = parts.into_iter().map(part).collect();
        let link = self.link(size);
        // Another range has other words: the line would take a row more and
        // give it back as the meter steps between two.
        wrap![
            parts,
            link.map(|link| link.led_by(self.note(SEPARATOR, size).silent())),
        ]
        .hold("specs line")
    }

    /// The panel in a column of its own, under a heading that folds it to its
    /// one line.
    pub(crate) fn panel(&self, expanded: bool) -> Node {
        let small = pt(SMALL_TEXT_SIZE);
        if self.spec.is_none() && self.mode_spec.is_none() {
            return self.line(small);
        }
        let hover = if expanded {
            tr!(self.cx.l10n, "specs-heading.hover-fold")
        } else {
            tr!(self.cx.l10n, "specs-heading.hover-unfold")
        };
        let heading = piece(Heading {
            title: tr!(self.cx.l10n, "specs-heading").into_owned(),
            hover: hover.into_owned(),
            color: self.cx.tc.heading(),
            expanded,
        });
        let panel = if expanded {
            column![heading, self.range(), self.mode(), self.link(small)]
        } else {
            column![heading, self.line(small)]
        };
        panel.gap(self.cx.line_gap())
    }

    /// The fields that go by the range, a line each.
    fn range(&self) -> Vec<Part> {
        let Some(spec) = self.spec else {
            return Vec::new();
        };
        let (l10n, fields) = (self.cx.l10n, self.fields);
        let resolution = Some(spec.resolution).filter(|it| fields.resolution && !it.is_empty());
        let resolution = resolution.map(|it| main(tr!(l10n, "specs-resolution", resolution = it)));
        // Modes that have no accuracy figure (continuity, diode) ship no
        // bands.
        let accuracy = match spec.accuracy {
            _ if !fields.accuracy => parts![],
            [] => parts![],
            [single] => parts![self.lone_band(single)],
            bands => {
                let band = |band| self.band(band);
                parts![
                    main(tr!(l10n, "specs-accuracy-bands")),
                    bands.iter().map(band).collect::<Vec<_>>(),
                ]
            }
        };
        parts![resolution, accuracy]
    }

    /// The accuracy of a range that has one, with its band's qualifier if it
    /// has one (LPF V's "40Hz~100Hz (LPF)"), dimmed as in the band list.
    fn lone_band(&self, band: &AccuracyBand) -> Node {
        let l10n = self.cx.l10n;
        let shown = accuracy_text(Some(l10n), band.accuracy);
        let english = hover(&shown, &accuracy_text(None, band.accuracy));
        let figure = main(tr!(l10n, "specs-accuracy", accuracy = &shown));
        let qualifier = band.freq_range.map(|freq| {
            let shown = l10n.spec_text(TextKind::Band, freq);
            let english = hover(&shown, freq);
            let qualifier = main(shown).color(self.cx.weak()).hover(english);
            qualifier.led_by(main("  ").silent())
        });
        wrap![figure.hover(english), qualifier]
    }

    /// One of several bands: its frequencies and its accuracy.
    fn band(&self, band: &AccuracyBand) -> Text {
        let line = |l10n| {
            let freq = band.freq_range.map_or(Cow::Borrowed(crate::NO_DATA), |f| {
                spec_text(l10n, TextKind::Band, f)
            });
            format!("{freq}  {}", accuracy_text(l10n, band.accuracy))
        };
        let shown = line(Some(self.cx.l10n));
        let english = hover(&shown, &line(None));
        self.sub(format!("  {shown}")).hover(english)
    }

    /// The fields that go by the mode alone, a line each.
    fn mode(&self) -> Vec<Part> {
        let Some(mode) = self.mode_spec else {
            return Vec::new();
        };
        let (l10n, fields) = (self.cx.l10n, self.fields);
        let impedance = mode.input_impedance.filter(|_| fields.input_impedance);
        let impedance = impedance.map(|z| {
            let shown = l10n.spec_text(TextKind::Input, z);
            let english = hover(&shown, z);
            main(tr!(l10n, "specs-input-impedance", impedance = shown)).hover(english)
        });
        let note = |note: &&str| {
            let shown = l10n.spec_text(TextKind::Note, note);
            let english = hover(&shown, note);
            self.sub(shown).hover(english)
        };
        let notes = mode.notes.iter().filter(|_| fields.notes).map(note);
        parts![impedance, notes.collect::<Vec<_>>()]
    }

    fn sub(&self, shown: impl Into<String>) -> Text {
        self.note(shown, pt(SMALL_TEXT_SIZE)).folds()
    }
}

fn main(shown: impl Into<String>) -> Text {
    text(shown, pt(PANEL_TEXT_SIZE)).folds()
}

/// The English under a translated text, nothing where they are the same.
fn hover(shown: &str, english: &str) -> String {
    english_hover(shown, english).unwrap_or_default()
}

/// The panel's heading: the title at the left, egui's fold triangle at the
/// column's right edge, centred under the big-meter toggle, and the whole row
/// one target.
struct Heading {
    title: String,
    hover: String,
    color: Color32,
    expanded: bool,
}

impl Draw for Heading {
    // The title's own height: a button-height row left a gap above the first
    // line.
    fn measure(&self, ui: &Ui) -> Measure {
        measure_text(
            ui,
            &self.title,
            pt(SMALL_TEXT_SIZE),
            &FontFamily::Proportional,
        )
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let (ui, rect) = (at.ui, at.rect);
        let response = ui.allocate_rect(rect, egui::Sense::click());
        response.widget_info(|| {
            let role = egui::Role::DisclosureTriangle;
            egui::WidgetInfo::labeled(role, ui.is_enabled(), &self.title)
        });
        let font = FontId::proportional(SMALL_TEXT_SIZE);
        let place = egui::Align2::LEFT_CENTER;
        let left = rect.left_center();
        ui.painter()
            .text(left, place, &self.title, font, self.color);
        // Customize colors' triangle, in the big-meter toggle's muted colour
        // until the row is hovered or focused.
        let size = ui.spacing().icon_width_inner;
        let in_from_edge = crate::app::big_meter_toggle_width(ui) / 2.0;
        let centre = egui::pos2(rect.right() - in_from_edge, rect.center().y);
        let color = if response.hovered() || response.has_focus() {
            ui.style().interact(&response).fg_stroke.color
        } else {
            ui.visuals().weak_text_color()
        };
        let triangle = fold_triangle(centre, size, self.expanded).to_vec();
        let none = egui::Stroke::NONE;
        ui.painter()
            .add(egui::Shape::convex_polygon(triangle, color, none));
        // The same explicit focus ring as the Customize colors header.
        crate::a11y::paint_focus_ring(ui, &response);
        let response = response.on_hover_text(&self.hover);
        // Under Touch a finger takes the row from the gaps either side of it
        // too, but no further: the line below may end in the Manual link.
        let reach = egui::vec2(rect.width(), rect.height() + ui.spacing().item_spacing.y);
        if response.clicked() || Sizing::tapped_around(ui, &response, reach) {
            app.settings.set_specs_expanded(!self.expanded);
        }
    }
}

/// The triangle egui's `paint_default_icon` draws for a collapsing header
/// in a `size` square: pointing down when `open`, right when not. Drawn here
/// because that painter takes its colour from the widget's interaction state.
fn fold_triangle(centre: egui::Pos2, size: f32, open: bool) -> [egui::Pos2; 3] {
    let r = egui::Rect::from_center_size(centre, egui::Vec2::splat(size * 0.75));
    let down = [r.left_top(), r.right_top(), r.center_bottom()];
    if open {
        down
    } else {
        let quarter = egui::emath::Rot2::from_angle(-std::f32::consts::FRAC_PI_2);
        down.map(|p| centre + quarter * (p - centre))
    }
}

#[cfg(test)]
mod tests;
