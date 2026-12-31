mod aux_columns;
mod aux_fold;
mod aux_grid;
mod aux_scroll;
mod fit;
mod readout;
mod text;

use dmm_lib::alarm::Zone;
use dmm_lib::flags::Flag;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align, Color32, FontId, Id, Layout, Pos2, Rect, RichText, TextFormat, TextStyle, TextWrapMode,
    Ui, Vec2, WidgetText, vec2,
};

use crate::a11y::{AnnouncePolicy, UiA11yExt};
use crate::theme::ThemeColors;
pub(crate) use aux_columns::DASHES;
pub(crate) use aux_fold::{AuxFold, AuxShown, pin_id, pin_room, show_corner_warnings, warns};
pub(crate) use aux_grid::{aux_color, aux_rows_drawn};
use aux_grid::{aux_font_size, aux_grid_id, aux_summary_job, show_sub_values, width_under};
use aux_scroll::{BAR_ROOM, scrolled_view};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
pub(crate) use fit::BUTTONS_STOP_AT;
use fit::{
    AuxRows, GridFit, ReadingLayout, Room, SCROLLS_UNDER, SmallLines, beside_extra_width,
    pick_layout, pick_scrolled,
};
pub use fit::{ReadingFit, ReadingRatios};
pub(crate) use readout::mode_switch_offered;
use readout::{RangeAtRest, dropdown_extra_width, show_mode_readout, show_range_readout};
pub use readout::{ReadoutChoices, ReadoutPick};
use std::borrow::Cow;
pub(crate) use text::{ShownBadges, shown_badges, spoken_amount, spoken_unit};
use text::{format_value_display, live_region_context, live_region_fingerprint, live_region_label};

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
    pub(crate) l10n: &'a Localizer,
    pub(crate) tc: &'a ThemeColors,
    pub(crate) state: ReadingState,
    pub(crate) choices: ReadoutChoices<'a>,
    /// The registry id of the meter whose readings these are, where known.
    pub(crate) meter: Option<&'static str>,
    /// Which of the reading's sub-values are drawn, and which are said.
    pub(crate) aux: &'a AuxShown,
}

/// Size of the big meter's hint line relative to the notice title above it.
const NOTICE_HINT_SIZE_RATIO: f32 = 0.6;

/// Size of the mode line relative to the reading value above or beside it.
const MODE_SIZE_RATIO: f32 = 0.4;

/// The text sizes of a reading: its value's, and its mode line's, which the
/// sub-values share down to the smallest text.
#[derive(Clone, Copy)]
struct Sizes {
    value: f32,
    mode: f32,
}

/// The mode line in proportion to the value.
impl From<f32> for Sizes {
    fn from(value: f32) -> Self {
        Self {
            value,
            mode: value * MODE_SIZE_RATIO,
        }
    }
}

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

/// The reading's digits, led by its own name when it has one ("DC" beside an
/// "AC" row): muted and at `caption_size`, the sub-value labels' size, so it
/// reads as the first of those labels rather than as part of the value. Every
/// meter but the UT61E+ in AC+DC V gets the digits alone.
///
/// One galley rather than two labels: a horizontal row centres each widget on
/// the height it has reached so far, so a small label placed before the
/// digits sat at the top of the row. Within one job each section is centred
/// on the line instead.
fn value_label(
    ui: &Ui,
    l10n: &Localizer,
    m: &Measurement,
    value_text: &str,
    font: FontId,
    color: Color32,
    caption_size: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut gap = 0.0;
    // Not over blank digits: a frame shown without its main reading (the
    // first after a connect, or HOLD on the AC component) has no DC to name.
    if let Some(label) = m.main_label.filter(|_| m.has_main_reading()) {
        let size = caption_size.max(MIN_AUX_FONT_SIZE);
        job.append(
            &l10n.main_label(label),
            0.0,
            TextFormat {
                font_id: FontId::proportional(size),
                color: ui.visuals().weak_text_color(),
                valign: eframe::egui::Align::Center,
                ..Default::default()
            },
        );
        // The gap the sub-value grid leaves between its label and value
        // columns.
        gap = (size * 0.5).max(4.0);
    }
    job.append(
        value_text,
        gap,
        TextFormat {
            font_id: font,
            color,
            valign: eframe::egui::Align::Center,
            ..Default::default()
        },
    );
    job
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

/// The unit of `m` as every layout draws it, with blanks after it up to the
/// longest the meter has shown in this mode: a change from mV to V then moves
/// nothing beside the value and changes no size, and one to a longer unit
/// does once. Nothing is kept for a unit not seen, nor for the one a Scale
/// shows, which no range changes.
///
/// Kept in characters, all as wide in the reading's font, so that it holds at
/// every size, and once for the window, whichever layout draws the reading.
fn unit_with_room(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement) -> String {
    use std::hash::{Hash, Hasher};
    let mut room = m.unit.chars().count();
    if !cx.state.scaled {
        let mut h = std::hash::DefaultHasher::new();
        (cx.meter, &m.mode).hash(&mut h);
        let kept_for = h.finish();
        ui.data_mut(|d| {
            let kept: &mut (u64, usize) = d.get_temp_mut_or_default(Id::unique("unit_room"));
            if kept.0 == kept_for {
                room = room.max(kept.1);
            }
            *kept = (kept_for, room);
        });
    }
    format!("{:<room$}", m.unit)
}

/// The value and its unit as two labels, the drawing every layout shares:
/// both at `size`, the value's own name, where it has one, at `caption_size`.
fn value_and_unit_labels(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    size: f32,
    caption_size: f32,
    value_color: Color32,
    unit_color: Color32,
) {
    ui.label(value_label(
        ui,
        cx.l10n,
        m,
        &format_value_display(m),
        FontId::monospace(size),
        value_color,
        caption_size,
    ));
    ui.label(
        RichText::new(unit_with_room(ui, cx, m))
            .font(FontId::monospace(size))
            .color(unit_color),
    );
}

/// The width of the value and the room of its unit at `size`, without the gap
/// between them.
fn value_and_unit_width(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, size: f32) -> f32 {
    let text = format!("{}{}", format_value_display(m), unit_with_room(ui, cx, m));
    ui.fonts_mut(|f| f.layout_no_wrap(text, FontId::monospace(size), Color32::WHITE))
        .size()
        .x
}

/// `size`, or the largest size under it at which the value and its unit
/// fit the width `ui` has left: a column dragged narrow shrinks the
/// reading rather than cutting its unit off. The value's text keeps its
/// length from one reading to the next, and the unit its room, so the size
/// holds still.
fn value_size_within(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, size: f32) -> f32 {
    let width = value_and_unit_width(ui, cx, m, size) + ui.spacing().item_spacing.x;
    let room = ui.available_width();
    if width <= room || room <= 0.0 {
        size
    } else {
        (size * room / width).max(MIN_AUX_FONT_SIZE)
    }
}

/// The largest size at which seven digits, signs and points and a unit of one
/// character fit a column `room` wide, whatever the reading's own are.
pub(crate) fn largest_value_size(room: f32) -> f32 {
    /// A character's width over its size, in the reading's font.
    const DIGIT: f32 = 0.6;
    room / (8.0 * DIGIT)
}

/// The value and its unit as the layouts that size the reading draw them:
/// the value in [`value_color`], the unit in the plain reading colour.
fn show_value_and_unit(ui: &mut Ui, cx: &ReadingCtx<'_>, m: &Measurement, value_size: f32) {
    let ReadingCtx { tc, state, .. } = *cx;
    value_and_unit_labels(
        ui,
        cx,
        m,
        value_size,
        value_size * MODE_SIZE_RATIO,
        value_color(m, tc, state),
        tc.reading(),
    );
}

/// The mode and range readouts and the badges after them, in the row and at
/// the spacing the caller set. `range_at_rest` is what the range readout
/// draws on a meter that lists no rung to pick.
///
/// Returns the setting and value the user picked from a selector, if any.
fn show_mode_line(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    mode_size: f32,
    range_at_rest: RangeAtRest,
) -> Option<ReadoutPick> {
    let ReadingCtx { l10n, choices, .. } = *cx;
    let mode = show_mode_readout(ui, l10n, m, mode_size, choices);
    let range = show_range_readout(ui, l10n, m, mode_size, choices, range_at_rest);
    show_flags(ui, cx, m, mode_size);
    mode.or(range)
}

/// Draw `add_contents` as the spoken reading: the row a screen reader hears
/// as one label, built from `m`, or from `no_reading` when there is no
/// measurement (see [`live_region_label`]).
fn spoken_measurement(
    ui: &mut Ui,
    l10n: &Localizer,
    state: ReadingState,
    m: Option<&Measurement>,
    no_reading: &str,
    add_contents: impl FnOnce(&mut Ui),
) {
    ui.spoken_reading(
        state.announce,
        live_region_fingerprint(l10n, m, state, no_reading),
        live_region_context(m),
        || live_region_label(l10n, m, state, no_reading),
        add_contents,
    );
}

/// Single-line reading with the mode and range selectors beside it.
///
/// The value and unit form the spoken row; the selectors, controls, sit
/// after it in the same row rather than inside it, so the spoken reading's
/// bounds stop at the value and a screen reader exploring by pointer finds
/// the dropdowns as themselves. `draw_value` paints the value and unit labels.
fn show_reading_line_with_selector(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    draw_value: impl FnOnce(&mut Ui),
    mode_size: f32,
    range: RangeAtRest,
) -> Option<ReadoutPick> {
    let ReadingCtx { l10n, state, .. } = *cx;
    ui.horizontal(|ui| {
        spoken_measurement(ui, l10n, state, Some(cx.aux.said(m)), "", |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            draw_value(ui);
        });
        ui.separator();
        // The window-sized line has never carried a range label, so there
        // a meter with no rung to pick keeps the line it has: mode, then
        // the badges. A column's line stands in for the one under the
        // value, which always named the range.
        show_mode_line(ui, cx, m, mode_size, range)
    })
    .inner
}

/// Single-line reading with no selector on it: value, unit, mode and flags,
/// all inside the spoken row.
///
/// `mode_size` of 0 is the small text style, the convention `show_flags` uses
/// for the same choice.
fn show_reading_line_plain(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    draw_value: impl FnOnce(&mut Ui),
    mode_size: f32,
) {
    let ReadingCtx { l10n, state, .. } = *cx;
    spoken_measurement(ui, l10n, state, Some(cx.aux.said(m)), "", |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        draw_value(ui);
        ui.separator();
        let mut mode = RichText::new(l10n.label(TextKind::Mode, &m.mode))
            .color(ui.visuals().weak_text_color());
        if mode_size > 0.0 {
            ui.spacing_mut().item_spacing.x = one_row_spacing(mode_size);
            mode = mode.font(FontId::proportional(mode_size));
        } else {
            mode = mode.small();
        }
        ui.label(mode);
        show_flags(ui, cx, m, mode_size);
    });
}

