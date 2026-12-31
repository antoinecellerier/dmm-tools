//! The big meter: a reading as large as the window lets it be, with what is
//! under it in proportion.

use dmm_lib::measurement::Measurement;
use dmm_shared::tr;
use eframe::egui::{Color32, Ui};

use super::aux_fold::CornerWarnings;
use super::column::{Reading, Spoken, epoch, reading_line};
use super::scale::{GAP, HINT, LEGIBLE, VALUE, WIDE_GAP, WORDS, WORDS_SHRINK_TO, shrinks};
use super::{BASE_READING_FONT_SIZE, Folded, MIN_BIG_METER_FONT_SIZE, ReadingCtx};
use crate::layout::{
    Align, AsNode as _, Cx, Node, Part, Piece, Text, choice, column, fill, filler, form, forms, id,
    nothing, parts, piece, pt, row, rule, sized_text, text, wrap,
};

/// All the sub-values show while that leaves the value this large, a quarter
/// over its size beside the graph. One limit rather than a share of the size
/// the pinned ones alone would leave it, which falls and rises again as a
/// window grows.
const ALL_SHOW_FROM: f32 = 1.25 * BASE_READING_FONT_SIZE;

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
    pub(crate) below: Vec<Part>,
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
        in_proportion: true,
    };
    let mode_rows = wrap![reading.mode_parts()].gap(WIDE_GAP);
    let stay = folded.map_or(by.aux, |folded| &folded.shown);
    let parts = ReadingParts {
        value: reading.value(),
        mode: reading.mode_beside(),
        mode_rows: mode_rows.hold("big mode rows"),
        has_sub_values: !stay.of(m).aux_values.is_empty() || stay.fold.is_some(),
    };
    let value = |least, most, ways| fill("big value", least, most, ways);
    let all = folded.map(|_| {
        let all = big.arranged(&parts, reading.sub_values_of(by.aux), Shown::All);
        value(ALL_SHOW_FROM, LARGEST, all)
    });
    let name = epoch(&by, m);
    let some = reading.sub_values_of(stay);
    let whole = |big: &Big<'_>| big.arranged(&parts, some.clone(), Shown::Some);
    let rest = if m.aux_values.len() > 1 {
        // Their text shrinks no more under this size of the value: they scroll.
        let view = id(("sub-values", &name));
        let some = reading.sub_values_in(stay, Some(view));
        // A narrow window can be high enough not to need the scroll bar.
        let scrolled = |big: &Big<'_>| {
            let mut ways = whole(big);
            ways.extend(big.arranged(&parts, some.clone(), Shown::Scrolled));
            value(MIN_BIG_METER_FONT_SIZE, WORDS_SHRINK_TO, ways)
        };
        forms![
            form("whole", value(WORDS_SHRINK_TO, LARGEST, whole(&big))),
            form("scrolled", scrolled(&big)),
            form("bare", scrolled(&bare)),
        ]
    } else {
        let full = |big| value(MIN_BIG_METER_FONT_SIZE, LARGEST, whole(big));
        forms![form("whole", full(&big)), form("bare", full(&bare))]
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

/// What the arrangements of a reading are made of, the same in each.
struct ReadingParts {
    value: Node,
    /// The mode line beside the value, and on rows of its own.
    mode: Node,
    mode_rows: Node,
    has_sub_values: bool,
}

struct Big<'a> {
    cx: Cx<'a>,
    around: &'a Around<'a>,
}

impl Big<'_> {
    /// The ways the parts of a `reading` can stand, for whichever leaves its
    /// value the largest: the mode line right of the value or under it, over
    /// the sub-values, or those between the two. What is in the corner of a
    /// narrow window can have a line of its own.
    fn arranged(
        &self,
        reading: &ReadingParts,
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
        let has_any = reading.has_sub_values;
        let below = || has_any.then(|| sub_values.clone());
        let whole = |parts| self.whole(parts, shown != Shown::All, false);

        let ReadingParts { value, mode, .. } = reading;
        let line = reading_line(value.clone(), mode.clone());
        let under = parts![value.clone(), reading.mode_rows.clone(), below()];
        let has_corner = self.around.corner.is_some() || self.around.warnings.is_some();
        let apart = || self.whole(under.clone(), shown != Shown::All, true);
        let beside = || {
            let middle = |node: Node| column![filler(), node, filler()];
            let sub_values = match shown {
                Shown::Scrolled => sub_values.clone(),
                _ => middle(sub_values.clone()),
            };
            let divider = || rule(0.0).beside(VALUE);
            row![
                middle(value.clone()),
                divider(),
                sub_values,
                divider(),
                middle(mode.clone()),
            ]
            .gap(GAP)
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
                // They have what it leaves, and their place whether any warns
                // or not, or the reading would move each time.
                Some(warnings) => parts![last, piece(warnings.clone()).grow(LAST)],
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
            (Some(notice), _) => text(notice.title, WORDS)
                .color(notice.color)
                .hover(notice.help),
            (None, gone) => text(gone?, WORDS).unseen(),
        };
        let line = shrinks(LEGIBLE, title.folds());
        // As high for a longer title in smaller text.
        let high = text("", WORDS).unseen();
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
                let text = text.hover(help);
                if folds { text.folds() } else { text }
            };
            column![
                shown(text(title, WORDS).color(color)),
                (!hint.is_empty()).then(|| shown(text(hint, HINT).color(weak))),
            ]
        };
        let dashes = || text(crate::NO_DATA, VALUE).mono().color(weak);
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
        let large = forms![
            form("line", placed(self, line)),
            form("under", under(self, false)),
        ];
        let large = fill("big value", MIN_BIG_METER_FONT_SIZE, LARGEST, large);
        let small = |big| sized_text(pt(MIN_BIG_METER_FONT_SIZE), under(big, true));
        choice(
            "big reading",
            forms![
                form("whole", large),
                form("small", small(self)),
                form("bare", small(bare)),
            ],
        )
    }
}
