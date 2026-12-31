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
    let parts = summary_parts(&crate::l10n::english(), spec, fields);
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
            cx: Cx::new(ui, l10n, colors),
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
        let parts = summary_parts(l10n, Some(spec), fields);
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
fn line(ui: &egui::Ui, spec: Option<&'static SpecInfo>) -> Node {
    let (l10n, colors) = (crate::l10n::english(), colors());
    let specs = Specs {
        cx: Cx::new(ui, &l10n, colors),
        spec,
        mode_spec: None,
        manual_url: Some("https://example.com/manual"),
        fields: SpecFields::default(),
    };
    specs.line(pt(SMALL_TEXT_SIZE))
}

/// The one line of `accuracy` as it is drawn `width` wide: the texts of
/// each of its lines, joined.
fn drawn_line(accuracy: &'static [AccuracyBand], width: f32) -> Vec<String> {
    let mut app = crate::app::test_support::test_app();
    let ctx = crate::app::styled_context();
    let screen = egui::Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0));
    let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
        let node = line(ui, Some(spec(accuracy)));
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
        drawn_line(DC_BAND, 400.0),
        ["Res: 0.01mV  Acc: \u{00B1}(0.1%+5)  |  Manual \u{2197}"]
    );
    assert_eq!(
        drawn_line(AC_BANDS, 230.0),
        [
            "Res: 0.01mV  Acc: \u{00B1}(0.5%+30) 45Hz~1kHz",
            "Manual \u{2197}"
        ]
    );
    assert_eq!(
        drawn_line(AC_BANDS, 180.0),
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
            let line = line(ui, spec);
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