/// What stands in for a reading when there is none.
///
/// [`NoReadingText::Plain`] is the weak "No reading" every normal layout has
/// always drawn. [`NoReadingText::Notice`] is the big meter's form: with the
/// reading scaled to fill the window there is no room under it for the
/// connection help, so the issue's title takes the readout's place, a hint
/// line says how to get the steps back, and the steps themselves ride along
/// as hover text.
#[derive(Clone, Copy)]
pub(crate) enum NoReadingText<'a> {
    Plain,
    Notice {
        /// One line naming the problem, in place of "No reading".
        title: &'a str,
        /// Weak line under the title — how to reach the full help.
        hint: &'a str,
        /// The help body, which only fits as a tooltip here.
        tooltip: &'a str,
        /// Title colour; the warning colour, not the weak text colour.
        color: Color32,
    },
}

impl<'a> NoReadingText<'a> {
    /// The title a screen reader hears in place of a reading.
    fn title<'b>(&self, l10n: &'b Localizer) -> Cow<'b, str>
    where
        'a: 'b,
    {
        match self {
            Self::Plain => tr!(l10n, "reading-none"),
            Self::Notice { title, .. } => Cow::Borrowed(title),
        }
    }

    fn is_notice(&self) -> bool {
        matches!(self, Self::Notice { .. })
    }

    /// The notice's title with the hint under it, as one two-line galley —
    /// `None` for the plain placeholder.
    ///
    /// One galley rather than a nested `ui.vertical`: a child layout claims
    /// the top of the row it is placed in, so beside a reading-sized row of
    /// dashes the two lines would sit level with the top of that row instead
    /// of centred against it. `title_size` is the reading's mode size, so
    /// the notice scales with the meter exactly as the mode line would —
    /// floored, because in a tiny window it is the only thing left to read.
    fn notice_block(&self, ui: &Ui, title_size: f32) -> Option<LayoutJob> {
        let Self::Notice {
            title, hint, color, ..
        } = self
        else {
            return None;
        };
        let title_size = title_size.max(MIN_AUX_FONT_SIZE);
        let hint_format = TextFormat {
            font_id: FontId::proportional(
                (title_size * NOTICE_HINT_SIZE_RATIO).max(MIN_AUX_FONT_SIZE),
            ),
            color: ui.visuals().weak_text_color(),
            ..Default::default()
        };
        let mut block = LayoutJob::default();
        block.append(
            title,
            0.0,
            TextFormat {
                font_id: FontId::proportional(title_size),
                color: *color,
                ..Default::default()
            },
        );
        block.append("\n", 0.0, hint_format.clone());
        block.append(hint, 0.0, hint_format);
        Some(block)
    }

    /// Both big-meter layouts' dimensions per point of reading font, worked
    /// out from the galleys rather than read back from a drawn frame.
    ///
    /// The fit re-measures only the layout it drew, so the other one keeps
    /// whatever ratio the cache holds — for a placeholder that is the default
    /// tuned to a seven-character value, twice the width of three dashes and
    /// a title. Compared against that, the inline row won a 3:2 window it had
    /// no business winning, and once picked it was the only one ever
    /// measured again. Laying both out here costs two galleys and removes
    /// the guess. Measured at the base size: the floors under the title and
    /// hint make the ratio drift slightly at tiny sizes, where the fit is at
    /// its own floor anyway.
    fn layout_ratios(&self, ui: &Ui) -> Option<ReadingRatios> {
        let base = BASE_READING_FONT_SIZE;
        let block = self.notice_block(ui, base * MODE_SIZE_RATIO)?;
        let painter = ui.painter();
        let bars = painter
            .layout_no_wrap(
                crate::NO_DATA.to_string(),
                FontId::monospace(base),
                Color32::PLACEHOLDER,
            )
            .size();
        let block = painter.layout_job(block).size();
        let spacing = ui.spacing().item_spacing;
        Some(ReadingRatios {
            w: bars.x.max(block.x) / base,
            h: (bars.y + spacing.y + block.y) / base,
            row_w: (bars.x + spacing.x + block.x) / base,
            row_h: bars.y.max(block.y) / base,
        })
    }

    /// Draw the title, and for a notice the hint under it, as one block whose
    /// hover text is the help body.
    ///
    /// `title_size` is the reading's mode size, so the notice scales with the
    /// meter exactly as the mode line would — floored, because in a tiny
    /// window it is the only thing left to read. The plain placeholder keeps
    /// the body-sized weak label the normal layouts have always shown.
    fn show_text(&self, ui: &mut Ui, l10n: &Localizer, title_size: f32) {
        let Some(block) = self.notice_block(ui, title_size) else {
            ui.label(
                RichText::new(tr!(l10n, "reading-none")).color(ui.visuals().weak_text_color()),
            );
            return;
        };
        let Self::Notice { tooltip, .. } = self else {
            return;
        };
        let block = ui.label(block);
        // Detection, the one notice with no steps to give, has an empty body;
        // an empty tooltip would still pop a box up under the pointer.
        if !tooltip.is_empty() {
            block.on_hover_text(*tooltip);
        }
    }

    /// Draw a notice's title as one line under a reading that is still on
    /// screen, with the help body as its hover text; nothing for the plain
    /// placeholder. The reading stays as the meter last sent it, so this
    /// line is all that says it is no longer live.
    ///
    /// `scale` is the big meter's, and the line is the mode line's size at
    /// it. A title wider than the room it has is drawn smaller until it
    /// fits, and from the floor down it wraps: it never widens the reading
    /// nor runs past the window's edge. No hint line: the hover is said by
    /// the placeholder, and a second line here is the reading's to lose.
    pub(crate) fn show_under_reading(&self, ui: &mut Ui, scale: f32) {
        let Self::Notice {
            title,
            tooltip,
            color,
            ..
        } = self
        else {
            return;
        };
        let mode_size = (BASE_READING_FONT_SIZE * MODE_SIZE_RATIO * scale).max(MIN_AUX_FONT_SIZE);
        let width = ui
            .painter()
            .layout_no_wrap(
                (*title).to_string(),
                FontId::proportional(mode_size),
                *color,
            )
            .size()
            .x;
        let room = ui.available_width();
        let size = if width > room {
            // A little under the exact ratio: text does not scale to the
            // pixel, and a title a pixel too wide would wrap its last word.
            (mode_size * room / width * 0.98).max(MIN_AUX_FONT_SIZE)
        } else {
            mode_size
        };
        let line = ui.label(
            RichText::new(*title)
                .font(FontId::proportional(size))
                .color(*color),
        );
        if !tooltip.is_empty() {
            line.on_hover_text(*tooltip);
        }
    }
}

/// The dashes that stand in for a value, then the placeholder's text at the
/// mode line's size: side by side in a row, stacked in a column.
fn no_reading_bars_and_text(
    ui: &mut Ui,
    l10n: &Localizer,
    text: &NoReadingText<'_>,
    value_size: f32,
) {
    ui.label(
        RichText::new(crate::NO_DATA)
            .font(FontId::monospace(value_size))
            .color(ui.visuals().weak_text_color()),
    );
    text.show_text(ui, l10n, value_size * MODE_SIZE_RATIO);
}

/// The dashes and "No reading" as one label at the value's size: the plain
/// placeholder of the one-row layouts.
fn no_reading_line(ui: &mut Ui, l10n: &Localizer, value_size: f32) {
    ui.label(
        RichText::new(format!("{} {}", crate::NO_DATA, tr!(l10n, "reading-none")))
            .font(FontId::monospace(value_size))
            .color(ui.visuals().weak_text_color()),
    );
}

/// What each layout shows in place of a reading.
///
/// The placeholder and its caption sit in a spoken row like a reading's, so
/// a screen reader hears the whole notice — the connection issue, not just
/// the placeholder's dashes — from the same node it hears readings from.
/// The row itself is hidden from screen readers, so a notice's hint is said
/// after its title, and its help steps, a tooltip on screen, become the
/// node's description, which a screen reader reads on demand.
fn no_reading_placeholder(
    ui: &mut Ui,
    l10n: &Localizer,
    state: ReadingState,
    text: &NoReadingText<'_>,
    add_contents: impl FnOnce(&mut Ui),
) {
    // Trailing dots are animation, not speech: the waiting notice cycles
    // through one to four of them, and a fingerprint that hashed them would
    // have a screen reader repeat the same sentence every timeout.
    let title = text.title(l10n);
    let title = title.trim_end_matches(['.', ' ']);
    let (hint, help) = match text {
        NoReadingText::Notice { hint, tooltip, .. } => (*hint, *tooltip),
        NoReadingText::Plain => ("", ""),
    };
    let spoken: Cow<'_, str> = if hint.is_empty() {
        Cow::Borrowed(title)
    } else {
        let separator = tr!(l10n, "reading-spoken-separator");
        Cow::Owned(format!("{title}{separator}{hint}"))
    };
    spoken_measurement(ui, l10n, state, None, &spoken, add_contents);
    if !help.is_empty() {
        ui.ctx()
            .accesskit_node_builder(crate::a11y::reading_region_id(), |node| {
                node.set_description(help);
            });
    }
}

/// Render the primary reading display at the given font size (two-line layout).
///
/// Returns the setting and value the user picked from a selector, if any.
fn show_reading_sized(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
    value_size: f32,
    no_reading: NoReadingText<'_>,
) -> Option<ReadoutPick> {
    let line = ModeLine::WHOLE;
    let rows = &|_| AuxRows::Fewest;
    show_reading_sized_measured(ui, cx, measurement, value_size, line, rows, no_reading).picked
}

/// How [`show_reading_sized_measured`] draws the mode line under a value.
#[derive(Clone, Copy)]
struct ModeLine {
    /// How much of its size beside this value it has.
    fit: f32,
    /// The least height it takes over sub-values, per point of the value's
    /// size: see [`kept_line_key`].
    height: f32,
    /// How far short of that, in the same unit, it is let be.
    slack: f32,
}

impl ModeLine {
    const WHOLE: Self = Self {
        fit: 1.0,
        height: 0.0,
        slack: 0.0,
    };
}

