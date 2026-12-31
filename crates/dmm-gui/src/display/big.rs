//! The big meter: a reading as large as the window lets it be, with what is
//! under it in proportion.

use dmm_lib::measurement::Measurement;
use dmm_shared::tr;
use eframe::egui::{Color32, Ui};

use super::aux_fold::{AUX_TEXT, CornerWarnings};
use super::column::{BLOCKS, FULL_SIZE_FROM, Reading, Spoken, VALUE, epoch};
use super::readout::RangeAtRest;
use super::{
    BASE_READING_FONT_SIZE, Folded, MIN_AUX_FONT_SIZE, MIN_BIG_METER_FONT_SIZE, MODE_SIZE_RATIO,
    ReadingCtx,
};
use crate::layout::{
    Align, AsNode as _, Cx, Len, Node, Part, Piece, Text, choice, column, em, fill, filler,
    fit_width, form, forms, id, nothing, parts, pt, row, rule, sized_text, text, wrap,
};

/// The text of what stands under the reading: the buttons, the
/// specifications, the statistics.
pub(crate) const UNDER_READING: Len = em(1.0 / 3.0, MIN_AUX_FONT_SIZE);

/// All the sub-values show while that leaves the value this large, a quarter
/// over its size beside the graph. One limit rather than a share of the size
/// the pinned ones alone would leave it, which falls and rises again as a
/// window grows.
const ALL_SHOW_FROM: f32 = 1.25 * BASE_READING_FONT_SIZE;

/// The size of the hint under a notice's title, relative to the title's.
const HINT_SIZE_RATIO: f32 = 0.6;
/// So small a share of what is left over that anything else that grows has
/// all of it.
const LAST: f32 = 0.001;

/// Larger than any window has room for.
const LARGEST: f32 = 4000.0;

/// What is wrong with the connection, where a window filled by the reading
/// has no room for the help.
#[derive(Clone, Copy)]
pub(crate) struct Notice<'a> {
    pub(crate) title: &'a str,
    /// How to reach the whole help.
    pub(crate) hint: &'a str,
    /// The help.
    pub(crate) help: &'a str,
    pub(crate) color: Color32,
}

/// What the big meter has besides the reading.
#[derive(Clone)]
pub(crate) struct Around<'a> {
    /// What is wrong, in place of a reading or on a line under it.
    pub(crate) notice: Option<Notice<'a>>,
    /// The notice was on a line under the reading, which its room is kept for.
    pub(crate) gone: Option<&'a str>,
    /// Under the reading, from the top.
    pub(crate) below: Vec<Node>,
    /// In the bottom right corner.
    pub(crate) corner: Option<Node>,
    /// Beside it: the folded sub-values that warn, where nothing else says so.
    pub(crate) warnings: Option<CornerWarnings>,
}

/// The reading as large as its place allows, with what is `around` it.
///
/// Its sub-values all show while it stays large. Else the ones that stay do,
/// the `folded` form, and in a small window those scroll. In the smallest
/// there is no button in the corner.
pub(crate) fn big_reading(
    ui: &Ui,
    by: ReadingCtx<'_>,
    m: Option<&Measurement>,
    folded: Option<&Folded>,
    around: &Around<'_>,
) -> Node {
    let cx = by.cx(ui);
    let bare = Around {
        corner: None,
        ..around.clone()
    };
    let (big, bare) = (Big { cx, around }, Big { cx, around: &bare });
    let Some(m) = m else {
        return big.no_reading(&bare);
    };
    let reading = Reading {
        cx,
        by,
        m,
        folded,
        said_whole: false,
        in_proportion: true,
    };
    let value = |least, most, ways| fill("big value", least, most, ways);
    let all = folded.map(|_| {
        let all = big.arranged(&reading, reading.sub_values_of(by.aux), Shown::All);
        value(ALL_SHOW_FROM, LARGEST, all)
    });
    let name = epoch(&by, m);
    let stay = folded.map_or(by.aux, |folded| &folded.shown);
    let some = reading.sub_values_of(stay);
    let whole = |big: &Big<'_>| big.arranged(&reading, some.clone(), Shown::Some);
    let rest = if m.aux_values.len() > 1 {
        // Their text shrinks no more under this size of the value: they scroll.
        let view = id(("sub-values", &name));
        let some = reading.sub_values_in(stay, Some(view));
        // A narrow window can be high enough not to need the scroll bar.
        let scrolled = |big: &Big<'_>| {
            let mut ways = whole(big);
            ways.extend(big.arranged(&reading, some.clone(), Shown::Scrolled));
            value(MIN_BIG_METER_FONT_SIZE, FULL_SIZE_FROM, ways)
        };
        vec![
            form("whole", value(FULL_SIZE_FROM, LARGEST, whole(&big))),
            form("scrolled", scrolled(&big)),
            form("bare", scrolled(&bare)),
        ]
    } else {
        let full = |big| value(MIN_BIG_METER_FONT_SIZE, LARGEST, whole(big));
        vec![form("whole", full(&big)), form("bare", full(&bare))]
    };
    choice("big reading", forms![all.map(|all| form("all", all)), rest]).epoch(&name)
}

