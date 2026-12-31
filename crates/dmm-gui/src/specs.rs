use dmm_lib::specs::{AccuracyBand, ModeSpecInfo, SpecInfo};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Color32, FontFamily, FontId, Ui};
use std::borrow::Cow;

use crate::app::{App, Sizing};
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

/// How a one-line summary captions its figures.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Captions {
    /// The folded panel and the narrow layout: "Res: 0.01mV".
    Short,
    /// The big meter: "Resolution 0.01mV".
    Long,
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
    captions: Captions,
) -> Vec<(String, Option<String>)> {
    let Some(spec) = spec else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    // An empty resolution is one the manual doesn't print.
    if fields.resolution && !spec.resolution.is_empty() {
        let resolution = spec.resolution;
        let shown = match captions {
            Captions::Short => tr!(l10n, "specs-resolution-short", resolution = resolution),
            Captions::Long => tr!(l10n, "specs-inline-resolution", resolution = resolution),
        };
        parts.push((shown.into_owned(), None));
    }
    if fields.accuracy
        && let Some(accuracy) = compact_accuracy_str(Some(l10n), spec)
    {
        let shown = match captions {
            Captions::Short => tr!(l10n, "specs-accuracy-short", accuracy = &accuracy),
            Captions::Long => tr!(l10n, "specs-inline-accuracy", accuracy = &accuracy),
        };
        let english = compact_accuracy_str(None, spec);
        let hover = english.and_then(|english| english_hover(&accuracy, &english));
        parts.push((shown.into_owned(), hover));
    }
    parts
}