/// What the mode line over the sub-values keeps its height for: the meter,
/// the mode of `m`, and `area`, whatever else tells one place from another. A
/// badge that comes and goes (HOLD, a limit) can wrap the line onto a second
/// row and back, and the values under it would move each time. It keeps the
/// tallest it has been there instead, so they move once at most.
fn kept_line_key(cx: &ReadingCtx<'_>, m: &Measurement, area: impl std::hash::Hash) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Nothing is kept without a sub-value, and one that goes ends it.
    (cx.meter, &m.mode, m.aux_values.len().min(2), area).hash(&mut h);
    h.finish()
}

/// What [`show_reading_sized_measured`] drew.
struct SizedReading {
    /// The setting and value picked from a selector, if any.
    picked: Option<ReadoutPick>,
    /// The width the mode line took where it stayed on one row: what it
    /// would add beside the value.
    mode_w: Option<f32>,
    /// The height it took over the sub-values, per point of the value's
    /// size; zero without any.
    mode_h: f32,
    /// The reading's width and height without the sub-values.
    lines: Vec2,
}

/// As [`show_reading_sized`], with the mode line as `line` has it and the
/// sub-values under it as `aux_rows` lays them out from their top left.
fn show_reading_sized_measured(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
    sizes: impl Into<Sizes>,
    line: ModeLine,
    aux_rows: &dyn Fn(Pos2) -> AuxRows,
    no_reading: NoReadingText<'_>,
) -> SizedReading {
    let ReadingCtx { l10n, state, .. } = *cx;
    let Sizes {
        value: value_size,
        mode: aux_size,
    } = sizes.into();
    let top = ui.cursor().top();

    match measurement {
        Some(m) => {
            spoken_measurement(ui, l10n, state, Some(cx.aux.said(m)), "", |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                show_value_and_unit(ui, cx, m, value_size);
            });

            let value_w = ui.min_rect().width();
            // Right under the value: the mode says what the number is, and
            // the sub-values can be many.
            let line_top = ui.cursor().top();
            let mode_size = (aux_size * line.fit).max(MIN_AUX_FONT_SIZE.min(aux_size));
            let row = ui.fonts_mut(|f| f.row_height(&FontId::proportional(mode_size)));
            let (picked, drawn) = ui
                .horizontal_wrapped(|ui| {
                    // A first row is a control tall whatever its text: a gap
                    // under it as well sets a wrapped badge apart from its
                    // own line and against what is below.
                    ui.spacing_mut().item_spacing = vec2((mode_size * 0.5).max(2.0), 0.0);
                    // The range has always been a label on this line, so it
                    // stays one on a meter that lists no rung to pick.
                    let picked = show_mode_line(ui, cx, m, mode_size, RangeAtRest::Label);
                    (picked, ui.min_rect())
                })
                .inner;
            let one_row = drawn.height() < 1.5 * row.max(ui.spacing().interact_size.y);
            let mut mode_h = 0.0;
            if !m.aux_values.is_empty() {
                let short = line.height * value_size - (ui.cursor().top() - line_top);
                if short > line.slack * value_size {
                    ui.add_space(short);
                }
                mode_h = (ui.cursor().top() - line_top) / value_size;
            }
            let lines = vec2(value_w.max(drawn.width()), ui.cursor().top() - top);

            let id = aux_grid_id(ui);
            let rows = aux_rows(ui.cursor().min);
            let aux = show_sub_values(ui, cx, id, m, aux_size, rows, width_under(ui));
            SizedReading {
                picked: picked.or(aux.picked),
                mode_w: one_row.then_some(drawn.width()),
                mode_h,
                lines,
            }
        }
        None => {
            no_reading_placeholder(ui, l10n, state, &no_reading, |ui| {
                if no_reading.is_notice() {
                    // A notice stacks under the bars, the shape this layout
                    // already gives a reading and its mode line: an issue
                    // title set beside a scaled-up row of dashes would push
                    // the fitted font down to nothing.
                    ui.vertical(|ui| no_reading_bars_and_text(ui, l10n, &no_reading, value_size));
                } else {
                    no_reading_bars_and_text(ui, l10n, &no_reading, value_size);
                }
            });
            SizedReading {
                picked: None,
                mode_w: None,
                mode_h: 0.0,
                lines: vec2(ui.min_rect().width(), ui.cursor().top() - top),
            }
        }
    }
}

/// Space between the blocks of a one-row reading — value, separators,
/// sub-values, mode — for a mode line at `mode_size`.
fn one_row_spacing(mode_size: f32) -> f32 {
    (mode_size * 0.3).max(2.0)
}

/// Space either side of the divider after the value, for a mode line at
/// `mode_size`: the selector line spaces its blocks as every one-row reading
/// does, the plain line keeps the value's own 2 pt. The beside layout's
/// second divider takes the same, so the two one-row layouts differ by the
/// grid and one divider only, and either can measure the line for both.
fn divider_gap(mode_size: f32, selectors: bool) -> f32 {
    if selectors {
        one_row_spacing(mode_size)
    } else {
        2.0
    }
}

/// Width egui gives a separator across its line.
const SEPARATOR_WIDTH: f32 = 6.0;

/// Render the reading with value and mode on a single line and the
/// sub-values under it (below layout), as `aux_rows` lays them out from their
/// top left.
///
/// Returns the setting and value the user picked from a selector, if any,
/// and the size of the line alone, the space under it included — what the
/// fit measures the one-row layouts by.
fn show_reading_inline(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
    sizes: impl Into<Sizes>,
    range: RangeAtRest,
    aux_rows: &dyn Fn(Pos2) -> AuxRows,
    no_reading: NoReadingText<'_>,
) -> (Option<ReadoutPick>, Vec2) {
    let ReadingCtx { l10n, state, .. } = *cx;
    let Sizes {
        value: value_size,
        mode: mode_size,
    } = sizes.into();
    let grid_id = aux_grid_id(ui);
    let top = ui.cursor().top();
    let line = |ui: &Ui| vec2(ui.min_rect().width(), ui.cursor().top() - top);

    match measurement {
        Some(m) => {
            let draw_value = |ui: &mut Ui| show_value_and_unit(ui, cx, m, value_size);
            let picked = if !cx.choices.any_offered() && range == RangeAtRest::Nothing {
                show_reading_line_plain(ui, cx, m, draw_value, mode_size);
                None
            } else {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = one_row_spacing(mode_size);
                    show_reading_line_with_selector(ui, cx, m, draw_value, mode_size, range)
                })
                .inner
            };
            let line = line(ui);
            let rows = aux_rows(ui.cursor().min);
            let aux = show_sub_values(ui, cx, grid_id, m, mode_size, rows, width_under(ui));
            (picked.or(aux.picked), line)
        }
        None => {
            no_reading_placeholder(ui, l10n, state, &no_reading, |ui| {
                if no_reading.is_notice() {
                    no_reading_bars_and_text(ui, l10n, &no_reading, value_size);
                } else {
                    no_reading_line(ui, l10n, value_size);
                }
            });
            (None, line(ui))
        }
    }
}

/// Render the reading, its sub-values and the mode line on one row, each a
/// column with a divider between (beside layout): the sub-values are
/// readings, so they sit next to the reading, and the mode, a control, comes
/// last. The sub-values are laid out as `aux_rows` has it.
///
/// The value and the grid are placed at heights known up front, so the row
/// centres them on each other whichever is the taller — four UT181A rows
/// outgrow the value. A nested layout placed at its natural size would start
/// `interact_size.y` tall and grow downwards from the top of the row.
///
/// Returns the pick, as [`show_reading_scaled`] does, and the size of the line
/// as the below layout would draw it — the row without the grid, its second
/// separator and their spacing, and with the space under it — so either
/// one-row layout measures the line for both.
fn show_reading_beside(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    sizes: impl Into<Sizes>,
    aux_rows: AuxRows,
) -> (Option<ReadoutPick>, Vec2) {
    let ReadingCtx {
        l10n,
        state,
        choices,
        ..
    } = *cx;
    let Sizes {
        value: value_size,
        mode: mode_size,
    } = sizes.into();
    let grid_id = aux_grid_id(ui);
    let grid = GridFit::measure(ui, cx, m, value_size)
        .map_or(Vec2::ZERO, |grid| grid.arranged_size(aux_rows, value_size));
    let value_h = ui.fonts_mut(|f| f.row_height(&FontId::monospace(value_size)));
    let spacing_y = ui.spacing().item_spacing.y;
    let gap = divider_gap(mode_size, choices.any_offered());
    let (picked, line_h, grid_w) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.set_min_height(value_h.max(grid.y));
            let value = ui
                .allocate_ui_with_layout(
                    vec2(ui.available_width(), value_h),
                    // Top, not centre: the spoken row is a nested horizontal,
                    // which starts `interact_size.y` tall where the layout puts
                    // it and grows downwards — centred, it would hang half the
                    // value's height low. From the top it fills the slot exactly.
                    Layout::left_to_right(Align::Min),
                    |ui| {
                        spoken_measurement(ui, l10n, state, Some(cx.aux.said(m)), "", |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            show_value_and_unit(ui, cx, m, value_size);
                        });
                    },
                )
                .response
                .rect;
            ui.separator();
            let grid_drawn = ui.allocate_ui_with_layout(
                vec2(ui.available_width(), grid.y),
                Layout::top_down(Align::Min),
                |ui| {
                    let width = grid.x + cx.aux.pin_room(m);
                    ui.set_min_width(width);
                    show_sub_values(ui, cx, grid_id, m, mode_size, aux_rows, width).picked
                },
            );
            ui.separator();
            // Past the dividers, the readouts space as the line under the
            // value spaces them.
            ui.spacing_mut().item_spacing.x = one_row_spacing(mode_size);
            let picked = show_mode_line(ui, cx, m, mode_size, RangeAtRest::Nothing);
            // The row is the line's height unless the grid made it taller; then
            // the value is, as the selectors centred beside it are no taller.
            let row = ui.min_rect().height();
            let line_h = if grid.y <= value.height() {
                row
            } else {
                value.height()
            };
            (
                picked.or(grid_drawn.inner),
                line_h,
                grid_drawn.response.rect.width(),
            )
        })
        .inner;
    // The width the grid took on this row, not the one its text measures: an
    // egui `Grid` draws at the column widths of the frame before, so on the
    // frame a sub-value loses a character, or the reading changes size, the
    // two differ, and the difference would be counted as the line's.
    let extra = beside_extra_width(grid_w, gap);
    (
        picked,
        vec2(ui.min_rect().width() - extra, line_h + spacing_y),
    )
}

