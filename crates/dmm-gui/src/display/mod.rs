//! The reading: what it is made of (`column`), as large as a window lets it be
//! (`big`), with the sub-values that are folded (`aux_fold`) or scroll
//! (`aux_scroll`), the lists on its mode line (`readout`), and what a screen
//! reader says of it (`text`).

mod aux_fold;
mod aux_scroll;
mod big;
mod column;
mod readout;
mod text;

use dmm_lib::alarm::Zone;
use dmm_lib::flags::Flag;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{Color32, Ui};
use std::borrow::Cow;
use std::sync::Arc;

use crate::a11y::AnnouncePolicy;
use crate::layout::Cx;
use crate::theme::ThemeColors;
pub(crate) use aux_fold::{AuxFold, AuxShown, CornerWarnings, Folded, pin_id, warns};
pub(crate) use big::{Around, Notice, UNDER_READING, big_reading};
pub(crate) use column::{DASHES, aux_color, reading};
pub use readout::{ReadoutChoices, ReadoutPick};
use text::{format_value_display, live_region_context, live_region_fingerprint, live_region_label};
pub(crate) use text::{spoken_amount, spoken_unit};

/// Base font size for the primary reading in the wide (side panel) layout.
pub(crate) const BASE_READING_FONT_SIZE: f32 = 36.0;

/// Minimum font size for the big meter scaled reading. Smaller than
/// `BASE_READING_FONT_SIZE` so the window can shrink to a tiny widget.
pub(crate) const MIN_BIG_METER_FONT_SIZE: f32 = 12.0;

/// Font size for the primary reading in the compact (narrow) layout.
const COMPACT_READING_FONT_SIZE: f32 = 28.0;

/// Floor for the readout's secondary text: the sub-value rows and the big
/// meter's connection notice. Both derive their size from the caller's
/// reading size, which shrinks to `MIN_BIG_METER_FONT_SIZE` in a tiny big-meter
/// window; without this floor the derived size would fall under the 11 pt
/// minimum `.claude/rules/gui.md` sets.
const MIN_AUX_FONT_SIZE: f32 = 11.0;

/// What the app adds to the meter's reading: whether a software transform
/// re-expressed it, and where it lies against the alarm's limits. Both get a
/// badge after the meter's own and a phrase in the spoken label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct ReadingState {
    pub(crate) scaled: bool,
    /// An alarm is set, so the flags row keeps room for its badge.
    pub(crate) alarm_set: bool,
    /// Where the reading lies against the limits; `None` while no alarm is
    /// judging it.
    pub(crate) alarm: Option<Zone>,
    /// How often a screen reader hears the reading.
    pub(crate) announce: AnnouncePolicy,
}

impl ReadingState {
    #[cfg(test)]
    pub(crate) const PLAIN: Self = Self {
        scaled: false,
        alarm_set: false,
        alarm: None,
        announce: AnnouncePolicy::DEFAULT,
    };
    #[cfg(test)]
    pub(crate) const SCALED: Self = Self {
        scaled: true,
        ..Self::PLAIN
    };

    /// Whether the reading is past one of the alarm's limits.
    fn past_limit(self) -> bool {
        matches!(self.alarm, Some(Zone::Above | Zone::Below))
    }

    /// The badge of a reading past a limit. Not `HIGH` or `LOW`, which read
    /// as the meter's own flags (`LOW BAT`).
    fn limit_badge(self, l10n: &Localizer) -> Option<Cow<'_, str>> {
        match self.alarm? {
            Zone::Above => Some(tr!(l10n, "reading-badge-above")),
            Zone::Below => Some(tr!(l10n, "reading-badge-below")),
            Zone::Inside => None,
        }
    }

    /// The reading's colour: the error colour while past a limit, beside
    /// the badge that says so.
    fn reading_color(self, tc: &ThemeColors) -> Color32 {
        if self.past_limit() {
            tc.status_error()
        } else {
            tc.reading()
        }
    }
}

/// What every reading layout draws with, whatever the reading: the language,
/// the theme, what the app adds to the reading and what the meter can be
/// switched to.
#[derive(Clone, Copy)]
pub(crate) struct ReadingCtx<'a> {
    pub(crate) l10n: &'a Arc<Localizer>,
    pub(crate) tc: &'a ThemeColors,
    pub(crate) state: ReadingState,
    pub(crate) choices: ReadoutChoices<'a>,
    /// The registry id of the meter whose readings these are, where known.
    pub(crate) meter: Option<&'static str>,
    /// Which of the reading's sub-values are drawn, and which are said.
    pub(crate) aux: &'a AuxShown,
}

impl<'a> ReadingCtx<'a> {
    fn cx(&self, ui: &'a Ui) -> Cx<'a> {
        Cx::new(ui, self.l10n, self.tc)
    }
}

/// Size of the mode line relative to the reading value above or beside it.
const MODE_SIZE_RATIO: f32 = 0.4;

/// Largest font a readout selector's popup entries use. The readout itself
/// follows the reading — a 200 px big-meter reading puts it at 80 px — but
/// the popup is a list to pick from, and stays list-sized.
const MAX_CHOICE_POPUP_FONT_SIZE: f32 = 18.0;

/// Badge color for a flag: hazard in the error color, the conditions that
/// cast doubt on the reading in the warning color, the rest in accent.
fn badge_tone(flag: Flag, tc: &ThemeColors) -> Color32 {
    match flag {
        Flag::HvWarning => tc.status_error(),
        Flag::LowBattery | Flag::LeadError | Flag::Void => tc.recording_full_warning(),
        Flag::Hold
        | Flag::Rel
        | Flag::AutoRange
        | Flag::Min
        | Flag::Max
        | Flag::Avg
        | Flag::PeakMax
        | Flag::PeakMin
        | Flag::Comp
        | Flag::Record
        | Flag::LoZ
        | Flag::AtLoad
        | Flag::Dc => tc.accent(),
    }
}

/// The colour of the value in the layouts that size it: the alarm's verdict
/// on a number, the error colour over range, the plain reading colour for
/// what is not a number.
fn value_color(m: &Measurement, tc: &ThemeColors, state: ReadingState) -> Color32 {
    match &m.value {
        MeasuredValue::Normal(_) => state.reading_color(tc),
        MeasuredValue::Overload => tc.status_error(),
        MeasuredValue::NcvLevel(_)
        | MeasuredValue::NoReading(_)
        | MeasuredValue::Verdict { .. }
        | MeasuredValue::Absent => tc.reading(),
    }
}

/// The largest the reading is drawn in a column, in percent of
/// [`BASE_READING_FONT_SIZE`].
pub(crate) const MAX_READING_PCT: u32 = 300;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{a11y, click_frames, headless_frame, to_rect};
    use crate::listbox::LIVE_CHOICE_MARK;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::AuxValue;
    use dmm_lib::protocol::{Choice, MeterKey, Setting};
    use eframe::egui::{Vec2, vec2};
    use std::borrow::Cow;