/// Which sub-values a form of the reading draws.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    All,
    /// The ones that stay where the others are folded.
    Some,
    /// Those, in a view they scroll in.
    Scrolled,
}

struct Big<'a> {
    cx: Cx<'a>,
    around: &'a Around<'a>,
}

impl Big<'_> {
    /// The ways the parts of `reading` can stand, for whichever leaves its
    /// value the largest: the mode line right of the value or under it, over
    /// the sub-values, or those between the two. What is in the corner of a
    /// narrow window can have a line of its own.
    fn arranged(
        &self,
        reading: &Reading<'_>,
        sub_values: Node,
        shown: Shown,
    ) -> Vec<dmm_layout::Form<Piece>> {
        let [on_line, stacked, corner_apart, between] = match shown {
            Shown::Scrolled => [
                "line/scroll",
                "under/scroll",
                "apart/scroll",
                "beside/scroll",
            ],
            _ => ["line", "under", "apart", "beside"],
        };
        // None at all rather than an empty part, which the corner would have a
        // line beside.
        let has_any = !reading.m.aux_values.is_empty();
        let below = || has_any.then(|| sub_values.clone());
        let whole = |parts| self.whole(parts, shown != Shown::All, false);

        let line = reading.line(AUX_TEXT, RangeAtRest::Nothing);
        let mode_rows = wrap![reading.mode_parts(AUX_TEXT, RangeAtRest::Label)]
            .gap(em(0.5 * MODE_SIZE_RATIO, 2.0))
            .hold("big mode rows");
        let under = parts![reading.value(), mode_rows, below()];
        let has_corner = self.around.corner.is_some() || self.around.warnings.is_some();
        let apart = || self.whole(under.clone(), shown != Shown::All, true);
        let beside = || {
            let middle = |node: Node| column![filler(), node, filler()];
            let sub_values = match shown {
                Shown::Scrolled => sub_values.clone(),
                _ => middle(sub_values.clone()),
            };
            let divider = || rule(0.0).beside(VALUE);
            let mode = reading.mode_beside(AUX_TEXT, RangeAtRest::Nothing);
            row![
                middle(reading.value()),
                divider(),
                sub_values,
                divider(),
                middle(mode),
            ]
            .gap(BLOCKS)
            .align(Align::Fill)
        };
        forms![
            form(on_line, whole(parts![line, below()])),
            form(stacked, whole(under.clone())),
            has_corner.then(|| form(corner_apart, apart())),
            has_any.then(|| form(between, whole(parts![beside()]))),
        ]
    }

    /// The `parts` of a reading with what goes under them.
    fn whole(&self, parts: Vec<Part>, folded: bool, apart: bool) -> Node {
        let warnings = self.around.warnings.as_ref().filter(|_| folded);
        self.over_corner(parts![parts, self.notice_line()], warnings, apart)
    }

    /// `parts` over what is below the reading, the last of all beside what is
    /// in the corner, or that `apart` under them: nothing runs into it.
    fn over_corner(
        &self,
        parts: Vec<Part>,
        warnings: Option<&CornerWarnings>,
        apart: bool,
    ) -> Node {
        let button = self.around.corner.clone();
        let mut parts = parts![parts, self.around.below.clone()];
        if warnings.is_some() || button.is_some() {
            let last = if apart { None } else { parts.pop() };
            // What does not scroll stays under the part before it.
            let last = column![last, nothing().grow(LAST)];
            let last = match warnings {
                // They have what it leaves.
                Some(warnings) => parts![last, warnings.clone().node()],
                None => parts![last.grow(1.0)],
            };
            let button = button.map(|button| column![filler(), button]);
            // Down to the corner, once what scrolls has its height.
            let line = row![last, button].align(Align::Fill).grow(LAST);
            parts = parts![parts, line];
        }
        column![parts].gap(self.cx.line_gap())
    }

    /// The notice's title under a reading that is still on screen: that is as
    /// the meter last sent it, and this line all that says it is not live. One
    /// too wide for the window is smaller, and at its smallest it folds. Its
    /// place stays when it goes: a meter that misses a read now and then would
    /// have the reading change size each time.
    fn notice_line(&self) -> Option<Node> {
        let title = match (&self.around.notice, self.around.gone) {
            (Some(notice), _) => text(notice.title, AUX_TEXT)
                .color(notice.color)
                .hover(notice.help),
            (None, gone) => text(gone?, AUX_TEXT).unseen(),
        };
        let line = title.clone().folds();
        let line = fit_width(pt(MIN_AUX_FONT_SIZE), em(1.0, 0.0), line).fitting(title);
        // As high for a longer title in smaller text.
        let high = text("", AUX_TEXT).unseen();
        Some(row![high, line].align(Align::Center))
    }

    /// Dashes in place of a reading, and what is wrong or that there is none.
    fn no_reading(&self, bare: &Self) -> Node {
        let Cx { l10n, .. } = self.cx;
        let weak = self.cx.weak();
        let none = tr!(l10n, "reading-none");
        let (title, hint, help, color) = match &self.around.notice {
            Some(notice) => (notice.title, notice.hint, notice.help, notice.color),
            None => (&*none, "", "", weak),
        };
        // Trailing dots are animation, not speech: a screen reader would
        // repeat the sentence as the waiting notice cycles through them.
        let mut said = title.trim_end_matches(['.', ' ']).to_owned();
        if !hint.is_empty() {
            said = format!("{said}{}{hint}", tr!(l10n, "reading-spoken-separator"));
        }
        let words = |folds: bool| {
            let shown = |text: Text| {
                let text = text.hover(help).silent();
                if folds { text.folds() } else { text }
            };
            let small = em(HINT_SIZE_RATIO * AUX_TEXT.em, AUX_TEXT.least);
            column![
                shown(text(title, AUX_TEXT).color(color)),
                (!hint.is_empty()).then(|| shown(text(hint, small).color(weak))),
            ]
        };
        let dashes = || text(crate::NO_DATA, VALUE).mono().color(weak).silent();
        let placed = |big: &Self, what: Node| {
            let around = Spoken {
                said: None,
                no_reading: said.clone(),
                help: help.to_owned(),
            };
            let what = what.inside(around).id("value");
            big.over_corner(parts![what], None, false)
        };
        let line = row![dashes(), words(false)].gap(self.cx.gap());
        let under = |big, folds| placed(big, column![dashes(), words(folds)]);
        let large = vec![
            form("line", placed(self, line)),
            form("under", under(self, false)),
        ];
        let large = fill("big value", MIN_BIG_METER_FONT_SIZE, LARGEST, large);
        let small = |big| sized_text(pt(MIN_BIG_METER_FONT_SIZE), under(big, true));
        choice(
            "big reading",
            vec![
                form("whole", large),
                form("small", small(self)),
                form("bare", small(bare)),
            ],
        )
    }
}