/// The largest the reading is drawn in a column, in percent of
/// [`BASE_READING_FONT_SIZE`].
pub(crate) const MAX_READING_PCT: u32 = 300;

/// How much narrower than the column the one-line reading has to measure
/// before the reading goes onto one line: its width is an estimate until
/// it has been drawn that way.
const ONE_LINE_MARGIN: f32 = 16.0;

/// What [`show_reading_scaled`] keeps from one frame to the next.
#[derive(Clone, Copy)]
struct ScaledReading {
    /// What the line was measured for: the meter, mode, room of the unit,
    /// badges and size.
    key: u64,
    /// The size the value was last drawn at.
    size: f32,
    /// The width the value and its mode line take on one line, per point
    /// of the value's size; zero until known. An estimate from the two
    /// drawn apart, until they have been drawn on one line.
    line_per_size: f32,
    /// Whether `line_per_size` was measured on one line.
    measured: bool,
    /// Whether they were last drawn on one line.
    one_line: bool,
    /// How much of its size the mode line under the value has: less than
    /// all of it where the line would wrap in a narrow column.
    mode_fit: f32,
    /// What the mode line keeps its height for ([`kept_line_key`]), and
    /// that height over the sub-values; zero while it is beside the value.
    line_key: u64,
    mode_h: f32,
}

/// Render the reading as a column draws it: the value at `pct` percent of
/// its standard size, or the largest the column's width allows, and the
/// mode line beside it where the column is wide enough for both, under it
/// otherwise. A line over sub-values stays there for as long as the mode and
/// the column's width do: a badge going would move them up beside the value,
/// and down again as it comes back.
///
/// `cx.state` is what the app adds to the reading — a software transform,
/// the alarm's verdict — which its badges and the spoken label say.
/// `cx.choices` are the modes and ranges the meter can be switched to; where
/// there is more than one, that readout becomes a selector, and a pick comes
/// back as its setting and id, with the size the value was drawn at.
pub fn show_reading_scaled(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
    pct: u32,
) -> (Option<ReadoutPick>, f32) {
    let want = BASE_READING_FONT_SIZE * pct.clamp(100, MAX_READING_PCT) as f32 / 100.0;
    let id = ui.make_persistent_id("reading_scaled");
    let kept: Option<ScaledReading> = ui.data(|d| d.get_temp(id));
    let Some(m) = measurement else {
        // The placeholder at the size the reading had, so a lost link
        // leaves the panels under it where they were.
        let size = kept.map_or(BASE_READING_FONT_SIZE, |k| k.size).min(want);
        let picked = show_reading_sized(ui, cx, None, size, NoReadingText::Plain);
        return (picked, size);
    };
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // The room of the unit, not the unit; nor the range, whose name
        // changes with it: a line too wide for the column with the longer
        // one would go under the value and back up at each change.
        let unit = unit_with_room(ui, cx, m).chars().count();
        (cx.meter, &m.mode, unit, pct).hash(&mut h);
        // Not how many sub-values, nor their rows: neither is on the line.
        (cx.choices.any_offered(), m.aux_values.len().min(2)).hash(&mut h);
        // The badges are on the line too.
        (format!("{:?}", m.flags), cx.state).hash(&mut h);
        h.finish()
    };
    // The mode line's fit outlives a change of range: it would otherwise
    // start again from its whole size at every auto-range step.
    let mut mode_fit = kept.map_or(1.0, |k| k.mode_fit);
    let room = ui.available_width();
    let line_key = kept_line_key(cx, m, (room.to_bits(), pct));
    let mut mode_h = kept
        .filter(|k| k.line_key == line_key)
        .map_or(0.0, |k| k.mode_h);
    let kept = kept.filter(|k| k.key == key);
    let stays_under = mode_h > 0.0;
    // On one line while it fits; back onto it only with a margin to spare.
    let fits = |line_per_size: f32, was_one_line: bool| {
        let margin = if was_one_line { 0.0 } else { ONE_LINE_MARGIN };
        !stays_under && line_per_size > 0.0 && line_per_size * want + margin <= room
    };
    let one_line = kept.is_some_and(|k| fits(k.line_per_size, k.one_line));
    let (picked, size, line_per_size, measured) = if one_line {
        let (picked, line) = show_reading_inline(
            ui,
            cx,
            Some(m),
            want,
            RangeAtRest::Label,
            &|_| AuxRows::Fewest,
            NoReadingText::Plain,
        );
        (picked, want, line.x / want, true)
    } else {
        let size = value_size_within(ui, cx, m, want);
        let value_w = room.min(value_and_unit_width(ui, cx, m, size));
        let line = ModeLine {
            fit: mode_fit,
            height: mode_h,
            slack: 0.0,
        };
        let rows = &|_| AuxRows::Fewest;
        let drawn =
            show_reading_sized_measured(ui, cx, Some(m), size, line, rows, NoReadingText::Plain);
        let SizedReading { picked, mode_w, .. } = drawn;
        // The mode line under a large value in a narrow column: shrunk
        // until it holds on one row, and back as the column widens. Its
        // fit as drawn, which the smallest text size holds up.
        let whole = size * MODE_SIZE_RATIO;
        let least = MIN_AUX_FONT_SIZE.min(whole) / whole;
        let drawn_fit = mode_fit.max(least);
        let wrapped = mode_w.is_none() && drawn_fit > least;
        mode_fit = match mode_w {
            Some(mode_w) => (drawn_fit * (room - 2.0) / mode_w).clamp(least, 1.0),
            // Straight to the smallest over sub-values, and drawn again
            // rather than shown, as they would move with every step.
            None if wrapped && drawn.mode_h > 0.0 => {
                ui.ctx()
                    .request_discard("the mode line wrapped over the sub-values");
                least
            }
            None => (drawn_fit * 0.8).max(least),
        };
        if (mode_fit - drawn_fit).abs() < 0.02 {
            mode_fit = drawn_fit;
        } else {
            ui.ctx().request_repaint();
        }
        let gap = divider_gap(whole, cx.choices.any_offered());
        // The line at its whole size; one that wrapped under the value has
        // no room beside it, for as long as it wraps.
        let estimate = mode_w.map_or(f32::INFINITY, |mode_w| {
            (value_w + mode_w / drawn_fit + SEPARATOR_WIDTH + 4.0 * gap) / size
        });
        // One line measured too wide for this column stays so while it is
        // the same line: the estimate alone would put it back, and the two
        // would alternate. The widest estimate in this column stays too: a
        // range with a shorter name would put it back until the longer one.
        let (line_per_size, measured) = match kept {
            Some(k) if k.measured => (k.line_per_size, true),
            Some(k) if k.line_key == line_key && k.line_per_size.is_finite() => {
                (estimate.max(k.line_per_size), false)
            }
            _ => (estimate, false),
        };
        if !wrapped && !fits(line_per_size, false) {
            mode_h = drawn.mode_h;
        }
        (picked, size, line_per_size, measured)
    };
    // Drawn the other way from what its own measure asks for, on the
    // frame a mode or a width changes it: that frame is drawn again
    // rather than shown, so the panels under the reading do not jump.
    if fits(line_per_size, one_line) != one_line {
        ui.ctx()
            .request_discard("the reading changed between one line and two");
    }
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            ScaledReading {
                key,
                size,
                line_per_size,
                measured,
                one_line,
                mode_fit,
                line_key,
                mode_h,
            },
        );
    });
    (picked, size)
}

/// How far the big meter's value may move from its size, as a share of it,
/// and its mode line still keep its height: past what a badge and the passes
/// of the fit it opens change.
const KEPT_LINE_SIZES: f32 = 0.1;

/// What [`show_reading_large`] keeps from one frame to the next.
#[derive(Clone, Copy)]
struct LastLarge {
    layout: ReadingLayout,
    size: f32,
    /// As [`ScaledReading`]'s.
    line_key: u64,
    mode_h: f32,
    /// The meter and mode of the reading, and how often they have changed: the
    /// sub-values scroll from the top again in another.
    reading: u64,
    turn: u32,
    /// The most [`least_size`] has been in them: no change of the reading
    /// moves the smallest window back and forth.
    least: Vec2,
}

/// What [`show_reading_large`] drew.
pub struct LargeReading {
    /// The value's size over [`BASE_READING_FONT_SIZE`].
    pub scale: f32,
    /// The reading as measured. To persist into the cached state only when
    /// recalculating (e.g. on window resize), to avoid frame-to-frame
    /// oscillation.
    pub ratios: ReadingRatios,
    /// The scale to draw what is under the reading at. With several sub-values
    /// its text stops shrinking at the smallest there is, as theirs does.
    pub below: f32,
    /// The least room a reading with several sub-values needs for its
    /// value, its mode line and one row, in a window as wide as this one;
    /// `None` with fewer. What is under them is left out.
    pub least: Option<Vec2>,
    /// The setting and value the user chose in a selector, as for
    /// [`show_reading_scaled`].
    pub picked: Option<ReadoutPick>,
}

/// The size of the value in the big meter with the sub-values `cx.aux`
/// leaves of `m`, in `avail` with `content` points under the reading at
/// scale 1. From a value and a mode line of ordinary length, not the ones on
/// screen, so that it depends on the window and the values' names alone.
pub(crate) fn ordinary_big_meter_size(
    ui: &Ui,
    cx: &ReadingCtx<'_>,
    m: &Measurement,
    avail: Vec2,
    content: f32,
) -> f32 {
    let grid = GridFit::measure(ui, cx, m, BASE_READING_FONT_SIZE);
    let ratios = ReadingRatios::default();
    let room = Room {
        avail,
        content_coeff: content / BASE_READING_FONT_SIZE,
        scrolls: true,
        button: None,
    };
    pick_layout(&room, &ratios, grid.as_ref(), None).1
}

/// The size of the value and its unit at `size` and the gap under them, as the
/// big meter draws them.
fn value_block(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, size: f32) -> Vec2 {
    let caption = value_label(
        ui,
        cx.l10n,
        m,
        "",
        FontId::monospace(size),
        Color32::PLACEHOLDER,
        size * MODE_SIZE_RATIO,
    );
    let gap = if caption.text.is_empty() {
        0.0
    } else {
        (caption.sections[0].format.font_id.size * 0.5).max(4.0)
    };
    // Laid out at one size, whatever is weighed: a size never drawn would fill
    // the font atlas.
    let digits = value_and_unit_width(ui, cx, m, BASE_READING_FONT_SIZE);
    let width = ui.painter().layout_job(caption).size().x + gap;
    let row = ui.fonts_mut(|f| f.row_height(&FontId::monospace(size)));
    let spacing = ui.spacing();
    vec2(
        width + digits * size / BASE_READING_FONT_SIZE + 2.0,
        row.max(spacing.interact_size.y) + spacing.item_spacing.y,
    )
}