    /// The English the tests read the display in.
    fn en() -> &'static Arc<Localizer> {
        static EN: std::sync::LazyLock<Arc<Localizer>> =
            std::sync::LazyLock::new(crate::l10n::english);
        &EN
    }

    /// Every sub-value drawn.
    fn all_shown() -> &'static AuxShown {
        static ALL: std::sync::LazyLock<AuxShown> = std::sync::LazyLock::new(|| AuxShown {
            pin: true,
            ..AuxShown::default()
        });
        &ALL
    }

    /// A reading drawn in English, with no transform or alarm on it.
    pub(super) fn plain<'a>(tc: &'a ThemeColors, choices: ReadoutChoices<'a>) -> ReadingCtx<'a> {
        ReadingCtx {
            l10n: en(),
            tc,
            state: ReadingState::PLAIN,
            choices,
            meter: None,
            aux: all_shown(),
        }
    }

    /// Build a sub-value the way the protocols do: digits in `display_raw`,
    /// unit empty when it matches the main reading's.
    pub(super) fn aux(label: &'static str, display: &str, unit: &'static str) -> AuxValue {
        AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(display.trim().parse().unwrap_or(0.0)),
            unit: unit.into(),
            display_raw: Some(display.to_string()),
            elapsed_secs: None,
        }
    }

    /// While an alarm is set there is as much room beside the mode with the
    /// reading inside the limits as past either one, so nothing moves.
    #[test]
    fn the_limit_badge_keeps_its_room() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m = ranged_reading();
        let places = |alarm: Option<Zone>, alarm_set: bool| {
            let state = ReadingState {
                alarm_set,
                alarm,
                ..ReadingState::PLAIN
            };
            let cx = ReadingCtx {
                state,
                ..plain(&tc, Default::default())
            };
            // The value beside the mode is as large as the width allows.
            let mut drawn = big(vec2(500.0, 100.0), &cx, &m);
            drawn.retain(|(text, _)| !["HI LIMIT", "LO LIMIT", ""].contains(&&**text));
            drawn
        };
        let inside = places(Some(Zone::Inside), true);
        let free = places(None, false);
        assert!(at(&inside, "5.678").width() < at(&free, "5.678").width());
        assert_eq!(places(Some(Zone::Above), true), inside);
        assert_eq!(places(Some(Zone::Below), true), inside);
        assert_eq!(places(None, true), inside, "idle or no number");
    }

    /// The sizes that have the big meter put the mode line beside the value,
    /// under it, and past sub-values beside it.
    const BIG: [(&str, Vec2); 3] = [
        ("big line", vec2(700.0, 60.0)),
        ("big under", vec2(300.0, 900.0)),
        ("big beside", vec2(1998.0, 275.0)),
    ];

    /// What stands on one line is level: a list's readout, a plain label and a
    /// badge, a sub-value's name and its value, and the three blocks of a
    /// reading on one line with its sub-values.
    #[test]
    fn what_is_on_one_line_is_level() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let ranges_offered = range_choices();
        let cx = plain(&tc, ranges(&ranges_offered));
        let mut m = ranged_reading();
        m.aux_values = vec![aux("T2", "24.10", "\u{00B0}C"), aux("T1", "23.50", "")];
        for (layout, size) in BIG {
            let drawn = big(size, &cx, &m);
            let centre = |text: &str| at(&drawn, text).center().y;
            let level = |a: &str, b: &str| {
                let off = (centre(a) - centre(b)).abs();
                assert!(off <= 1.5, "{layout}: {a} and {b} are {off} pt apart");
            };
            level("DC V", "22V");
            level("DC V", "AUTO");
            level("T2", "24.10");
            level("T1", "23.50");
            if layout == "big beside" {
                level("5.678", "DC V");
                let rows = at(&drawn, "T2").union(at(&drawn, "23.50"));
                let off = (rows.center().y - centre("5.678")).abs();
                assert!(off <= 1.5, "the sub-values are {off} pt off");
            }
        }
    }

    /// A reading with `rows` sub-values, `Sub 1` first.
    fn reading_with_subs(rows: usize) -> Measurement {
        let mut m = ranged_reading();
        m.aux_values = (1..=rows)
            .map(|i| {
                let mut a = aux("", "1.025", "");
                a.label = format!("Sub {i}").into();
                a
            })
            .collect();
        m
    }

    /// The texts a frame drew, and where.
    type Drawn = Vec<(String, egui::Rect)>;

    /// One frame of `m` in an area of `size`: in the big meter, or in a
    /// column whose value is `pct` percent of its size.
    fn draw_in(
        ctx: &egui::Context,
        size: Vec2,
        big: bool,
        pct: u32,
        cx: &ReadingCtx<'_>,
        m: &Measurement,
    ) -> Drawn {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let out = headless_frame(ctx, Some(screen), None, vec![], |ui| {
            if big {
                column::tests::draw_big(ui, cx, Some(m), None);
            } else {
                let size = BASE_READING_FONT_SIZE * pct as f32 / 100.0;
                column::tests::draw(ui, cx, Some(m), Some(size));
                ui.label("below");
            }
        });
        crate::app::test_support::drawn_texts(&out)
            .into_iter()
            .map(|t| {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                // A wrapped row's label starts at the row's edge.
                let first = t.galley.rows[0].rect().translate(t.pos.to_vec2());
                let rect = egui::Rect::from_min_max(first.min, rect.max);
                (t.galley.text().trim().to_owned(), rect)
            })
            .collect()
    }

    /// `m` in the big meter, in a window of its own of `size`.
    fn big(size: Vec2, cx: &ReadingCtx<'_>, m: &Measurement) -> Drawn {
        draw_in(&crate::app::styled_context(), size, true, 100, cx, m)
    }

    fn at(drawn: &Drawn, text: &str) -> egui::Rect {
        drawn
            .iter()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("no {text:?} in {drawn:?}"))
            .1
    }

    /// Where the mode line is stacked with the reading it stands right under
    /// the value, over every sub-value and the line that folds the rest;
    /// where it is beside the value it stays there, after sub-values that
    /// are beside it too.
    #[test]
    fn the_stacked_mode_line_is_right_under_the_value() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let (modes, ranges) = (two_choices(), range_choices());
        let offered = ReadoutChoices {
            mode: &modes,
            range: &ranges,
            ..ReadoutChoices::default()
        };
        #[derive(Debug, PartialEq)]
        enum Form {
            Stacked,
            ModeBeside,
            AllBeside,
        }
        use Form::*;
        let mut all_beside = 0;
        for (big, w, h, want) in [
            (false, 230.0, 800.0, Stacked),
            (false, 700.0, 800.0, ModeBeside),
            (true, 300.0, 900.0, Stacked),
            (true, 1998.0, 275.0, AllBeside),
        ] {
            for rows in [1, 3, 15] {
                for choices in [ReadoutChoices::default(), offered] {
                    for folded in [false, true] {
                        let case = format!("{rows} in {w}x{h}, folded {folded}");
                        let m = reading_with_subs(rows);
                        let mut shown = all_shown().clone();
                        if folded {
                            if rows < 15 {
                                continue;
                            }
                            shown.rows = Some(reading_with_subs(4));
                            shown.fold = Some(AuxFold {
                                count: 11,
                                unfolded: false,
                                warnings: Vec::new(),
                            });
                        }
                        let cx = ReadingCtx {
                            aux: &shown,
                            ..plain(&tc, choices)
                        };
                        let ctx = crate::app::styled_context();
                        let mut drawn = Vec::new();
                        for _ in 0..4 {
                            drawn = draw_in(&ctx, vec2(w, h), big, 100, &cx, &m);
                        }
                        let (value, mode) = (at(&drawn, "5.678"), at(&drawn, "DC V"));
                        let subs: Vec<_> = drawn
                            .iter()
                            .filter(|(t, _)| t.starts_with("Sub ") || t.contains("11 more"))
                            .map(|(_, rect)| *rect)
                            .collect();
                        assert_eq!(subs.len(), if folded { 5 } else { rows }, "{case}");
                        let form = if mode.top() >= value.bottom() {
                            Stacked
                        } else if subs[0].top() >= value.bottom() {
                            ModeBeside
                        } else {
                            AllBeside
                        };
                        // In the wide window the rows can take one line.
                        if want == AllBeside {
                            assert_ne!(form, Stacked, "{case}");
                            all_beside += usize::from(form == AllBeside);
                        } else {
                            assert_eq!(form, want, "{case}");
                        }
                        for sub in subs {
                            let ok = match form {
                                Stacked => sub.top() >= mode.bottom() - 1.0,
                                ModeBeside => mode.left() > value.right(),
                                AllBeside => {
                                    value.right() < sub.left() && sub.right() < mode.left()
                                }
                            };
                            assert!(ok, "{case}: {value:?}, {mode:?}, {sub:?}");
                        }
                    }
                }
            }
        }
        assert!(all_beside > 0, "nothing beside the value");
    }

    /// Ask `turned` of the widths from `from` to `to`, `stride` apart, and
    /// `step` apart between two it answers differently for.
    fn sweep(from: i32, to: i32, stride: i32, step: i32, turned: &mut impl FnMut(i32) -> bool) {
        let mut last = turned(from);
        for width in (from + stride..to).step_by(stride as usize) {
            let now = turned(width);
            if now != last {
                for between in (width - stride + step..width).step_by(step as usize) {
                    turned(between);
                }
            }
            last = now;
        }
    }

    /// Badges that come and go wrap the mode line, or push it from beside
    /// the value to under it, at one width or another. The sub-values move
    /// once at most for it, seen frame by frame, until the mode changes or
    /// the column does. In a column
    /// without sub-values the line takes what it needs. The
    /// widths go in strides, and finer where one starts or stops moving them.
    #[test]
    fn badges_coming_and_going_move_the_sub_values_once_at_most() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let (mut moved, mut gave_back) = (0, 0);
        for (big, pct) in [(false, 100), (false, 220), (true, 100)] {
            for rows in [0, 1, 3] {
                let mut moves = |width: i32| {
                    let case = format!("big {big}, {pct} %, {width} pt, {rows}");
                    let size = vec2(width as f32, 900.0);
                    let quiet = reading_with_subs(rows);
                    let mut lit = quiet.clone();
                    lit.flags.hold = true;
                    lit.flags.rel = true;
                    let ctx = crate::app::styled_context();
                    let frames = |m: &Measurement, limit: bool| -> Vec<Drawn> {
                        let state = ReadingState {
                            alarm_set: true,
                            alarm: limit.then_some(Zone::Above),
                            ..ReadingState::PLAIN
                        };
                        let cx = ReadingCtx {
                            state,
                            ..plain(&tc, ReadoutChoices::default())
                        };
                        (0..5)
                            .map(|_| draw_in(&ctx, size, big, pct, &cx, m))
                            .collect()
                    };
                    let settled = frames(&quiet, false).pop().unwrap();
                    // What is under the reading, and its first sub-value.
                    let probe = if rows > 0 { "Sub 1" } else { "below" };
                    let start = at(&settled, probe).top();
                    let mut tops = vec![start];
                    for _ in 0..2 {
                        for (m, limit) in [(&lit, true), (&quiet, false)] {
                            tops.extend(frames(m, limit).iter().map(|d| at(d, probe).top()));
                        }
                    }
                    let last = *tops.last().unwrap();
                    tops.dedup_by(|a, b| (*a - *b).abs() < 0.1);
                    if big {
                        // The reading is not to change size each time.
                        assert!(tops.len() <= 2, "{case}: {tops:?}");
                    } else if rows == 0 {
                        // Where the line only just fits beside the value it
                        // stays under it.
                        let stayed = tops.len() == 2;
                        assert!(last == start || stayed, "{case}: {tops:?}");
                        gave_back += usize::from(last == start && tops.len() > 1);
                        return tops.len() > 1;
                    }
                    assert!(tops.len() <= 2, "{case}: {tops:?}");
                    if tops.len() == 2 {
                        moved += 1;
                        let mut other = quiet.clone();
                        other.mode = "AC V".into();
                        frames(&other, false);
                        let again = frames(&quiet, false).pop().unwrap();
                        assert_eq!(at(&again, probe).top(), start, "{case}: another mode");
                    }
                    tops.len() == 2
                };
                sweep(150, 700, 24, 6, &mut moves);
            }
        }
        assert!(moved > 20 && gave_back > 10, "{moved}, {gave_back}");
    }

    /// A unit and a range's name changing back and forth, in a column of any
    /// width and at two sizes: the digits, the mode and what is under them
    /// each move once at most, when the longer ones first show, also where
    /// the line only just fits beside the value, or the value the column.
    /// An overload in between keeps the room. The widths go in strides, and
    /// finer where the mode starts or stops moving.
    #[test]
    fn a_unit_changing_moves_nothing_twice_at_any_width() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let (modes, ranges) = (two_choices(), range_choices());
        let offered = ReadoutChoices {
            mode: &modes,
            range: &ranges,
            ..ReadoutChoices::default()
        };
        let reading = |rows: usize, unit: &'static str, range: &'static str| {
            let mut m = reading_with_subs(rows);
            (m.unit, m.range_label) = (unit.into(), range.into());
            m
        };
        let mut moved = 0;
        let cases = [(100, ReadoutChoices::default()), (220, offered)];
        for (pct, choices) in cases {
            let cx = plain(&tc, choices);
            for rows in [0, 1, 3] {
                let mut moves = |width: i32| {
                    let ctx = crate::app::styled_context();
                    let frames = |m: &Measurement| -> Vec<Drawn> {
                        let size = vec2(width as f32, 900.0);
                        (0..3)
                            .map(|_| draw_in(&ctx, size, false, pct, &cx, m))
                            .collect()
                    };
                    let volts = reading(rows, "V", "2.2V");
                    let millivolts = reading(rows, "mV", "220mV");
                    let mut over = millivolts.clone();
                    over.value = MeasuredValue::Overload;
                    let start = frames(&volts).pop().unwrap();
                    let settled = frames(&millivolts).pop().unwrap();
                    let digits = |drawn: &Drawn| drawn[0].1;
                    let case = format!("{pct} %, {width} pt, {rows} rows");
                    assert_eq!(digits(&settled).min, digits(&start).min, "{case}");
                    let mode_moved = at(&settled, "DC V") != at(&start, "DC V");
                    moved += usize::from(mode_moved);
                    for m in [&over, &volts, &millivolts, &volts] {
                        for drawn in frames(m) {
                            assert_eq!(digits(&drawn), digits(&settled), "{case}: digits");
                            for probe in ["DC V", "below"] {
                                let (now, then) = (at(&drawn, probe), at(&settled, probe));
                                assert_eq!(now, then, "{case}: {probe}");
                            }
                        }
                    }
                    mode_moved
                };
                sweep(150, 900, 40, 5, &mut moves);
            }
        }
        assert!(moved > 50, "{moved}");
    }

    // ---- the mode selector ------------------------------------------------

    use crate::app::test_support::{key_tap, key_tap_with};
    use eframe::egui;
    use eframe::egui::accesskit::{Node, NodeId, Role, Toggled};

    fn choice(id: u16, label: &'static str, current: bool) -> Choice {
        Choice {
            id,
            label: Cow::Borrowed(label),
            current,
        }
    }

    /// Two entries for one dial position, the fixture's own mode live so the
    /// readout and the marked entry agree.
    fn two_choices() -> Vec<Choice> {
        vec![
            choice(0x1111, "DC V", true),
            choice(0x1121, "AC V Hz", false),
        ]
    }

    /// Auto plus a two-rung ladder, the meter auto-ranging — what the mock
    /// reports on its DC V position before anything is picked.
    fn range_choices() -> Vec<Choice> {
        vec![
            choice(0, "Auto", true),
            choice(1, "2.2V", false),
            choice(2, "22V", false),
        ]
    }

    /// Only the mode readout has something to offer.
    fn modes(choices: &[Choice]) -> ReadoutChoices<'_> {
        ReadoutChoices {
            mode: choices,
            range: &[],
            keys: &[],
            plain: false,
        }
    }

    /// Only the range readout has.
    fn ranges(choices: &[Choice]) -> ReadoutChoices<'_> {
        ReadoutChoices {
            mode: &[],
            range: choices,
            keys: &[],
            plain: false,
        }
    }

    /// A reading on the mock's DC V position: 22 V rung, auto-ranging, so the
    /// range readout has a label to show whether or not it can be switched.
    fn ranged_reading() -> Measurement {
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(5.678),
            "V",
            StatusFlags {
                auto_range: true,
                ..StatusFlags::default()
            },
        );
        m.range_label = Cow::Borrowed("22V");
        m
    }

    /// The layouts the readout appears in: in a column its value and its mode
    /// line stacked, on one line, and the short reading; and in the big meter.
    const LAYOUTS: [&str; 6] = [
        "stacked",
        "line",
        "short",
        "big line",
        "big under",
        "big beside",
    ];

    /// Draw `m` in a `layout`, and say what was picked on it.
    fn draw_reading(
        ui: &mut Ui,
        layout: &str,
        m: &Measurement,
        choices: ReadoutChoices<'_>,
    ) -> Option<ReadoutPick> {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let cx = plain(&tc, choices);
        let size = match (layout, BIG.iter().find(|(name, _)| *name == layout)) {
            (_, Some((_, size))) => *size,
            ("stacked", _) => vec2(230.0, 800.0),
            _ => vec2(700.0, 800.0),
        };
        let place = egui::Rect::from_min_size(ui.max_rect().min, size);
        let place = egui::UiBuilder::new().max_rect(place);
        let draw = |ui: &mut Ui| match layout {
            "short" => column::tests::draw(ui, &cx, Some(m), None),
            "stacked" | "line" => {
                column::tests::draw(ui, &cx, Some(m), Some(BASE_READING_FONT_SIZE))
            }
            _ => column::tests::draw_big(ui, &cx, Some(m), None),
        };
        ui.scope_builder(place, draw).inner
    }

    /// One headless frame with AccessKit on: what `draw` returned, the
    /// frame's accessibility nodes and the focused one — the one place a
    /// test can see which widgets were drawn, what they are called, where
    /// they are, and which has the keyboard.
    struct Frame {
        picked: Option<ReadoutPick>,
        nodes: Vec<(NodeId, Node)>,
        focus: Option<NodeId>,
    }

    fn run_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        draw: impl FnMut(&mut Ui) -> Option<ReadoutPick>,
    ) -> Frame {
        run_frame_at(ctx, None, events, draw)
    }

    /// [`run_frame`] at input time `time`, for what is paced in real time.
    fn run_frame_at(
        ctx: &egui::Context,
        time: Option<f64>,
        events: Vec<egui::Event>,
        mut draw: impl FnMut(&mut Ui) -> Option<ReadoutPick>,
    ) -> Frame {
        ctx.enable_accesskit();
        let mut picked = None;
        let out = headless_frame(ctx, None, time, events, |ui| picked = draw(ui));
        let (nodes, focus) = a11y(&out);
        Frame {
            picked,
            nodes,
            focus,
        }
    }

    fn node_with_role(nodes: &[(NodeId, Node)], role: Role) -> Option<&(NodeId, Node)> {
        nodes.iter().find(|(_, n)| n.role() == role)
    }

    fn node_labelled<'a>(nodes: &'a [(NodeId, Node)], label: &str) -> Option<&'a Node> {
        nodes
            .iter()
            .map(|(_, n)| n)
            .find(|n| n.label() == Some(label))
    }

    fn node_id_labelled(nodes: &[(NodeId, Node)], label: &str) -> Option<NodeId> {
        nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(id, _)| *id)
    }

    /// Every node under `root`, however deep.
    fn descendants(nodes: &[(NodeId, Node)], root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut todo = vec![root];
        while let Some(id) = todo.pop() {
            if let Some((_, n)) = nodes.iter().find(|(nid, _)| *nid == id) {
                for child in n.children() {
                    out.push(*child);
                    todo.push(*child);
                }
            }
        }
        out
    }

    fn centre(node: &Node) -> egui::Pos2 {
        to_rect(node.bounds().expect("drawn widgets have bounds")).center()
    }

    /// Click `pos` the way a mouse does — move, press, release on successive
    /// frames — and return the release frame.
    fn click(
        ctx: &egui::Context,
        pos: egui::Pos2,
        mut draw: impl FnMut(&mut Ui) -> Option<ReadoutPick>,
    ) -> Frame {
        let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Primary);
        run_frame(ctx, moved, &mut draw);
        run_frame(ctx, pressed, &mut draw);
        run_frame(ctx, released, &mut draw)
    }

    /// Meters without remote mode selection keep the readout they had: a
    /// plain label, no combo box anywhere, nothing to report.
    #[test]
    fn the_mode_readout_stays_a_label_without_choices() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, layout, &m, ReadoutChoices::default())
            });
            assert_eq!(f.picked, None, "{layout}");
            assert!(
                node_with_role(&f.nodes, Role::ComboBox).is_none(),
                "{layout}: a combo box was drawn with no choices"
            );
            assert!(
                f.nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::Label && n.value() == Some("DC V")),
                "{layout}: the mode label is missing"
            );
        }
    }

    /// The single-variant UT181A dials (Ohm, nS, Cap, Hz, Duty, Pulse Width)
    /// report one choice: the mode the meter is already in. A dropdown whose
    /// only entry is selected has nothing to offer, so the readout stays the
    /// plain label — the same as a meter that cannot switch at all.
    #[test]
    fn the_mode_readout_stays_a_label_with_only_the_live_mode() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = [choice(0x5111, "DC V", true)];
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, layout, &m, modes(&choices))
            });
            assert_eq!(f.picked, None, "{layout}");
            assert!(
                node_with_role(&f.nodes, Role::ComboBox).is_none(),
                "{layout}: a combo box was drawn for the live mode alone"
            );
            assert!(
                f.nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::Label && n.value() == Some("DC V")),
                "{layout}: the mode label is missing"
            );
        }
    }

    /// With choices the readout is a combo box a screen reader calls "Mode"
    /// whose value is the live mode, outside the spoken reading.
    #[test]
    fn the_mode_readout_becomes_a_named_combo_with_choices() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = two_choices();
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, layout, &m, modes(&choices))
            });
            assert_eq!(f.picked, None, "{layout}: drawing is not picking");
            let nodes = &f.nodes;
            let (combo_id, combo) = node_with_role(nodes, Role::ComboBox)
                .unwrap_or_else(|| panic!("{layout}: no combo box"));
            assert_eq!(combo.label(), Some("Mode"), "{layout}");
            assert_eq!(combo.value(), Some("DC V"), "{layout}");
            let (reading, _) = spoken_reading(nodes, layout);
            assert!(
                !descendants(nodes, reading).contains(combo_id),
                "{layout}: the selector is inside the spoken reading"
            );
        }
    }

    /// The one live node in the frame, the spoken reading, checked for what
    /// lets a screen reader hear it at all: a leaf (children would inherit
    /// its live setting and each announce on its own), a role AccessKit does
    /// not filter out (it drops `GenericContainer`), bounds, and the whole
    /// sentence as its value.
    fn spoken_reading<'a>(nodes: &'a [(NodeId, Node)], what: &str) -> (NodeId, &'a Node) {
        let live: Vec<&(NodeId, Node)> = nodes
            .iter()
            .filter(|(_, n)| n.live().is_some_and(|l| l != egui::accesskit::Live::Off))
            .collect();
        let [(id, node)] = live[..] else {
            panic!("{what}: want exactly one live node, got {}", live.len());
        };
        assert_eq!(
            *id,
            crate::a11y::reading_region_id().accesskit_id(),
            "{what}: the live node is not the spoken reading"
        );
        assert_eq!(node.role(), Role::Label, "{what}");
        assert!(
            node.children().is_empty(),
            "{what}: the spoken reading has children"
        );
        assert!(
            node.bounds().is_some(),
            "{what}: the spoken reading has no bounds"
        );
        (*id, node)
    }

    /// A reading that changes within the interval reaches the screen reader
    /// when the interval runs out, not before.
    #[test]
    fn a_new_value_waits_for_the_interval() {
        let ctx = crate::app::styled_context();
        let reading = |v: f64| {
            let mut m =
                Measurement::test_fixture(MeasuredValue::Normal(v), "V", StatusFlags::default());
            m.display_raw = Some(v.to_string());
            m
        };
        let said = |time: f64, v: f64| {
            let m = reading(v);
            let f = run_frame_at(&ctx, Some(time), vec![], |ui| {
                draw_reading(ui, "stacked", &m, modes(&[]))
            });
            let (_, node) = spoken_reading(&f.nodes, &format!("t={time}"));
            node.value().unwrap_or_default().to_owned()
        };
        let first = said(0.0, 1.234);
        assert!(first.contains("1.234"), "{first:?}");
        assert!(
            said(1.0, 5.678).contains("1.234"),
            "held inside the interval"
        );
        assert!(said(5.1, 5.678).contains("5.678"), "shown once it ran out");
    }

    /// Whether `id` or a node above it is hidden from screen readers.
    fn hidden(nodes: &[(NodeId, Node)], id: NodeId) -> bool {
        let mut at = Some(id);
        while let Some(id) = at {
            let Some((_, node)) = nodes.iter().find(|(nid, _)| *nid == id) else {
                return false;
            };
            if node.is_hidden() {
                return true;
            }
            at = nodes
                .iter()
                .find(|(_, n)| n.children().contains(&id))
                .map(|(pid, _)| *pid);
        }
        false
    }

    /// Every layout, with a selector or without, and the placeholder speaks
    /// from the one leaf: nothing inside the row it lies over is live, and
    /// the labels that draw the reading and its sub-values are hidden from
    /// screen readers, the selector not.
    #[test]
    fn every_layout_speaks_the_reading_from_one_leaf() {
        let mut m = ranged_reading();
        m.aux_values.push(aux("Frequency", "60.000", "Hz"));
        let choices = two_choices();
        for layout in LAYOUTS {
            for (offer, picks) in [("with a selector", modes(&choices)), ("plain", modes(&[]))] {
                let ctx = crate::app::styled_context();
                let f = run_frame(&ctx, vec![], |ui| draw_reading(ui, layout, &m, picks));
                let what = format!("{layout}, {offer}");
                let (leaf, node) = spoken_reading(&f.nodes, &what);
                let said = node.value().unwrap_or_default();
                assert!(
                    said.contains("5.678") && said.contains("DC volts") && said.contains("60.000"),
                    "{what}: {said:?}"
                );
                assert!(
                    !hidden(&f.nodes, leaf),
                    "{what}: the spoken reading is hidden"
                );
                for copy in ["5.678", "60.000"] {
                    let labels: Vec<NodeId> = f
                        .nodes
                        .iter()
                        .filter(|(id, n)| {
                            *id != leaf && n.value().is_some_and(|v| v.contains(copy))
                        })
                        .map(|(id, _)| *id)
                        .collect();
                    assert!(!labels.is_empty(), "{what}: no label draws {copy}");
                    for id in labels {
                        assert!(
                            hidden(&f.nodes, id),
                            "{what}: the {copy} label is not hidden"
                        );
                    }
                }
                if let Some((combo, _)) = node_with_role(&f.nodes, Role::ComboBox) {
                    assert!(!hidden(&f.nodes, *combo), "{what}: the selector is hidden");
                }
            }
        }
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let f = run_frame(&ctx, vec![], |ui| {
            column::tests::draw(
                ui,
                &plain(&tc, modes(&[])),
                None,
                Some(BASE_READING_FONT_SIZE),
            )
        });
        let (_, node) = spoken_reading(&f.nodes, "placeholder");
        assert_eq!(node.value(), Some("No reading"), "placeholder");
    }

    /// The big meter's connection notice is hidden from screen readers with
    /// the rest of the row, so the spoken reading says its hint after its
    /// title, dots dropped, and carries its help steps as the description.
    #[test]
    fn the_notice_speaks_its_hint_and_describes_its_help() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let notice = || Notice {
            title: "Waiting for meter...",
            hint: "Press F11 for details",
            help: "Check the meter is on.",
            color: Color32::YELLOW,
        };
        let f = run_frame(&ctx, vec![], |ui| {
            column::tests::draw_big(ui, &plain(&tc, modes(&[])), None, Some(notice()))
        });
        let (_, node) = spoken_reading(&f.nodes, "notice");
        assert_eq!(
            node.value(),
            Some("Waiting for meter, Press F11 for details")
        );
        assert_eq!(node.description(), Some("Check the meter is on."));
    }

    /// Open the popup, see both entries with the live one marked, pick the
    /// other: its id comes back. Drawn at a big-meter size so the popup's
    /// font cap is exercised — an 80 px readout must not open an 80 px list.
    #[test]
    fn picking_another_mode_reports_its_id() {
        let ctx = crate::app::styled_context();
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = two_choices();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "big under", &m, modes(&choices));

        let f = run_frame(&ctx, vec![], &mut draw);
        let combo = centre(
            &node_with_role(&f.nodes, Role::ComboBox)
                .expect("combo box")
                .1,
        );
        let f = click(&ctx, combo, &mut draw);
        assert_eq!(f.picked, None, "opening the popup is not a pick");

        let f = run_frame(&ctx, vec![], &mut draw);
        let live = node_labelled(&f.nodes, &format!("{LIVE_CHOICE_MARK} DC V"))
            .expect("live entry, marked");
        assert_eq!(live.toggled(), Some(Toggled::True));
        let other = node_labelled(&f.nodes, "   AC V Hz").expect("other entry");
        assert_eq!(other.toggled(), Some(Toggled::False));
        let b = other.bounds().expect("entry bounds");
        let height = (b.y1 - b.y0) as f32;
        assert!(
            height < 2.0 * MAX_CHOICE_POPUP_FONT_SIZE,
            "popup entry {height} px tall beside an 80 px readout"
        );

        let f = click(&ctx, centre(other), &mut draw);
        assert_eq!(f.picked, Some(ReadoutPick::Select(Setting::Mode, 0x1121)));
    }

    /// Re-picking the live mode sends nothing to the meter.
    #[test]
    fn picking_the_live_mode_is_not_a_pick() {
        let ctx = crate::app::styled_context();
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = two_choices();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));

        let f = run_frame(&ctx, vec![], &mut draw);
        let combo = centre(
            &node_with_role(&f.nodes, Role::ComboBox)
                .expect("combo box")
                .1,
        );
        click(&ctx, combo, &mut draw);
        let f = run_frame(&ctx, vec![], &mut draw);
        let live =
            node_labelled(&f.nodes, &format!("{LIVE_CHOICE_MARK} DC V")).expect("live entry");
        let f = click(&ctx, centre(live), &mut draw);
        assert_eq!(f.picked, None);
    }

    // ---- the range selector -----------------------------------------------

    /// A meter that cannot be ranged remotely — and one whose mode has a
    /// single rung — keeps the plain range label the two-line layout has
    /// always drawn beside the mode.
    #[test]
    fn the_range_readout_stays_a_label_without_choices() {
        let m = ranged_reading();
        for choices in [vec![], vec![choice(2, "22V", true)]] {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, "stacked", &m, ranges(&choices))
            });
            assert_eq!(f.picked, None);
            assert!(
                node_with_role(&f.nodes, Role::ComboBox).is_none(),
                "{} choices drew a combo box",
                choices.len()
            );
            assert!(
                f.nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::Label && n.value() == Some("22V")),
                "{} choices lost the range label",
                choices.len()
            );
        }
    }

    /// With a ladder to pick from, the range readout is a combo box a screen
    /// reader calls "Range" whose value is the rung the meter reports.
    #[test]
    fn the_range_readout_becomes_a_named_combo_with_choices() {
        let m = ranged_reading();
        let choices = range_choices();
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, layout, &m, ranges(&choices))
            });
            assert_eq!(f.picked, None, "{layout}: drawing is not picking");
            let combo = node_labelled(&f.nodes, "Range")
                .unwrap_or_else(|| panic!("{layout}: no range combo"));
            assert_eq!(combo.role(), Role::ComboBox, "{layout}");
            assert_eq!(combo.value(), Some("22V"), "{layout}");
        }
    }

    /// The short reading and the big meter's one line never carried a range
    /// label, and a meter that cannot be ranged must not gain one there.
    #[test]
    fn the_shortest_lines_show_no_range_without_choices() {
        let m = ranged_reading();
        for layout in ["short", "big line"] {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| {
                draw_reading(ui, layout, &m, modes(&two_choices()))
            });
            assert!(
                node_labelled(&f.nodes, "Range").is_none(),
                "{layout}: a range readout appeared"
            );
            assert!(
                !f.nodes
                    .iter()
                    .any(|(_, n)| n.value() == Some("22V") || n.label() == Some("22V")),
                "{layout}: the range text appeared"
            );
        }
    }

    /// Both readouts on one line are two independent controls: egui keys a
    /// combo's popup and focus state by its id, and a shared id would have
    /// them open and close together.
    #[test]
    fn the_two_readouts_have_distinct_ids() {
        let m = ranged_reading();
        let (modes, ranges) = (two_choices(), range_choices());
        let both = ReadoutChoices {
            mode: &modes,
            range: &ranges,
            keys: &[],
            plain: false,
        };
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| draw_reading(ui, layout, &m, both));
            let mode = node_id_labelled(&f.nodes, "Mode")
                .unwrap_or_else(|| panic!("{layout}: no mode combo"));
            let range = node_id_labelled(&f.nodes, "Range")
                .unwrap_or_else(|| panic!("{layout}: no range combo"));
            assert_ne!(mode, range, "{layout}");
        }
    }

    /// Tab walks the reading line left to right: the mode readout, then the
    /// range one — the order they are read in.
    #[test]
    fn tab_reaches_the_mode_readout_then_the_range_one() {
        let m = ranged_reading();
        let (modes, ranges) = (two_choices(), range_choices());
        let both = ReadoutChoices {
            mode: &modes,
            range: &ranges,
            keys: &[],
            plain: false,
        };
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, both);

        run_frame(&ctx, vec![], &mut draw);
        let f = run_frame(&ctx, key_tap(egui::Key::Tab), &mut draw);
        assert_eq!(f.focus, node_id_labelled(&f.nodes, "Mode"), "first Tab");
        let f = run_frame(&ctx, key_tap(egui::Key::Tab), &mut draw);
        assert_eq!(f.focus, node_id_labelled(&f.nodes, "Range"), "second Tab");
    }

    /// With **Only while the reading has focus**, Tab reaches the reading
    /// before the selectors, keeps it through a new value and through the
    /// placeholder; the focused reading is never live, the placeholder neither.
    #[test]
    fn focus_only_makes_the_reading_a_tab_stop() {
        let ctx = crate::app::styled_context();
        let modes_offered = two_choices();
        let frame = |m: Option<&Measurement>, events: Vec<egui::Event>| {
            let tc = crate::settings::Settings::default().theme_colors(true);
            let state = ReadingState {
                announce: AnnouncePolicy::new(Some(5), true),
                ..ReadingState::PLAIN
            };
            run_frame(&ctx, events, |ui| {
                column::tests::draw(
                    ui,
                    &ReadingCtx {
                        state,
                        ..plain(&tc, modes(&modes_offered))
                    },
                    m,
                    Some(BASE_READING_FONT_SIZE),
                )
            })
        };
        let reading = |v: &str| {
            let mut m = ranged_reading();
            m.display_raw = Some(v.to_string());
            m
        };
        let (a, b) = (reading("1.234"), reading("5.678"));
        let tab = || key_tap(egui::Key::Tab);
        let reading_id = Some(crate::a11y::reading_region_id().accesskit_id());

        frame(Some(&a), vec![]);
        let f = frame(Some(&a), tab());
        assert_eq!(f.focus, reading_id, "first Tab");
        assert!(
            f.nodes
                .iter()
                .all(|(_, n)| n.live().is_none_or(|l| l == egui::accesskit::Live::Off)),
            "a live node with focus only"
        );
        let f = frame(Some(&b), vec![]);
        assert_eq!(f.focus, reading_id, "a new value keeps the focus");
        let f = frame(None, vec![]);
        assert_eq!(f.focus, reading_id, "the placeholder keeps the focus");
        assert!(
            f.nodes
                .iter()
                .all(|(_, n)| n.live().is_none_or(|l| l == egui::accesskit::Live::Off)),
            "the focused placeholder is live, so read twice"
        );
        frame(Some(&a), vec![]);
        let f = frame(Some(&a), tab());
        assert_eq!(f.focus, node_id_labelled(&f.nodes, "Mode"), "second Tab");
    }

    /// Opening the range list and picking a rung reports it against
    /// `Setting::Range`, so the caller knows which setting to switch.
    #[test]
    fn picking_a_range_reports_its_id() {
        let ctx = crate::app::styled_context();
        let m = ranged_reading();
        let choices = range_choices();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, ranges(&choices));

        let f = run_frame(&ctx, vec![], &mut draw);
        let combo = centre(node_labelled(&f.nodes, "Range").expect("range combo"));
        click(&ctx, combo, &mut draw);

        let f = run_frame(&ctx, vec![], &mut draw);
        let auto = node_labelled(&f.nodes, &format!("{LIVE_CHOICE_MARK} Auto"))
            .expect("Auto is marked while the meter auto-ranges");
        assert_eq!(auto.toggled(), Some(Toggled::True));
        let rung = node_labelled(&f.nodes, "   22V").expect("rung entry");

        let f = click(&ctx, centre(rung), &mut draw);
        assert_eq!(f.picked, Some(ReadoutPick::Select(Setting::Range, 2)));
    }

    /// Re-picking the marked entry sends nothing to the meter.
    #[test]
    fn picking_the_live_range_is_not_a_pick() {
        let ctx = crate::app::styled_context();
        let m = ranged_reading();
        let choices = range_choices();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, ranges(&choices));

        let f = run_frame(&ctx, vec![], &mut draw);
        let combo = centre(node_labelled(&f.nodes, "Range").expect("range combo"));
        click(&ctx, combo, &mut draw);
        let f = run_frame(&ctx, vec![], &mut draw);
        let live =
            node_labelled(&f.nodes, &format!("{LIVE_CHOICE_MARK} Auto")).expect("live entry");
        let f = click(&ctx, centre(live), &mut draw);
        assert_eq!(f.picked, None);
    }

    // ---- keyboard ---------------------------------------------------------

    const LIVE: &str = "\u{25CF} DC V";
    const OTHER: &str = "   AC V Hz";

    /// Tab reaches the readout — the only focusable widget in a bare
    /// reading — and Enter opens the list. Returns the frame after opening.
    fn open_with_keyboard(
        ctx: &egui::Context,
        mut draw: impl FnMut(&mut Ui) -> Option<ReadoutPick>,
    ) -> Frame {
        run_frame(ctx, vec![], &mut draw);
        let f = run_frame(ctx, key_tap(egui::Key::Tab), &mut draw);
        let combo = node_with_role(&f.nodes, Role::ComboBox)
            .expect("combo box")
            .0;
        assert_eq!(f.focus, Some(combo), "Tab must reach the readout");
        run_frame(ctx, key_tap(egui::Key::Enter), &mut draw);
        run_frame(ctx, vec![], &mut draw)
    }

    /// The list is gone and the readout has the keyboard again.
    fn assert_closed_on_the_readout(
        ctx: &egui::Context,
        draw: impl FnMut(&mut Ui) -> Option<ReadoutPick>,
    ) {
        let f = run_frame(ctx, vec![], draw);
        assert!(
            node_labelled(&f.nodes, OTHER).is_none(),
            "the list is still open"
        );
        let combo = node_with_role(&f.nodes, Role::ComboBox)
            .expect("combo box")
            .0;
        assert_eq!(f.focus, Some(combo), "focus must return to the readout");
    }

    fn keyboard_fixture() -> (Measurement, Vec<Choice>) {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        (m, two_choices())
    }

    /// Opening the list — by Enter on the Tab-focused readout, and by a
    /// click — puts focus straight on the live entry: Enter would pick it,
    /// and a screen reader announces it, with no Tab needed first.
    #[test]
    fn opening_the_list_focuses_the_live_entry() {
        let (m, choices) = keyboard_fixture();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));

        let ctx = crate::app::styled_context();
        let f = open_with_keyboard(&ctx, &mut draw);
        let live = node_id_labelled(&f.nodes, LIVE).expect("live entry");
        assert_eq!(f.focus, Some(live), "keyboard open");

        let ctx = crate::app::styled_context();
        let f = run_frame(&ctx, vec![], &mut draw);
        let combo = centre(
            &node_with_role(&f.nodes, Role::ComboBox)
                .expect("combo box")
                .1,
        );
        click(&ctx, combo, &mut draw);
        let f = run_frame(&ctx, vec![], &mut draw);
        let live = node_id_labelled(&f.nodes, LIVE).expect("live entry");
        assert_eq!(f.focus, Some(live), "mouse open");
    }

    /// ArrowDown moves focus to the next entry and stops at the last without
    /// sending anything; Enter then picks the focused entry, closes the list
    /// and hands focus back to the readout.
    #[test]
    fn arrow_down_then_enter_picks_the_next_entry() {
        let (m, choices) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));
        open_with_keyboard(&ctx, &mut draw);

        run_frame(&ctx, key_tap(egui::Key::ArrowDown), &mut draw);
        let f = run_frame(&ctx, vec![], &mut draw);
        let other = node_id_labelled(&f.nodes, OTHER).expect("other entry");
        assert_eq!(f.focus, Some(other));

        let f = run_frame(&ctx, key_tap(egui::Key::ArrowDown), &mut draw);
        assert_eq!(f.picked, None, "moving is not picking");
        let f = run_frame(&ctx, vec![], &mut draw);
        assert_eq!(f.focus, Some(other), "clamped at the last entry");

        let f = run_frame(&ctx, key_tap(egui::Key::Enter), &mut draw);
        assert_eq!(f.picked, Some(ReadoutPick::Select(Setting::Mode, 0x1121)));
        assert_closed_on_the_readout(&ctx, &mut draw);
    }

    /// ArrowUp stops at the first entry; Home and End jump to the ends.
    #[test]
    fn home_end_and_arrow_up_stay_within_the_list() {
        let (m, choices) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));
        let f = open_with_keyboard(&ctx, &mut draw);
        let live = node_id_labelled(&f.nodes, LIVE).expect("live entry");
        let other = node_id_labelled(&f.nodes, OTHER).expect("other entry");

        for (k, want, what) in [
            (egui::Key::ArrowUp, live, "ArrowUp at the first entry stays"),
            (egui::Key::End, other, "End jumps to the last entry"),
            (egui::Key::Home, live, "Home jumps to the first entry"),
        ] {
            run_frame(&ctx, key_tap(k), &mut draw);
            let f = run_frame(&ctx, vec![], &mut draw);
            assert_eq!(f.focus, Some(want), "{what}");
            assert!(
                node_labelled(&f.nodes, OTHER).is_some(),
                "{what}: list closed"
            );
        }
    }

    /// Esc closes the list with nothing picked, focus back on the readout.
    #[test]
    fn escape_closes_the_list_without_a_pick() {
        let (m, choices) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));
        open_with_keyboard(&ctx, &mut draw);
        run_frame(&ctx, key_tap(egui::Key::ArrowDown), &mut draw);
        let f = run_frame(&ctx, key_tap(egui::Key::Escape), &mut draw);
        assert_eq!(f.picked, None);
        assert_closed_on_the_readout(&ctx, &mut draw);
    }

    /// Tab and Shift+Tab step out of the list rather than through it: it
    /// closes with nothing picked, and focus is on the readout, not wherever
    /// egui's Tab cycle would have gone.
    #[test]
    fn tab_closes_the_list_without_a_pick() {
        let (m, choices) = keyboard_fixture();
        for modifiers in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
            let ctx = crate::app::styled_context();
            let mut draw = |ui: &mut Ui| draw_reading(ui, "stacked", &m, modes(&choices));
            open_with_keyboard(&ctx, &mut draw);
            run_frame(&ctx, key_tap(egui::Key::ArrowDown), &mut draw);
            let f = run_frame(&ctx, key_tap_with(egui::Key::Tab, modifiers), &mut draw);
            assert_eq!(f.picked, None, "{modifiers:?}");
            assert_closed_on_the_readout(&ctx, &mut draw);
        }
    }

    // ---- the key list -----------------------------------------------------

    /// Two function keys: V applies to a volt reading, Ω to none here.
    const KEYS: &[MeterKey] = &[
        MeterKey {
            command: "volts",
            label: "V",
            in_words: false,
            hover: None,
            applies: |m| m.unit == "V",
        },
        MeterKey {
            command: "ohms",
            label: "Ω",
            in_words: false,
            hover: None,
            applies: |m| m.unit == "Ω",
        },
    ];

    fn keys(keys: &[MeterKey]) -> ReadoutChoices<'_> {
        ReadoutChoices {
            mode: &[],
            range: &[],
            keys,
            plain: false,
        }
    }

    /// Draw a reading in `unit` with [`KEYS`] on the mode readout.
    fn draw_with_keys(unit: &'static str) -> impl FnMut(&mut Ui) -> Option<ReadoutPick> {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), unit, StatusFlags::default());
        move |ui: &mut Ui| draw_reading(ui, "stacked", &m, keys(KEYS))
    }

    /// With function keys and no modes the readout is a combo box a screen
    /// reader still calls "Mode", valued the live mode, in every layout.
    #[test]
    fn the_mode_readout_lists_keys_as_a_named_combo() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        for layout in LAYOUTS {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], |ui| draw_reading(ui, layout, &m, keys(KEYS)));
            assert_eq!(f.picked, None, "{layout}: drawing is not picking");
            let (_, combo) = node_with_role(&f.nodes, Role::ComboBox)
                .unwrap_or_else(|| panic!("{layout}: no combo box"));
            assert_eq!(combo.label(), Some("Mode"), "{layout}");
            assert_eq!(combo.value(), Some("DC V"), "{layout}");
        }
    }

    /// The open list is captioned, marks the key the reading shows, and a
    /// pick is a press — of the marked key too, which can cycle within its
    /// function.
    #[test]
    fn picking_a_key_presses_it_even_the_marked_one() {
        let mut draw = draw_with_keys("V");
        let marked = format!("{LIVE_CHOICE_MARK} V");
        for (entry, command) in [(marked.as_str(), "volts"), ("   Ω", "ohms")] {
            let ctx = crate::app::styled_context();
            let f = run_frame(&ctx, vec![], &mut draw);
            let combo = centre(&node_with_role(&f.nodes, Role::ComboBox).expect("combo").1);
            click(&ctx, combo, &mut draw);
            let f = run_frame(&ctx, vec![], &mut draw);
            assert!(
                f.nodes
                    .iter()
                    .any(|(_, n)| n.role() == Role::Label && n.value() == Some("Meter keys")),
                "the list has its caption"
            );
            let node = node_labelled(&f.nodes, entry).unwrap_or_else(|| panic!("{entry:?}"));
            let f = click(&ctx, centre(node), &mut draw);
            assert_eq!(f.picked, Some(ReadoutPick::Press(command)), "{entry:?}");
        }
    }

    /// With no key applying — a function no key picks — focus still lands
    /// in the list as it opens, on the first entry.
    #[test]
    fn opening_the_key_list_with_no_live_key_focuses_the_first() {
        let mut draw = draw_with_keys("A");
        let ctx = crate::app::styled_context();
        let f = open_with_keyboard(&ctx, &mut draw);
        let first = node_id_labelled(&f.nodes, "   V").expect("first entry, unmarked");
        assert_eq!(f.focus, Some(first));
    }
}