/// Between the parts of a summary with long captions, and before the link in
/// any.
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
    pub(crate) fn line(&self, captions: Captions, size: Len) -> Node {
        let between = match captions {
            Captions::Short => "  ",
            Captions::Long => SEPARATOR,
        };
        let parts = summary_parts(self.cx.l10n, self.spec, self.fields, captions);
        let part = |(shown, hover): (String, Option<String>)| {
            let part = self.note(shown, size).folds();
            part.hover(hover.unwrap_or_default())
                .led_by(self.note(between, size).silent())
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
        let small = pt(SMALL);
        if self.spec.is_none() && self.mode_spec.is_none() {
            return self.line(Captions::Short, small);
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
            column![heading, self.line(Captions::Short, small)]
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
        self.note(shown, pt(SMALL)).folds()
    }
}

fn main(shown: impl Into<String>) -> Text {
    text(shown, pt(12.0)).folds()
}

/// The English under a translated text, nothing where they are the same.
fn hover(shown: &str, english: &str) -> String {
    english_hover(shown, english).unwrap_or_default()
}

/// The size of the panel's heading, its small print and its one line.
const SMALL: f32 = 11.0;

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
        measure_text(ui, &self.title, pt(SMALL), &FontFamily::Proportional)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let (ui, rect) = (at.ui, at.rect);
        let response = ui.allocate_rect(rect, egui::Sense::click());
        response.widget_info(|| {
            let role = egui::Role::DisclosureTriangle;
            egui::WidgetInfo::labeled(role, ui.is_enabled(), &self.title)
        });
        let font = FontId::proportional(SMALL);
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
mod tests {
    use super::*;
    use crate::app::test_support::{click_at, headless_frame};
    use crate::layout::show_plain;
    use crate::theme::ThemeColors;
    use egui::{Pos2, vec2};
    use std::sync::Arc;

    const DC_BAND: &[AccuracyBand] = &[AccuracyBand {
        freq_range: None,
        accuracy: "0.1%+5",
    }];
    const AC_BANDS: &[AccuracyBand] = &[
        AccuracyBand {
            freq_range: Some("45Hz~1kHz"),
            accuracy: "0.5%+30",
        },
        AccuracyBand {
            freq_range: Some("1kHz~10kHz"),
            accuracy: "1.5%+30",
        },
    ];

    const AC_MODE: ModeSpecInfo = ModeSpecInfo {
        input_impedance: Some("About 10M\u{03A9}"),
        overload_protection: Some("1000V"),
        notes: &["Shorted leads: residual \u{2264}10 digits"],
    };

    fn spec(accuracy: &'static [AccuracyBand]) -> &'static SpecInfo {
        Box::leak(Box::new(SpecInfo {
            resolution: "0.01mV",
            accuracy,
        }))
    }

    const MANUAL: &str = "Manual \u{2197}";

    /// The folded panel's summary parts, in English.
    fn short_parts(spec: Option<&SpecInfo>, fields: SpecFields) -> Vec<String> {
        let parts = summary_parts(&crate::l10n::english(), spec, fields, Captions::Short);
        parts.into_iter().map(|(shown, _)| shown).collect()
    }

    /// The side column's width at the default window size.
    const COLUMN_WIDTH: f32 = 240.0;

    /// One frame of the full panel on `ctx`, with `AC_MODE`'s impedance and
    /// note and a manual URL: the text it draws, each with where, and whether
    /// the heading was clicked.
    fn panel_frame(
        ctx: &egui::Context,
        spec: &'static SpecInfo,
        expanded: bool,
        fields: SpecFields,
        events: Vec<egui::Event>,
    ) -> (Vec<(String, Pos2)>, bool) {
        let english = crate::l10n::english();
        panel_frame_in(ctx, &english, spec, expanded, fields, events, 0.0)
    }

    /// [`panel_frame`] in `l10n`'s language, at `time` seconds.
    fn panel_frame_in(
        ctx: &egui::Context,
        l10n: &Arc<Localizer>,
        spec: &'static SpecInfo,
        expanded: bool,
        fields: SpecFields,
        events: Vec<egui::Event>,
        time: f64,
    ) -> (Vec<(String, Pos2)>, bool) {
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(COLUMN_WIDTH, 600.0));
        let mut app = crate::app::test_support::test_app();
        app.settings.set_specs_expanded(expanded);
        let colors = colors();
        let out = headless_frame(ctx, Some(screen), Some(time), events, |ui| {
            let specs = Specs {
                cx: Cx::new(ui, l10n, &colors),
                spec: Some(spec),
                mode_spec: Some(&AC_MODE),
                manual_url: Some("https://example.com/manual"),
                fields,
            };
            let node = specs.panel(expanded);
            show_plain(&mut app, ui, &node);
        });
        let toggled = app.settings.specs_expanded() != expanded;
        let texts = crate::app::test_support::drawn_texts(&out)
            .into_iter()
            .map(|t| (t.galley.text().to_string(), t.pos))
            .collect();
        (texts, toggled)
    }

    /// A French spec text translation: the note and the LPF band keep their
    /// numbers, the impedance changes its own, and a word accuracy is
    /// translated.
    fn french() -> Localizer {
        use dmm_shared::l10n::{Language, Options, Resource};
        static FRENCH: Language = Language {
            id: "fr",
            native_name: "Français",
            reviewed: true,
        };
        let lib = Resource {
            locale: "fr",
            path: "lib-specs.ftl",
            source: "band-40hz-100hz-lpf = 40 Hz~100 Hz (filtre)\n\
                     band-only-for-reference = Pour référence\n",
        };
        let templates = Resource {
            locale: "fr",
            path: "lib-spec-templates.ftl",
            source: "note-shorted-leads-residual = Cordons en court-circuit : \
                     résidu { $count } points\n\
                     input-impedance-about = Environ 100 MΩ\n",
        };
        let resources = [crate::l10n::english_resources(), vec![lib, templates]].concat();
        Localizer::new(&FRENCH, &resources, &Options::default())
    }

    const LPF_BAND: &[AccuracyBand] = &[AccuracyBand {
        freq_range: Some("40Hz~100Hz (LPF)"),
        accuracy: "3.0%+50",
    }];

    /// Spec text whose translation keeps its numbers is drawn translated;
    /// one that changed a number is drawn in English.
    #[test]
    fn spec_text_is_drawn_translated_where_its_numbers_hold() {
        let ctx = crate::app::styled_context();
        let l10n = french();
        let (texts, _) = panel_frame_in(
            &ctx,
            &Arc::new(l10n),
            spec(LPF_BAND),
            true,
            SpecFields::default(),
            Vec::new(),
            0.0,
        );
        let texts: Vec<String> = texts.into_iter().map(|(t, _)| t).collect();
        for shown in [
            "Cordons en court-circuit : résidu ≤10 points",
            "Input Z  About 10M\u{03A9}",
            "Accuracy  \u{00B1}(3.0%+50)",
            "40 Hz~100 Hz (filtre)",
        ] {
            assert!(
                texts.iter().any(|t| t == shown),
                "no {shown:?} in {texts:?}"
            );
        }
    }

    /// Where the text drawn differs from the English, the English is on
    /// hover; where it doesn't, there is no hover.
    #[test]
    fn translated_spec_text_has_the_english_on_hover() {
        let ctx = crate::app::styled_context();
        let l10n = french();
        let l10n = Arc::new(l10n);
        let frame = |events, time| {
            let (texts, _) = panel_frame_in(
                &ctx,
                &l10n,
                spec(LPF_BAND),
                true,
                SpecFields::default(),
                events,
                time,
            );
            texts
        };
        let texts = frame(Vec::new(), 0.0);
        let at = |line: &str| {
            texts
                .iter()
                .find(|(text, _)| text == line)
                .map(|(_, at)| *at + vec2(4.0, 4.0))
                .unwrap_or_else(|| panic!("no {line:?} in {texts:?}"))
        };
        let note = at("Cordons en court-circuit : résidu ≤10 points");
        let input = at("Input Z  About 10M\u{03A9}");
        let hover = |pos, start: f64| {
            let mut texts = Vec::new();
            // The pointer comes to rest there; the tooltip follows once
            // it has been still a while.
            for i in 1..=4 {
                let events = if i == 1 {
                    vec![egui::Event::PointerMoved(pos)]
                } else {
                    Vec::new()
                };
                texts = frame(events, start + f64::from(i));
            }
            texts.into_iter().map(|(t, _)| t).collect::<Vec<_>>()
        };
        let shown = hover(note, 0.0);
        assert!(
            shown.iter().any(|t| t == AC_MODE.notes[0]),
            "no English note in {shown:?}"
        );
        let shown = hover(input, 10.0);
        assert!(
            !shown.iter().any(|t| t == "About 10M\u{03A9}"),
            "an English input drew its English hover: {shown:?}"
        );
    }

    /// The one-line summary carries the English of a translated band on
    /// hover, and English needs none.
    #[test]
    fn the_summary_hover_carries_the_english_band() {
        let fields = SpecFields::default();
        let l10n = french();
        let hover = |l10n: &Localizer, spec, fields| {
            let parts = summary_parts(l10n, Some(spec), fields, Captions::Short);
            parts.into_iter().find_map(|(_, hover)| hover)
        };
        // A lone band's summary is its figure alone, nothing translated.
        assert_eq!(hover(&l10n, spec(LPF_BAND), fields), None);
        const WORD_FIRST: &[AccuracyBand] = &[
            AccuracyBand {
                freq_range: Some("10k~100kHz"),
                accuracy: "Only for reference",
            },
            AccuracyBand {
                freq_range: Some("45~1kHz"),
                accuracy: "0.6%+30",
            },
        ];
        let words = spec(WORD_FIRST);
        assert_eq!(
            compact_accuracy_str(Some(&l10n), words).as_deref(),
            Some("Pour référence 10k~100kHz")
        );
        assert_eq!(
            hover(&l10n, words, fields).as_deref(),
            Some("Only for reference 10k~100kHz")
        );
        assert_eq!(hover(&crate::l10n::english(), words, fields), None);
    }

    /// The text the full panel draws for `spec`, unfolded or folded, with
    /// `fields` picked.
    fn panel_texts(spec: &'static SpecInfo, expanded: bool, fields: SpecFields) -> Vec<String> {
        let (texts, _) = panel_frame(
            &crate::app::styled_context(),
            spec,
            expanded,
            fields,
            Vec::new(),
        );
        texts.into_iter().map(|(text, _)| text).collect()
    }

    /// Unfolded, the panel shows every field under its heading.
    #[test]
    fn an_unfolded_panel_shows_every_field() {
        let texts = panel_texts(spec(AC_BANDS), true, SpecFields::default());
        for shown in [
            "Specifications",
            "Resolution  0.01mV",
            "Accuracy",
            "  45Hz~1kHz  \u{00B1}(0.5%+30)",
            "  1kHz~10kHz  \u{00B1}(1.5%+30)",
            "Input Z  About 10M\u{03A9}",
            AC_MODE.notes[0],
            MANUAL,
        ] {
            assert!(
                texts.iter().any(|t| t == shown),
                "no {shown:?} in {texts:?}"
            );
        }
    }

    /// Folded, the heading stays and the narrow layout's one-line summary
    /// replaces the fields.
    #[test]
    fn a_folded_panel_shows_the_one_line_summary() {
        let texts = panel_texts(spec(AC_BANDS), false, SpecFields::default());
        for shown in [
            "Specifications",
            "Res: 0.01mV",
            "Acc: \u{00B1}(0.5%+30) 45Hz~1kHz",
            MANUAL,
        ] {
            assert!(
                texts.iter().any(|t| t == shown),
                "no {shown:?} in {texts:?}"
            );
        }
        for gone in [
            "Resolution  0.01mV",
            "Accuracy",
            "  1kHz~10kHz  \u{00B1}(1.5%+30)",
            "Input Z  About 10M\u{03A9}",
            AC_MODE.notes[0],
        ] {
            assert!(!texts.iter().any(|t| t == gone), "{gone:?} in {texts:?}");
        }
    }

    /// The one-line summary leaves out a field turned off in Settings, and
    /// with neither left the Manual link stands alone.
    #[test]
    fn the_summary_leaves_out_fields_turned_off() {
        let all = SpecFields::default();
        let no_accuracy = SpecFields {
            accuracy: false,
            ..all
        };
        let no_resolution = SpecFields {
            resolution: false,
            ..all
        };
        let neither = SpecFields {
            resolution: false,
            accuracy: false,
            ..all
        };
        let row = spec(AC_BANDS);
        assert_eq!(short_parts(Some(row), no_accuracy), ["Res: 0.01mV"]);
        assert_eq!(
            short_parts(Some(row), no_resolution),
            ["Acc: \u{00B1}(0.5%+30) 45Hz~1kHz"]
        );
        assert!(short_parts(Some(row), neither).is_empty());
        let texts = panel_texts(row, false, neither);
        assert!(texts.iter().any(|t| t == MANUAL), "{texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("Res:")), "{texts:?}");
    }

    /// A field turned off in Settings takes its own lines out of the unfolded
    /// panel, and nothing else; the Manual link stays.
    #[test]
    fn a_field_turned_off_hides_only_its_lines() {
        let lines = [
            "Resolution  0.01mV",
            "Accuracy",
            "  45Hz~1kHz  \u{00B1}(0.5%+30)",
            "  1kHz~10kHz  \u{00B1}(1.5%+30)",
            "Input Z  About 10M\u{03A9}",
            AC_MODE.notes[0],
        ];
        let all = SpecFields::default();
        let cases: [(SpecFields, &[&str]); 4] = [
            (
                SpecFields {
                    resolution: false,
                    ..all
                },
                &lines[0..1],
            ),
            (
                SpecFields {
                    accuracy: false,
                    ..all
                },
                &lines[1..4],
            ),
            (
                SpecFields {
                    input_impedance: false,
                    ..all
                },
                &lines[4..5],
            ),
            (
                SpecFields {
                    notes: false,
                    ..all
                },
                &lines[5..6],
            ),
        ];
        for (fields, hidden) in cases {
            let texts = panel_texts(spec(AC_BANDS), true, fields);
            for line in lines {
                assert_eq!(
                    texts.iter().any(|t| t == line),
                    !hidden.contains(&line),
                    "{line:?} with {fields:?}: {texts:?}"
                );
            }
            assert!(texts.iter().any(|t| t == MANUAL), "{texts:?}");
        }
    }

    /// A row whose manual prints no resolution shows its accuracy alone,
    /// unfolded and on one line.
    #[test]
    fn a_row_with_no_resolution_shows_only_its_accuracy() {
        const ROW: SpecInfo = SpecInfo {
            resolution: "",
            accuracy: DC_BAND,
        };
        let texts = panel_texts(&ROW, true, SpecFields::default());
        assert!(
            texts.iter().any(|t| t == "Accuracy  \u{00B1}(0.1%+5)"),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.starts_with("Resolution")),
            "{texts:?}"
        );
        assert_eq!(
            short_parts(Some(&ROW), SpecFields::default()),
            ["Acc: \u{00B1}(0.1%+5)"]
        );
    }

    /// The panel doesn't fold itself: a click anywhere on the heading row,
    /// the title or the triangle at the far end, is reported, and the caller
    /// flips the saved setting.
    #[test]
    fn a_click_on_the_heading_is_reported() {
        let ctx = crate::app::styled_context();
        let fields = SpecFields::default();
        let (texts, toggled) = panel_frame(&ctx, spec(DC_BAND), true, fields, Vec::new());
        assert!(!toggled);
        let (_, heading) = texts
            .iter()
            .find(|(text, _)| text == "Specifications")
            .unwrap();
        for at in [
            *heading + vec2(4.0, 4.0),
            Pos2::new(COLUMN_WIDTH - 12.0, heading.y + 4.0),
        ] {
            let (_, toggled) = panel_frame(&ctx, spec(DC_BAND), true, fields, click_at(at));
            assert!(toggled, "a click at {at:?} was missed");
        }
    }

    /// The title sits level with the fields under it, as the Statistics
    /// heading does; the fold triangle is at the other end of the row.
    #[test]
    fn the_title_is_level_with_the_fields() {
        let (texts, _) = panel_frame(
            &crate::app::styled_context(),
            spec(DC_BAND),
            true,
            SpecFields::default(),
            Vec::new(),
        );
        let x = |line: &str| {
            texts
                .iter()
                .find(|(text, _)| text == line)
                .map(|(_, at)| at.x)
                .unwrap_or_else(|| panic!("no {line:?} in {texts:?}"))
        };
        assert_eq!(x("Specifications"), x("Resolution  0.01mV"));
    }

    /// LPF V's one band holds only from 40Hz to 100Hz; the panel says so.
    #[test]
    fn a_lone_band_keeps_its_qualifier() {
        let texts = panel_texts(spec(LPF_BAND), true, SpecFields::default());
        let figure = texts
            .iter()
            .position(|t| t == "Accuracy  \u{00B1}(3.0%+50)");
        let after = &texts[figure.unwrap() + 1..];
        assert_eq!(after[..2], ["  ", "40Hz~100Hz (LPF)"], "{texts:?}");
    }

    #[test]
    fn a_dc_band_shows_the_figure_alone() {
        let texts = panel_texts(spec(DC_BAND), true, SpecFields::default());
        assert!(
            texts.iter().any(|t| t == "Accuracy  \u{00B1}(0.1%+5)"),
            "{texts:?}"
        );
    }

    /// Continuity and diode ship `accuracy: &[]`; the compact renderers must not
    /// index into it.
    #[test]
    fn empty_accuracy_yields_no_string() {
        assert_eq!(compact_accuracy_str(None, spec(&[])), None);
    }

    #[test]
    fn empty_accuracy_omits_the_accuracy_part() {
        let parts = short_parts(Some(spec(&[])), SpecFields::default());
        assert_eq!(parts, vec!["Res: 0.01mV".to_string()]);
    }

    /// A reading with no range row has no parts, so the one-line layouts
    /// show the Manual link alone.
    #[test]
    fn no_row_leaves_only_the_manual_link() {
        assert!(short_parts(None, SpecFields::default()).is_empty());
    }

    fn colors() -> ThemeColors {
        crate::settings::Settings::default().theme_colors(true)
    }

    /// The one line of `spec`, in English.
    fn line(ui: &egui::Ui, spec: Option<&'static SpecInfo>, captions: Captions) -> Node {
        let (l10n, colors) = (crate::l10n::english(), colors());
        let specs = Specs {
            cx: Cx::new(ui, &l10n, &colors),
            spec,
            mode_spec: None,
            manual_url: Some("https://example.com/manual"),
            fields: SpecFields::default(),
        };
        specs.line(captions, pt(11.0))
    }

    /// The one line of `accuracy` as it is drawn `width` wide: the texts of
    /// each of its lines, joined.
    fn drawn_line(
        accuracy: &'static [AccuracyBand],
        captions: Captions,
        width: f32,
    ) -> Vec<String> {
        let mut app = crate::app::test_support::test_app();
        let ctx = crate::app::styled_context();
        let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0));
        let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let node = line(ui, Some(spec(accuracy)), captions);
            show_plain(&mut app, ui, &node);
        });
        let mut lines: Vec<(f32, String)> = Vec::new();
        for drawn in crate::app::test_support::drawn_texts(&out) {
            match lines.last_mut() {
                Some((y, line)) if *y == drawn.pos.y => line.push_str(drawn.galley.text()),
                _ => lines.push((drawn.pos.y, drawn.galley.text().to_owned())),
            }
        }
        lines.into_iter().map(|(_, line)| line).collect()
    }

    /// The parts of the one line are set off from each other, and go on a line
    /// of their own whole, without what set them off.
    #[test]
    fn the_one_line_breaks_between_its_parts() {
        assert_eq!(
            drawn_line(DC_BAND, Captions::Short, 400.0),
            ["Res: 0.01mV  Acc: \u{00B1}(0.1%+5)  |  Manual \u{2197}"]
        );
        assert_eq!(
            drawn_line(AC_BANDS, Captions::Short, 230.0),
            [
                "Res: 0.01mV  Acc: \u{00B1}(0.5%+30) 45Hz~1kHz",
                "Manual \u{2197}"
            ]
        );
        assert_eq!(
            drawn_line(AC_BANDS, Captions::Short, 180.0),
            [
                "Res: 0.01mV",
                "Acc: \u{00B1}(0.5%+30) 45Hz~1kHz",
                "Manual \u{2197}"
            ]
        );
    }

    /// The one-line layouts carry the row's resolution and accuracy only.
    #[test]
    fn a_row_gives_resolution_and_accuracy_only() {
        let parts = short_parts(Some(spec(DC_BAND)), SpecFields::default());
        assert_eq!(
            parts,
            vec![
                "Res: 0.01mV".to_string(),
                "Acc: \u{00B1}(0.1%+5)".to_string(),
            ]
        );
    }

    /// The big meter's line spells its captions out.
    #[test]
    fn the_big_meter_line_has_long_captions() {
        assert_eq!(
            drawn_line(AC_BANDS, Captions::Long, 600.0),
            [
                "Resolution 0.01mV  |  Accuracy \u{00B1}(0.5%+30) 45Hz~1kHz  |  \
                 Manual \u{2197}"
            ]
        );
    }

    #[test]
    fn single_band_has_no_frequency_suffix() {
        assert_eq!(
            compact_accuracy_str(None, spec(DC_BAND)).as_deref(),
            Some("\u{00B1}(0.1%+5)")
        );
    }

    #[test]
    fn multi_band_appends_first_frequency_range() {
        assert_eq!(
            compact_accuracy_str(None, spec(AC_BANDS)).as_deref(),
            Some("\u{00B1}(0.5%+30) 45Hz~1kHz")
        );
    }

    #[test]
    fn a_figure_is_wrapped_in_plus_minus() {
        assert_eq!(accuracy_text(None, "0.4%+30"), "\u{00B1}(0.4%+30)");
        assert_eq!(accuracy_text(None, "2.5%"), "\u{00B1}(2.5%)");
    }

    /// The Brymen BM820s manual's "3dB" bounds the frequency response at
    /// the top of a band; a ± would read as a tolerance either side.
    #[test]
    fn a_db_response_stands_as_printed() {
        assert_eq!(accuracy_text(None, "3dB"), "3dB");
    }

    /// "Not specified", "Only for reference" and "reference only" are words
    /// the manual prints in the accuracy column, not a tolerance.
    #[test]
    fn a_word_accuracy_stands_as_printed() {
        for word in ["Not specified", "Only for reference", "reference only"] {
            assert_eq!(accuracy_text(None, word), word);
        }
        const WORD_FIRST: &[AccuracyBand] = &[
            AccuracyBand {
                freq_range: Some("10k~100kHz"),
                accuracy: "Only for reference",
            },
            AccuracyBand {
                freq_range: Some("45~1kHz"),
                accuracy: "0.6%+30",
            },
        ];
        assert_eq!(
            compact_accuracy_str(None, spec(WORD_FIRST)).as_deref(),
            Some("Only for reference 10k~100kHz")
        );
    }

    /// The manual's link is set off from the summary, on its line, and stands
    /// alone where there is no summary or a line to itself.
    #[test]
    fn the_summary_is_set_off_from_the_manual_link() {
        let texts = |spec, width| {
            let ctx = crate::app::styled_context();
            let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 200.0));
            let mut app = crate::app::test_support::test_app();
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let line = line(ui, spec, Captions::Short);
                show_plain(&mut app, ui, &line);
            });
            let texts = crate::app::test_support::drawn_texts(&out).into_iter();
            let texts = texts.map(|t| t.galley.text().trim().to_owned());
            texts.filter(|t| !t.is_empty()).collect::<Vec<_>>()
        };
        let summary = ["Res: 0.01mV", "Acc: \u{00B1}(0.1%+5)"];
        let [res, acc] = summary;
        assert_eq!(texts(Some(spec(DC_BAND)), 400.0), [res, acc, "|", MANUAL]);
        let folded = texts(Some(spec(DC_BAND)), 70.0);
        assert!(!folded.contains(&"|".to_owned()), "{folded:?}");
        assert_eq!(texts(None, 400.0), [MANUAL]);
    }
}