/// The height of a line of readouts and badges in the smallest text, the space
/// under it included.
fn small_line_height(ui: &Ui, cx: &ReadingCtx<'_>) -> f32 {
    let text = ui.fonts_mut(|f| f.row_height(&FontId::proportional(MIN_AUX_FONT_SIZE)));
    let mut control = ui.spacing().interact_size.y;
    if cx.choices.any_offered() {
        control = control.max(crate::app::Sizing::of(ui.ctx()).glyph().y);
    }
    text.max(control) + ui.spacing().item_spacing.y
}

/// What the mode line in the smallest text adds to the value's width beside
/// it, the divider between them included, and its height.
fn mode_line_beside(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement) -> Vec2 {
    let mut items = mode_line_widths(ui, cx, m, MIN_AUX_FONT_SIZE);
    if !m.range_label.is_empty() && !mode_switch_offered(cx.choices.range) {
        // `RangeAtRest::Nothing`
        items.remove(1);
    }
    let between = one_row_spacing(MIN_AUX_FONT_SIZE) * (items.len() - 1) as f32;
    let gap = divider_gap(MIN_AUX_FONT_SIZE, cx.choices.any_offered());
    let width = SEPARATOR_WIDTH + 2.0 * gap + items.iter().sum::<f32>() + between;
    vec2(width, small_line_height(ui, cx))
}

/// The least room `m` is readable in, `grid` its sub-values: the value at the
/// smallest it is drawn, the mode line under it and one row, all whole, as in
/// the narrowest window.
fn least_size(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, grid: &GridFit) -> Vec2 {
    let value = value_block(ui, cx, m, MIN_BIG_METER_FONT_SIZE);
    let row = grid.least(0.0);
    let items = mode_line_widths(ui, cx, m, MIN_AUX_FONT_SIZE);
    let gap = MIN_AUX_FONT_SIZE * 0.5;
    let mut width = items.iter().copied().fold(value.x.max(row.x), f32::max);
    if !m.range_label.is_empty() && mode_switch_offered(cx.choices.range) {
        // A dropdown folds its label rather than go to a line of its own.
        width = width.max(items[0] + gap + items[1]);
    }
    // The line wrapped as the layout under the value wraps it.
    let (mut lines, mut x) = (1.0, 0.0);
    for item in items {
        if x > 0.0 && x + gap + item > width {
            (lines, x) = (lines + 1.0, 0.0);
        }
        x += if x > 0.0 { gap + item } else { item };
    }
    let spacing_y = ui.spacing().item_spacing.y;
    let mode = lines * (small_line_height(ui, cx) - spacing_y) + spacing_y;
    vec2(width, value.y + mode + row.y)
}

/// Render an extra-large reading that scales to fill available space.
/// Used when graph and recording panels are hidden ("big meter" mode).
///
/// `no_reading` is what takes the reading's place when there is none — the
/// connection issue's title, where the caller has one.
pub fn show_reading_large(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
    fit: ReadingFit<'_>,
    no_reading: NoReadingText<'_>,
) -> LargeReading {
    let ReadingFit {
        base_content_height,
        ratios,
        guessed,
        button,
        button_shown,
    } = fit;
    // A notice placeholder sizes both layouts from its own text; see
    // `NoReadingText::layout_ratios` for why the cache cannot be trusted.
    let own_ratios = measurement
        .is_none()
        .then(|| no_reading.layout_ratios(ui))
        .flatten();
    let ratios = own_ratios.as_ref().unwrap_or(ratios);
    let last_id = ui.scope_id().with("big_meter_last");
    let last: Option<LastLarge> = ui.data(|d| d.get_temp(last_id));
    let avail = ui.available_size();
    // Several sub-values scroll in a small window. A lone one has nothing to
    // scroll, and shrinks with the rest of the reading as if it had none.
    let several = measurement.filter(|m| m.aux_values.len() > 1);
    let scrolls = several.is_some() && !guessed;
    let room = Room {
        avail,
        content_coeff: base_content_height / BASE_READING_FONT_SIZE,
        scrolls,
        button: (button_shown && scrolls).then_some(button),
    };
    let grid_at =
        |value_size: f32| measurement.and_then(|m| GridFit::measure(ui, cx, m, value_size));
    // Text does not scale exactly — a row's height is whole pixels — so the
    // sub-values are weighed twice: laid out at the side panel's size, whose
    // glyphs are cached, for a first size, then at that size for the one
    // drawn, a few percent away at most. Both come from this frame alone. A
    // size worked out from the one drawn the frame before has, at some
    // windows, no size it comes back to, and the reading then changes size
    // every frame for ever, each frame's new grid asking for the next.
    let grid = grid_at(BASE_READING_FONT_SIZE).and_then(|rough| {
        let (_, size) = pick_layout(&room, ratios, Some(&rough), None);
        grid_at(size.max(MIN_BIG_METER_FONT_SIZE))
    });
    let last_layout = last.map(|last| last.layout);
    let (mut layout, mut size) = pick_layout(&room, ratios, grid.as_ref(), last_layout);
    let value = |size: f32| measurement.map_or(Vec2::ZERO, |m| value_block(ui, cx, m, size));
    let value_there = value(SCROLLS_UNDER);
    let beside = several.map_or(Vec2::ZERO, |m| mode_line_beside(ui, cx, m));
    let lines = SmallLines::of(ratios, value_there, beside);
    // Where not all of it fits at the smallest text, the rows scroll.
    let small = grid.as_ref().filter(|_| scrolls && size < SCROLLS_UNDER);
    if let Some(grid) = small {
        (layout, size) = pick_scrolled(&room, &lines, grid, &value);
    }
    let size = size.max(MIN_BIG_METER_FONT_SIZE);
    let value_now = value(size);
    // A much larger or smaller reading is another one: a mode's first frame
    // is drawn at the size of the mode before.
    let same = |last: f32| (last - size).abs() <= KEPT_LINE_SIZES * size;
    let line_key = measurement.map_or(0, |m| {
        kept_line_key(cx, m, (avail.x.to_bits(), avail.y.to_bits()))
    });
    let mut mode_h = last
        .filter(|last| last.line_key == line_key && same(last.size))
        .map_or(0.0, |last| last.mode_h);

    let reading = measurement.map_or(0, |m| kept_line_key(cx, m, "sub-values"));
    let turn = last.map_or(0, |last| last.turn + u32::from(last.reading != reading));

    // Measured at the size it is for: a time beside a name stops shrinking
    // before the name does.
    let smallest = several
        .filter(|_| scrolls)
        .and_then(|m| GridFit::measure(ui, cx, m, MIN_BIG_METER_FONT_SIZE));
    let least = several.zip(smallest.as_ref()).map(|(m, grid)| {
        let before = last.filter(|last| last.reading == reading);
        least_size(ui, cx, m, grid).max(before.map_or(Vec2::ZERO, |last| last.least))
    });
    let least_now = smallest.zip(least).map(|(grid, mut least)| {
        if scrolled_view(ui.ctx()).is_some() {
            least.x = least.x.max(grid.least(BAR_ROOM).x);
        }
        // A wide window has room for a lower one, all on one line.
        for layout in [ReadingLayout::Below, ReadingLayout::Beside] {
            let one_line = lines.least(layout, &grid, value(MIN_BIG_METER_FONT_SIZE));
            if one_line.x <= avail.x {
                least.y = least.y.min(one_line.y);
            }
        }
        least
    });

    // The rows the fit weighed at this size, not worked out again as they are
    // drawn: a column that fits by a hair there could miss by one here. Where
    // they may scroll it is the view that is worked out, from where they start.
    let window = Rect::from_min_size(ui.cursor().min, avail);
    let aux_rows = |at: Pos2| {
        let Some(grid) = &grid else {
            return AuxRows::Fewest;
        };
        if small.is_some() {
            let space = match layout {
                ReadingLayout::Beside => lines.space(layout, &room, grid, value_now),
                _ => room.under(at.y - window.top(), room.content(size), grid.pin),
            };
            return grid.arrange(&space, turn);
        }
        let above = match layout {
            ReadingLayout::TwoLine => Some(ratios.h),
            ReadingLayout::Below => Some(ratios.row_h),
            ReadingLayout::Beside => None,
        };
        let rows = above
            .and_then(|ratio| grid.rows_within(size, &room.under_lines(ratio, size, grid.pin)));
        let width = layout.grid_room(avail, ratios, grid, size);
        AuxRows::Whole(rows.unwrap_or_else(|| grid.rows(size, width)))
    };

    // Render and measure actual dimensions.
    let before = ui.cursor().top();
    let mut measured = ratios.clone();
    let mut sizes = Sizes::from(size);
    if scrolls {
        sizes.mode = aux_font_size(sizes.mode);
    }
    // What the lines would take at the size their text stops shrinking at.
    let per_size = |lines: Vec2| match small {
        Some(_) => SmallLines::ratios_at(layout, lines, value_now, value_there),
        None => lines / size,
    };
    let picked = match (layout, measurement) {
        (ReadingLayout::Beside, Some(m)) => {
            let rows = aux_rows(window.min);
            let (picked, line) = show_reading_beside(ui, cx, m, sizes, rows);
            (measured.row_w, measured.row_h) = per_size(line).into();
            picked
        }
        (ReadingLayout::TwoLine, ..) => {
            let line = ModeLine {
                height: mode_h,
                // The pixels a row's height is rounded by as the size
                // settles: made up for, they would shrink the reading.
                slack: 0.04,
                ..ModeLine::WHOLE
            };
            let drawn = show_reading_sized_measured(
                ui,
                cx,
                measurement,
                sizes,
                line,
                &aux_rows,
                no_reading,
            );
            mode_h = drawn.mode_h;
            // A lone sub-value is part of these ratios; the columns of
            // several are not (`ReadingRatios`).
            let lines = match several {
                Some(_) => drawn.lines,
                None => vec2(ui.min_rect().width(), ui.cursor().top() - before),
            };
            (measured.w, measured.h) = per_size(lines).into();
            drawn.picked
        }
        _ => {
            let range = RangeAtRest::Nothing;
            let (picked, line) =
                show_reading_inline(ui, cx, measurement, sizes, range, &aux_rows, no_reading);
            (measured.row_w, measured.row_h) = per_size(line).into();
            picked
        }
    };

    let kept = LastLarge {
        layout,
        size,
        line_key,
        mode_h,
        reading,
        turn,
        least: least.unwrap_or_default(),
    };
    ui.data_mut(|d| d.insert_temp(last_id, kept));

    let below = if scrolls {
        size.max(BUTTONS_STOP_AT)
    } else {
        size
    };
    LargeReading {
        scale: size / BASE_READING_FONT_SIZE,
        ratios: measured,
        below: below / BASE_READING_FONT_SIZE,
        least: least_now,
        picked,
    }
}

