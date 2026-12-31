//! The reading: what it is made of (`column`), as large as a window lets it be
//! (`big`), with the sub-values that are folded (`aux_fold`) or scroll
//! (`aux_scroll`), the lists on its mode line (`readout`), the sizes of its
//! texts (`scale`), and what a screen reader says of it (`text`).

mod aux_fold;
mod aux_scroll;
mod big;
mod column;
mod readout;
mod scale;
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
pub(crate) use big::{Around, Notice, big_reading};
pub(crate) use column::{DASHES, aux_color, reading};
pub use readout::{ReadoutChoices, ReadoutPick};
pub(crate) use scale::UNDER_READING;
use text::{format_value_display, live_region_context, live_region_fingerprint, live_region_label};
pub(crate) use text::{spoken_amount, spoken_unit};

/// Base font size for the primary reading in the wide (side panel) layout.
pub(crate) const BASE_READING_FONT_SIZE: f32 = 36.0;

/// Minimum font size for the big meter scaled reading. Smaller than
/// `BASE_READING_FONT_SIZE` so the window can shrink to a tiny widget.
pub(crate) const MIN_BIG_METER_FONT_SIZE: f32 = 12.0;

/// Font size for the primary reading in the compact (narrow) layout.
const COMPACT_READING_FONT_SIZE: f32 = 28.0;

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
        Cx::new(ui, self.l10n, *self.tc)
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
mod tests;
