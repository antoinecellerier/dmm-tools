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
    /// What is wrong, in place of a reading, or under it or its mode line.
    pub(crate) notice: Option<Notice<'a>>,
    /// The last notice there was with this reading in this window, whose room
    /// is kept, and a number for the two.
    pub(crate) gone: Option<(u64, &'a str)>,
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
    let with_notice = |place: fn(&Reading<'_>, Node) -> Node| {
        let title = big.held_title()?;
        Some(place(&reading, title))
    };
    let stay = folded.map_or(by.aux, |folded| &folded.shown);
    let parts = ReadingParts {
        value: reading.value(),
        mode: reading.mode_beside(),
        mode_rows: mode_rows.hold("big mode rows"),
        mode_then_notice: with_notice(|reading, title| {
            row![reading.mode_beside(), title]
                .gap(WIDE_GAP)
                .align(Align::Center)
        }),
        mode_over_notice: with_notice(|reading, title| {
            column![reading.mode_beside(), title].gap(reading.cx.line_gap())
        }),
        rows_then_notice: with_notice(|reading, title| {
            let rows = wrap![reading.mode_parts(), title].gap(WIDE_GAP);
            rows.hold("big mode rows with the notice")
        }),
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
    /// The same with what is wrong after the mode line, under it, and after
    /// the last of its rows or on one more.
    mode_then_notice: Option<Node>,
    mode_over_notice: Option<Node>,
    rows_then_notice: Option<Node>,
    has_sub_values: bool,
}

struct Big<'a> {
    cx: Cx<'a>,
    around: &'a Around<'a>,
}

impl Big<'_> {
    /// The ways the parts of a `reading` can stand, for whichever leaves its
    /// value the largest: the mode line right of the value or under it, over
    /// the sub-values, or those between the two. What is wrong can be by the
    /// mode line, and is else under them all. What is in the corner of a narrow
    /// window can have a line of its own.
    fn arranged(
        &self,
        reading: &ReadingParts,
        sub_values: Node,
        shown: Shown,
    ) -> Vec<dmm_layout::Form<Piece>> {
        // None at all rather than an empty part, which the corner would have a
        // line beside.
        let has_any = reading.has_sub_values;
        let below = || has_any.then(|| sub_values.clone());
        let warnings = self.around.warnings.as_ref();
        let warnings = warnings.filter(|_| shown != Shown::All);
        let told = |parts| self.over_corner(parts, warnings, false);
        let whole = |parts| told(parts![parts, self.notice_line()]);

        let ReadingParts { value, mode, .. } = reading;
        let line = |mode: &Node| parts![reading_line(value.clone(), mode.clone()), below()];
        let under = |rows: &Node| parts![value.clone(), rows.clone(), below()];
        let has_corner = self.around.corner.is_some() || warnings.is_some();
        let apart = || {
            let parts = parts![under(&reading.mode_rows), self.notice_line()];
            self.over_corner(parts, warnings, true)
        };
        let beside = |mode: &Node| {
            let middle = |node: Node| column![filler(), node, filler()];
            let sub_values = match shown {
                Shown::Scrolled => sub_values.clone(),
                _ => middle(sub_values.clone()),
            };
            let divider = || rule(0.0).beside(VALUE);
            let row = row![
                middle(value.clone()),
                divider(),
                sub_values,
                divider(),
                middle(mode.clone()),
            ];
            parts![row.gap(GAP).align(Align::Fill)]
        };
        // Of two that leave the value as large, the first is taken: what is
        // wrong goes after the mode, then under it, then on its own line.
        let after = reading.mode_then_notice.as_ref();
        let over = reading.mode_over_notice.as_ref();
        let rows = reading.rows_then_notice.as_ref();
        let way = |still, scrolled, node| match shown {
            Shown::Scrolled => form(scrolled, node),
            _ => form(still, node),
        };
        let sides = if has_any {
            forms![
                after.map(|mode| way("beside/after", "beside/after/scroll", told(beside(mode)))),
                over.map(|mode| way("beside/over", "beside/over/scroll", told(beside(mode)))),
                way("beside", "beside/scroll", whole(beside(mode))),
            ]
        } else {
            Vec::new()
        };
        forms![
            after.map(|mode| way("line/after", "line/after/scroll", told(line(mode)))),
            over.map(|mode| way("line/over", "line/over/scroll", told(line(mode)))),
            way("line", "line/scroll", whole(line(mode))),
            rows.map(|rows| way("under/after", "under/after/scroll", told(under(rows)))),
            way("under", "under/scroll", whole(under(&reading.mode_rows))),
            has_corner.then(|| way("apart", "apart/scroll", apart())),
            sides,
        ]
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
        let line = shrinks(LEGIBLE, self.notice_title()?.folds());
        // As high for a longer title in smaller text.
        let high = text("", WORDS).unseen();
        Some(row![high, line].align(Align::Center))
    }

    /// The notice's title by the mode. It does not shrink there, as one too
    /// wide is better on a [line of its own](Self::notice_line). It has room
    /// for the longest there has been, as one follows another: in this window,
    /// or a short one would go without the room there is for it in the next.
    fn held_title(&self) -> Option<Node> {
        let of = self.around.gone.map(|(of, _)| of);
        Some(self.notice_title()?.hold(("notice beside", of)))
    }

    /// The notice's title, or its room once it is gone.
    fn notice_title(&self) -> Option<Text> {
        Some(match &self.around.notice {
            Some(notice) => text(notice.title, WORDS)
                .color(notice.color)
                .hover(notice.help),
            None => text(self.around.gone?.1, WORDS).unseen(),
        })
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