/// Render the reading as a compact single line (for narrow layout).
///
/// Returns the setting and value the user picked from a selector, as for
/// [`show_reading_scaled`].
pub fn show_reading_compact(
    ui: &mut Ui,
    cx: &ReadingCtx<'_>,
    measurement: Option<&Measurement>,
) -> Option<ReadoutPick> {
    let ReadingCtx {
        l10n, tc, state, ..
    } = *cx;
    match measurement {
        Some(m) => {
            // Coloured as `show_value_and_unit` colours the sized layouts.
            let draw_value = |ui: &mut Ui| {
                value_and_unit_labels(
                    ui,
                    cx,
                    m,
                    COMPACT_READING_FONT_SIZE,
                    MIN_AUX_FONT_SIZE,
                    value_color(m, tc, state),
                    tc.reading(),
                );
            };

            let picked = if !cx.choices.any_offered() {
                show_reading_line_plain(ui, cx, m, draw_value, 0.0);
                None
            } else {
                // The selectors and badges at the small text size, which is
                // what `.small()` resolves to for the plain label.
                let small = TextStyle::Small.resolve(ui.style()).size;
                show_reading_line_with_selector(ui, cx, m, draw_value, small, RangeAtRest::Nothing)
            };

            match m.aux_values.as_slice() {
                // A line rather than a row: the compact layout is the
                // narrow-window one, and the line takes less of it. Hidden
                // from screen readers like the row: the spoken reading says
                // the sub-value.
                [aux] if matches!(aux.value, MeasuredValue::Absent) => picked,
                [aux] => {
                    let label = ui.label(aux_summary_job(ui, l10n, m, aux, tc));
                    crate::a11y::hide_from_screen_readers(ui, label.id);
                    picked
                }
                _ => {
                    let id = aux_grid_id(ui);
                    let aux = show_sub_values(
                        ui,
                        cx,
                        id,
                        m,
                        MIN_AUX_FONT_SIZE,
                        AuxRows::Fewest,
                        width_under(ui),
                    );
                    picked.or(aux.picked)
                }
            }
        }
        None => {
            no_reading_placeholder(ui, l10n, state, &NoReadingText::Plain, |ui| {
                no_reading_line(ui, l10n, COMPACT_READING_FONT_SIZE);
            });
            None
        }
    }
}

/// The width of each text and dropdown of the mode line with its text at
/// `size`, as [`show_mode_line`] draws it under a value.
fn mode_line_widths(ui: &Ui, cx: &ReadingCtx<'_>, m: &Measurement, size: f32) -> Vec<f32> {
    let ReadingCtx {
        l10n,
        state,
        choices,
        ..
    } = *cx;
    let width = |text: &str| {
        let font = FontId::proportional(size);
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
        galley.size().x
    };
    let mut items = vec![
        width(&l10n.label(TextKind::Mode, &m.mode))
            + dropdown_extra_width(ui, size, choices.mode_offered()),
    ];
    if !m.range_label.is_empty() {
        let offered = mode_switch_offered(choices.range);
        let label = l10n.label(TextKind::Range, &m.range_label);
        items.push(width(&label) + dropdown_extra_width(ui, size, offered));
    }
    let badges = shown_badges(m);
    items.extend(
        badges
            .iter()
            .filter_map(|f| l10n.flag(f))
            .map(|l| width(&l)),
    );
    if state.scaled {
        items.push(width(&tr!(l10n, "reading-badge-scaled")));
    }
    if state.alarm_set {
        let above = width(&tr!(l10n, "reading-badge-above"));
        items.push(above.max(width(&tr!(l10n, "reading-badge-below"))));
    }
    items
}

fn show_flags(ui: &mut Ui, cx: &ReadingCtx<'_>, m: &Measurement, font_size: f32) {
    let ReadingCtx {
        l10n, tc, state, ..
    } = *cx;
    let text = |label: &str, color: Color32| {
        let text = RichText::new(label).strong().color(color);
        if font_size > 0.0 {
            text.font(FontId::proportional(font_size))
        } else {
            text.small()
        }
    };
    let badge = |ui: &mut Ui, label: &str, color: Color32| {
        ui.label(text(label, color));
    };

    // `shown_badges` is the list, the one the big meter's fit is keyed on.
    // It puts the hazard first, and `badge_tone` paints it in the error
    // color rather than the generic warning one — this is the meter telling
    // the user the probes are on a dangerous potential. Labels are
    // `Flag::label()`'s in the user's language, so in English the badge, the
    // recording panel and the CSV flags column all say "HV!".
    for flag in shown_badges(m).iter() {
        if let Some(label) = l10n.flag(flag) {
            badge(ui, &label, badge_tone(flag, tc));
        }
    }
    // After the meter's own badges, in the same accent as AUTO/HOLD: this is
    // the app's state, not the meter's, and it belongs at the end of the row
    // rather than mixed in among the flags the meter reported.
    if state.scaled {
        badge(ui, &tr!(l10n, "reading-badge-scaled"), tc.accent());
    }
    // While an alarm is set its badge has a slot of its own, as wide as the
    // wider of the two, left blank while the reading is inside: the row
    // stays put as readings cross the limits, rather than jumping, and in a
    // wrapping row a badge can't split across lines.
    if state.alarm_set {
        let color = tc.status_error();
        let galley = |label: &str| {
            WidgetText::from(text(label, color)).into_galley(
                ui,
                Some(TextWrapMode::Extend),
                f32::INFINITY,
                TextStyle::Body,
            )
        };
        let size = [
            tr!(l10n, "reading-badge-above"),
            tr!(l10n, "reading-badge-below"),
        ]
        .map(|label| galley(&label).size())
        .into_iter()
        .fold(Vec2::ZERO, |a, b| a.max(b));
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(size);
            if let Some(label) = state.limit_badge(l10n) {
                ui.add(
                    eframe::egui::Label::new(text(&label, color)).wrap_mode(TextWrapMode::Extend),
                );
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::aux_grid::AuxMetrics;
    use super::aux_grid::AuxRowRects;
    use super::readout::{MODE_READOUT, RANGE_READOUT, show_choice_readout};
    use super::*;
    use crate::app::test_support::{a11y, click_frames, headless_frame, to_rect};
    use crate::listbox::LIVE_CHOICE_MARK;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{AuxValue, Elapsed};
    use dmm_lib::protocol::{Choice, MeterKey, Setting};
    use std::borrow::Cow;

    /// The English the tests read the display in.
    fn en() -> &'static Localizer {
        static EN: std::sync::LazyLock<std::sync::Arc<Localizer>> =
            std::sync::LazyLock::new(crate::l10n::english);
        &EN
    }

    /// Every sub-value drawn.
    fn all_shown() -> &'static AuxShown {
        static ALL: std::sync::LazyLock<AuxShown> = std::sync::LazyLock::new(|| AuxShown {
            pin: Some(0.0),
            ..AuxShown::default()
        });
        &ALL
    }

    /// A reading drawn in English, with no transform or alarm on it.
    fn plain<'a>(tc: &'a ThemeColors, choices: ReadoutChoices<'a>) -> ReadingCtx<'a> {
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

    /// Lay out the sub-value rows in a headless egui context and return the
    /// (label rect, value rect) pairs of the last frame.
    ///
    /// Several frames are run because `egui::Grid` sizes a row from the
    /// heights it recorded on the *previous* frame — on the very first pass
    /// every cell is still its own natural height, so vertical alignment
    /// only becomes meaningful once the grid has settled.
    fn layout_aux_rows(m: &Measurement, font_size: f32) -> Vec<AuxRowRects> {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let mut rects = Vec::new();
        for _ in 0..3 {
            rects.clear();
            headless_frame(&ctx, None, None, vec![], |ui| {
                let cx = plain(&tc, ReadoutChoices::default());
                let id = aux_grid_id(ui);
                rects =
                    show_sub_values(ui, &cx, id, m, font_size, AuxRows::Fewest, width_under(ui))
                        .rects;
            });
        }
        rects
    }

    /// The label and its value must sit on the same line.
    ///
    /// Regression test for the big-meter offset: wrapping the value in a
    /// nested `ui.horizontal` made egui allocate the cell at
    /// `interact_size.y` (~18 px) and then push the taller content down, so
    /// at a 130 px reading font the value hung roughly half a line below its
    /// label. Every cell is a plain label now, and the grid's own
    /// `LEFT_CENTER` alignment lines them up at any size.
    #[test]
    fn aux_label_and_value_share_a_baseline() {
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(23.5),
            "\u{00B0}C",
            StatusFlags::default(),
        );
        m.display_raw = Some("   23.5".to_string());
        m.aux_values = vec![aux("T2", "24.10", "\u{00B0}C"), aux("T1", "23.50", "")];

        // 36.0 is the side-panel reading size, 130.0 a big-meter one.
        for size in [36.0_f32, 130.0] {
            let rows = layout_aux_rows(&m, size);
            assert_eq!(rows.len(), 2, "one row per sub-value at {size} px");
            for (i, (label, value)) in rows.iter().enumerate() {
                let delta = (label.center().y - value.center().y).abs();
                assert!(
                    delta <= 1.0,
                    "row {i} at {size} px: label centre {} vs value centre {} (delta {delta} px)",
                    label.center().y,
                    value.center().y
                );
            }
        }
    }

    /// The compact layout's line for a lone sub-value reads as `aux_summary`
    /// does and is coloured as its row is: the value and unit in the reading
    /// colour (an overload in the error colour), everything else weak.
    #[test]
    fn the_compact_line_colours_its_value_as_the_row_does() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(5.0), "V", StatusFlags::default());
        let mut over = aux("Max", "0", "");
        over.value = MeasuredValue::Overload;
        over.elapsed_secs = Some(Elapsed::At(12));
        let mut average = aux("Average", "4.99", "");
        average.elapsed_secs = Some(Elapsed::Over(125));
        for (lone, value_color, time) in [
            (over, tc.status_error(), "@12s"),
            (average, tc.reading(), "(2m 5s)"),
            (aux("Frequency", "50.01", "Hz"), tc.reading(), ""),
        ] {
            m.aux_values = vec![lone];
            let lone = &m.aux_values[0];
            let mut job = LayoutJob::default();
            let mut weak = Color32::TRANSPARENT;
            headless_frame(&ctx, None, None, vec![], |ui| {
                job = aux_summary_job(ui, en(), &m, lone, &tc);
                weak = ui.visuals().weak_text_color();
            });

            assert_eq!(job.text, m.aux_summary());
            // `append` merges neighbours of one format into a section.
            let colours: Vec<(&str, Color32)> = job
                .sections
                .iter()
                .map(|s| {
                    let text = &job.text[s.byte_range.start.0..s.byte_range.end.0];
                    (text.trim(), s.format.color)
                })
                .filter(|(text, _)| !text.is_empty())
                .collect();
            let mut want = vec![
                (lone.label.as_ref(), weak),
                (lone.display_raw.as_deref().unwrap_or_default(), value_color),
                (lone.unit_or("V"), tc.reading()),
                (time, weak),
            ];
            if value_color == tc.status_error() {
                want[1].0 = "OL";
            }
            want.retain(|(text, _)| !text.is_empty());
            assert_eq!(colours, want);
        }
    }

    /// The compact layout colours the reading as the sized layouts do: an
    /// overload in the error colour, a value past a limit in it too, and the
    /// unit in the reading colour whatever the alarm says.
    #[test]
    fn the_compact_reading_is_coloured_as_the_sized_layouts_colour_it() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let colours = |value: MeasuredValue, alarm: Option<Zone>| {
            let m = Measurement::test_fixture(value, "V", StatusFlags::default());
            let cx = ReadingCtx {
                state: ReadingState {
                    alarm_set: alarm.is_some(),
                    alarm,
                    ..ReadingState::PLAIN
                },
                ..plain(&tc, Default::default())
            };
            let out = headless_frame(&ctx, None, None, vec![], |ui| {
                show_reading_compact(ui, &cx, Some(&m));
            });
            let texts: Vec<(String, Color32)> = crate::app::test_support::drawn_texts(&out)
                .into_iter()
                .filter_map(|t| {
                    let color = t.galley.job.sections.last()?.format.color;
                    Some((t.galley.text().trim().to_string(), color))
                })
                .collect();
            let colour_of = |text: &str| {
                texts
                    .iter()
                    .find(|(t, _)| t == text)
                    .unwrap_or_else(|| panic!("no {text:?} among {texts:?}"))
                    .1
            };
            (colour_of(format_value_display(&m).trim()), colour_of("V"))
        };
        assert_eq!(
            colours(MeasuredValue::Normal(5.0), None),
            (tc.reading(), tc.reading())
        );
        assert_eq!(
            colours(MeasuredValue::Overload, None),
            (tc.status_error(), tc.reading())
        );
        assert_eq!(
            colours(MeasuredValue::Normal(5.0), Some(Zone::Above)),
            (tc.status_error(), tc.reading())
        );
    }

    /// While an alarm is set, the flags row is as wide with the reading
    /// inside the limits as past either one, so nothing after it moves.
    #[test]
    fn the_limit_badge_keeps_its_room() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m = Measurement::test_fixture(MeasuredValue::Normal(5.0), "V", StatusFlags::default());
        let width = |alarm: Option<Zone>, alarm_set: bool| {
            let state = ReadingState {
                scaled: false,
                alarm_set,
                alarm,
                ..ReadingState::PLAIN
            };
            let mut width = 0.0;
            headless_frame(&ctx, None, None, vec![], |ui| {
                width = ui
                    .horizontal(|ui| {
                        show_flags(
                            ui,
                            &ReadingCtx {
                                state,
                                ..plain(&tc, Default::default())
                            },
                            &m,
                            14.0,
                        )
                    })
                    .response
                    .rect
                    .width();
            });
            width
        };
        let inside = width(Some(Zone::Inside), true);
        assert!(inside > width(None, false), "room kept while inside");
        assert_eq!(width(Some(Zone::Above), true), inside);
        assert_eq!(width(Some(Zone::Below), true), inside);
        assert_eq!(width(None, true), inside, "idle or no number");
    }

    /// Rects of the readout row's three kinds of widget — mode label, range
    /// dropdown, AUTO badge — laid out the way the big-meter rows lay them
    /// out, in a headless egui context. `wrapped` picks the two-line row
    /// (`horizontal_wrapped` under the reading) over the inline one (a
    /// `horizontal` after the value and a separator).
    fn layout_readout_row(value_size: f32, wrapped: bool) -> [egui::Rect; 3] {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m = Measurement::test_fixture(
            MeasuredValue::Normal(50.001),
            "mA",
            StatusFlags {
                auto_range: true,
                ..Default::default()
            },
        );
        let mode_size = value_size * MODE_SIZE_RATIO;
        let ranges = range_choices();
        let mut rects = [egui::Rect::NOTHING; 3];
        for _ in 0..2 {
            headless_frame(&ctx, None, None, vec![], |ui| {
                let mut row = |ui: &mut Ui| {
                    let mode = ui
                        .scope(|ui| {
                            show_choice_readout(ui, en(), &MODE_READOUT, "DC mA", mode_size, &[])
                        })
                        .response
                        .rect;
                    let range = ui
                        .scope(|ui| {
                            show_choice_readout(
                                ui,
                                en(),
                                &RANGE_READOUT,
                                "220mA",
                                mode_size,
                                &ranges,
                            )
                        })
                        .response
                        .rect;
                    let badge = ui
                        .scope(|ui| show_flags(ui, &plain(&tc, Default::default()), &m, mode_size))
                        .response
                        .rect;
                    rects = [mode, range, badge];
                };
                if wrapped {
                    ui.label(RichText::new("50.001mA").font(FontId::monospace(value_size)));
                    ui.horizontal_wrapped(row);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("50.001mA").font(FontId::monospace(value_size)));
                        ui.separator();
                        row(ui);
                    });
                }
            });
        }
        rects
    }

    /// The range dropdown and the AUTO badge must sit level with the mode
    /// label at any reading size.
    ///
    /// Regression test for the big-meter offset: `ComboBox::show_ui` lays
    /// the box out in a nested `ui.horizontal`, whose row starts
    /// `interact_size.y` (~18 px) tall and pushes taller content down, so at
    /// a 130 px reading the dropdown hung about 23 px below its label — and,
    /// in the wrapped row, dragged the badge after it half as far.
    #[test]
    fn readout_dropdown_and_badge_share_a_baseline() {
        // 36.0 is the side-panel reading size, 130.0 a big-meter one.
        for wrapped in [false, true] {
            for size in [36.0_f32, 130.0] {
                let [mode, range, badge] = layout_readout_row(size, wrapped);
                for (name, rect) in [("dropdown", range), ("badge", badge)] {
                    let delta = (rect.center().y - mode.center().y).abs();
                    assert!(
                        delta <= 1.0,
                        "{name} at {size} px (wrapped: {wrapped}): centre {} vs label centre {} (delta {delta} px)",
                        rect.center().y,
                        mode.center().y
                    );
                }
            }
        }
    }

    /// A reading with `rows` sub-values, the first `with_secs` of them
    /// stamped as MIN/MAX extremes are.
    fn reading_with_rows(rows: usize, with_secs: usize) -> Measurement {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        m.aux_values = (0..rows)
            .map(|i| {
                let mut a = aux(["Max", "Average", "Min", "Raw"][i], &format!("1.{i}25"), "");
                a.elapsed_secs = (i < with_secs).then_some(Elapsed::At(12));
                a
            })
            .collect();
        m
    }

    /// The grid as drawn: run a few frames, as the grid sizes its columns
    /// from the frame before, and return the last frame's rect.
    fn drawn_grid(m: &Measurement, font_size: f32) -> egui::Rect {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let mut rect = egui::Rect::NOTHING;
        for _ in 0..3 {
            headless_frame(&ctx, None, None, vec![], |ui| {
                let id = aux_grid_id(ui);
                let cx = plain(&tc, ReadoutChoices::default());
                rect = ui
                    .scope(|ui| {
                        show_sub_values(ui, &cx, id, m, font_size, AuxRows::Fewest, width_under(ui))
                    })
                    .response
                    .rect;
            });
        }
        rect
    }

    fn grid_metrics(m: &Measurement, font_size: f32) -> (AuxMetrics, Vec2) {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let mut metrics = None;
        let mut min_cell = Vec2::ZERO;
        headless_frame(&ctx, None, None, vec![], |ui| {
            let cx = plain(&tc, ReadoutChoices::default());
            metrics = AuxMetrics::measure(ui, &cx, m, font_size);
            min_cell = ui.spacing().interact_size;
        });
        (metrics.expect("the reading has sub-values"), min_cell)
    }

    /// The beside layout centres the grid on a height worked out from the
    /// text, and the fit adds the grid's width to the line's: both are only
    /// right if the worked-out size is the size the grid draws at. Laid out
    /// at the size drawn it matches to the pixel; scaled from the side
    /// panel's size, as the fit scales it, to within a couple of percent.
    #[test]
    fn the_grid_size_worked_out_from_the_text_is_the_size_drawn() {
        let base = BASE_READING_FONT_SIZE * MODE_SIZE_RATIO;
        for (rows, secs) in [(1, 0), (1, 1), (2, 0), (4, 0), (3, 3)] {
            let m = reading_with_rows(rows, secs);
            // 14.4 is the side panel's mode size, 52 a 130 px big meter's.
            for size in [base, 52.0] {
                let drawn = drawn_grid(&m, size).size();
                let (exact, min_cell) = grid_metrics(&m, size);
                // The test's screen is wide enough for every column.
                let worked_out = exact.size(1, size, min_cell);
                assert!(
                    (worked_out - drawn).abs().max_elem() <= 1.0,
                    "{rows} ({secs} stamped) at {size}: worked out {worked_out:?}, drawn {drawn:?}"
                );
                let (scaled, _) = grid_metrics(&m, base);
                let scaled = scaled.size(1, size, min_cell);
                let off = ((scaled - drawn) / drawn).abs().max_elem();
                assert!(
                    off <= 0.02,
                    "{rows} ({secs} stamped) at {size}: scaled {scaled:?}, drawn {drawn:?}"
                );
            }
        }
    }

    /// Bounds of the plain label whose text contains `needle`. Labels carry
    /// their text as the node's value, and so does the spoken reading, whose
    /// whole sentence would match: it is the one live node, skipped here.
    fn label_bounds(nodes: &[(NodeId, Node)], needle: &str) -> egui::Rect {
        let (_, node) = nodes
            .iter()
            .find(|(_, n)| n.live().is_none() && n.value().is_some_and(|t| t.contains(needle)))
            .unwrap_or_else(|| panic!("no label reads {needle:?}"));
        to_rect(node.bounds().expect("drawn widgets have bounds"))
    }

    /// Value │ sub-values │ mode: the three blocks run left to right and sit
    /// centred on each other, whether the grid is shorter than the value
    /// (two rows) or outgrows it (four). A nested layout placed at its
    /// natural size starts `interact_size.y` tall and grows downwards, which
    /// left the value hanging under the grid and the mode line.
    #[test]
    fn the_beside_row_centres_value_sub_values_and_mode() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        for rows in [2, 4] {
            let m = reading_with_rows(rows, 0);
            for size in [36.0_f32, 130.0] {
                let mut nodes = Vec::new();
                for _ in 0..3 {
                    nodes = run_frame(&ctx, Vec::new(), |ui| {
                        show_reading_beside(
                            ui,
                            &plain(&tc, ReadoutChoices::default()),
                            &m,
                            size,
                            AuxRows::Whole(rows),
                        )
                        .0
                    })
                    .nodes;
                }
                let case = format!("{rows} rows at {size} px");
                let value = label_bounds(&nodes, "5.678");
                let grid = label_bounds(&nodes, "Max")
                    .union(label_bounds(&nodes, "1.025"))
                    .union(label_bounds(&nodes, &format!("1.{}25", rows - 1)));
                let mode = label_bounds(&nodes, "DC V");
                for (name, rect) in [("sub-values", grid), ("mode", mode)] {
                    let delta = (rect.center().y - value.center().y).abs();
                    assert!(
                        delta <= 1.0,
                        "{case}: {name} centre {} vs value centre {} (delta {delta} px)",
                        rect.center().y,
                        value.center().y
                    );
                }
                assert!(
                    value.right() < grid.left() && grid.right() < mode.left(),
                    "{case}: value {value:?}, sub-values {grid:?}, mode {mode:?} out of order"
                );
            }
        }
    }

    /// Both one-row layouts measure the line the fit caches for both, so
    /// they must agree on it, with selectors on the line or without: a
    /// disagreement makes each pass undo the one before.
    #[test]
    fn both_one_row_layouts_measure_the_same_line() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m = reading_with_rows(2, 0);
        let offered = two_choices();
        for choices in [ReadoutChoices::default(), modes(&offered)] {
            for size in [36.0_f32, 130.0] {
                let mut lines = [Vec2::ZERO; 2];
                for (i, beside) in [false, true].into_iter().enumerate() {
                    for _ in 0..3 {
                        headless_frame(&ctx, None, None, vec![], |ui| {
                            lines[i] = if beside {
                                show_reading_beside(
                                    ui,
                                    &plain(&tc, choices),
                                    &m,
                                    size,
                                    AuxRows::Whole(2),
                                )
                                .1
                            } else {
                                show_reading_inline(
                                    ui,
                                    &plain(&tc, choices),
                                    Some(&m),
                                    size,
                                    RangeAtRest::Nothing,
                                    &|_| AuxRows::Fewest,
                                    NoReadingText::Plain,
                                )
                                .1
                            };
                        });
                    }
                }
                let [below, beside] = lines;
                let selectors = choices.any_offered();
                assert!(
                    (below.x - beside.x).abs() <= 1.0,
                    "selectors {selectors}, {size} px: below's line is {below:?}, beside's {beside:?}"
                );
            }
        }
    }

    /// A layout switch keeps the sub-value grid's id. A grid under a new id
    /// hides itself for a sizing pass and discards the frame — and that
    /// discarded frame counted against the fit's re-measure passes.
    #[test]
    fn switching_to_beside_keeps_the_grid() {
        let ctx = crate::app::styled_context();
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m = reading_with_rows(1, 0);
        // A discarded frame is run again inside the same `run_ui`, so it
        // shows as the closure running twice.
        let passes = |beside: bool| {
            let mut passes = 0;
            headless_frame(&ctx, None, None, vec![], |ui| {
                passes += 1;
                if beside {
                    let _ = show_reading_beside(
                        ui,
                        &plain(&tc, Default::default()),
                        &m,
                        130.0,
                        AuxRows::Whole(1),
                    );
                } else {
                    let _ = show_reading_inline(
                        ui,
                        &plain(&tc, Default::default()),
                        Some(&m),
                        130.0,
                        RangeAtRest::Nothing,
                        &|_| AuxRows::Fewest,
                        NoReadingText::Plain,
                    );
                }
            });
            passes
        };
        for _ in 0..3 {
            passes(false);
        }
        assert_eq!(passes(true), 1, "the grid started over under a new id");
    }

    /// Single-display meters must draw nothing at all — no grid, no row.
    #[test]
    fn aux_rows_draw_nothing_without_sub_values() {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(1.234), "V", StatusFlags::default());
        assert!(m.aux_values.is_empty());
        assert!(layout_aux_rows(&m, 130.0).is_empty());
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
                let fit = ReadingFit {
                    base_content_height: 0.0,
                    guessed: false,
                    button: Vec2::ZERO,
                    button_shown: false,
                    ratios: &ReadingRatios {
                        w: 4.9,
                        h: 1.7,
                        row_w: 7.0,
                        row_h: 1.2,
                    },
                };
                show_reading_large(ui, cx, Some(m), fit, NoReadingText::Plain);
            } else {
                show_reading_scaled(ui, cx, Some(m), pct);
            }
            ui.label("below");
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
    /// the column does. Without sub-values the line takes what it needs. The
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
                    if rows == 0 {
                        assert_eq!(last, start, "{case}: nothing to hold still");
                        gave_back += usize::from(tops.len() > 1);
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

    /// The layouts the readout appears in, drawn at the side-panel size.
    const LAYOUTS: [&str; 4] = ["two-line", "inline", "beside", "compact"];

    fn draw_reading(
        ui: &mut Ui,
        layout: &str,
        m: &Measurement,
        choices: ReadoutChoices<'_>,
    ) -> Option<ReadoutPick> {
        let tc = crate::settings::Settings::default().theme_colors(true);
        match layout {
            "two-line" => show_reading_sized(
                ui,
                &plain(&tc, choices),
                Some(m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            ),
            "inline" => {
                show_reading_inline(
                    ui,
                    &plain(&tc, choices),
                    Some(m),
                    BASE_READING_FONT_SIZE,
                    RangeAtRest::Nothing,
                    &|_| AuxRows::Fewest,
                    NoReadingText::Plain,
                )
                .0
            }
            "beside" => {
                show_reading_beside(
                    ui,
                    &plain(&tc, choices),
                    m,
                    BASE_READING_FONT_SIZE,
                    AuxRows::Whole(m.aux_values.len()),
                )
                .0
            }
            _ => show_reading_compact(ui, &plain(&tc, choices), Some(m)),
        }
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
                draw_reading(ui, "two-line", &m, modes(&[]))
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
            show_reading_sized(
                ui,
                &plain(&tc, modes(&[])),
                None,
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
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
        let notice = NoReadingText::Notice {
            title: "Waiting for meter...",
            hint: "Press F11 for details",
            tooltip: "Check the meter is on.",
            color: Color32::YELLOW,
        };
        let f = run_frame(&ctx, vec![], |ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&[])),
                None,
                BASE_READING_FONT_SIZE,
                notice,
            )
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
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = two_choices();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                200.0,
                NoReadingText::Plain,
            )
        };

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
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        let choices = two_choices();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        };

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
                draw_reading(ui, "two-line", &m, ranges(&choices))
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

    /// The single-line layouts never carried a range label, and a meter that
    /// cannot be ranged must not gain one there.
    #[test]
    fn the_single_line_layouts_show_no_range_without_choices() {
        let m = ranged_reading();
        for layout in ["inline", "compact"] {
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
        let mut draw = |ui: &mut Ui| draw_reading(ui, "two-line", &m, both);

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
                show_reading_sized(
                    ui,
                    &ReadingCtx {
                        state,
                        ..plain(&tc, modes(&modes_offered))
                    },
                    m,
                    BASE_READING_FONT_SIZE,
                    NoReadingText::Plain,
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
        let mut draw = |ui: &mut Ui| draw_reading(ui, "two-line", &m, ranges(&choices));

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
        let mut draw = |ui: &mut Ui| draw_reading(ui, "two-line", &m, ranges(&choices));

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

    fn keyboard_fixture() -> (Measurement, Vec<Choice>, ThemeColors) {
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), "V", StatusFlags::default());
        (
            m,
            two_choices(),
            crate::settings::Settings::default().theme_colors(true),
        )
    }

    /// Opening the list — by Enter on the Tab-focused readout, and by a
    /// click — puts focus straight on the live entry: Enter would pick it,
    /// and a screen reader announces it, with no Tab needed first.
    #[test]
    fn opening_the_list_focuses_the_live_entry() {
        let (m, choices, tc) = keyboard_fixture();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        };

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
        let (m, choices, tc) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        };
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
        let (m, choices, tc) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        };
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
        let (m, choices, tc) = keyboard_fixture();
        let ctx = crate::app::styled_context();
        let mut draw = |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, modes(&choices)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        };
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
        let (m, choices, tc) = keyboard_fixture();
        for modifiers in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
            let ctx = crate::app::styled_context();
            let mut draw = |ui: &mut Ui| {
                show_reading_sized(
                    ui,
                    &plain(&tc, modes(&choices)),
                    Some(&m),
                    BASE_READING_FONT_SIZE,
                    NoReadingText::Plain,
                )
            };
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
        let tc = crate::settings::Settings::default().theme_colors(true);
        let m =
            Measurement::test_fixture(MeasuredValue::Normal(5.678), unit, StatusFlags::default());
        move |ui: &mut Ui| {
            show_reading_sized(
                ui,
                &plain(&tc, keys(KEYS)),
                Some(&m),
                BASE_READING_FONT_SIZE,
                NoReadingText::Plain,
            )
        }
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
