//! The reading in a column of the window: what it is made of, and the ways it
//! can be shown. The layout engine picks among them (`docs/layout-design.md`).

use std::borrow::Cow;
use std::rc::Rc;

use dmm_lib::measurement::{AuxValue, Elapsed, MeasuredValue, Measurement, duration_str};
use dmm_lib::text::TextKind;
use dmm_shared::tr;

use super::aux_fold::{AUX_TEXT as MODE, Pin, fold_line};
use super::aux_scroll::{BAR_ROOM, SubValuesView};
use super::readout::{RangeAtRest, Readout, ReadoutKind, mode_switch_offered};
use super::text::{aux_with_times, row_fingerprint, row_label};
use super::*;
use crate::a11y::{speak_item, speak_reading};
use crate::app::App;
use crate::layout::{
    Align as On, Draw, Item, Len, Measure, Node, Piece, Rank, Size, Slot, Text, choice, column, em,
    fit_width, flow, form, nothing, piece, pt, row, rule, scroll, sized_text, space, text,
    text_size, wrap,
};
use eframe::egui::Id;

/// The value's own size, and what stands by it as a part of that.
pub(super) const VALUE: Len = em(1.0, MIN_AUX_FONT_SIZE);
/// A row's time, smaller than its name.
const TIME: Len = em(0.8 * MODE_SIZE_RATIO, MIN_AUX_FONT_SIZE);
/// The value's size under which the text by it shrinks no more.
pub(super) const FULL_SIZE_FROM: f32 = MIN_AUX_FONT_SIZE / MODE_SIZE_RATIO;
const SMALLEST: Len = pt(FULL_SIZE_FROM);
/// The least column width for the reading on one line with its mode, range and
/// badges, which are texts: no wider for a finger.
const ONE_LINE_READING: f32 = 340.0;
/// Between the blocks of a reading on one line.
pub(super) const BLOCKS: Len = em(0.3 * MODE_SIZE_RATIO, 2.0);

/// The digits, signs and points every sub-value has room for, as the
/// reading's own value has.
const AUX_VALUE_WIDTH: usize = 7;

/// Gap between a value and its unit, as between the reading and its own.
const UNIT_GAP: f32 = 2.0;

/// Gap between two sub-value rows.
pub(super) const AUX_ROW_GAP: f32 = 2.0;

/// The colour of a sub-value's digits: the error colour for an overload, as
/// the main value has it, and for a failed comparison — and the text still
/// reads "OL" or "FAIL", so the state is never signalled by color alone.
pub(crate) fn aux_color(aux: &AuxValue, tc: &ThemeColors) -> Color32 {
    match aux.value {
        MeasuredValue::Overload | MeasuredValue::Verdict { pass: false } => tc.status_error(),
        _ => tc.reading(),
    }
}

/// What a row shows when the meter stopped sending its value: several dashes,
/// as one is easily missed at the smallest text size.
pub(crate) const DASHES: &str = "---";

/// A time beside its value's name: a moment behind an `@`, a span alone.
fn time_text(time: Elapsed) -> String {
    let duration = duration_str(time.secs());
    match time {
        Elapsed::At(_) => format!("@{duration}"),
        Elapsed::Over(_) => duration,
    }
}

/// A measurement and what it is drawn with.
pub(super) struct Reading<'a> {
    pub(super) ui: &'a Ui,
    pub(super) cx: ReadingCtx<'a>,
    pub(super) m: &'a Measurement,
    /// The sub-values that stay where they don't all have room.
    pub(super) folded: Option<&'a Folded>,
    /// The spoken reading is the whole line, not the value alone.
    pub(super) said_whole: bool,
    /// The sub-values keep in proportion to the value, whose size goes by the
    /// room for all of it.
    pub(super) in_proportion: bool,
}

/// The reading as a column draws it: full, at `size` points or the largest its
/// width allows, or with `short` on one line where the others need the height.
/// Of its sub-values it shows all or, where they are given, the `folded` ones.
pub(crate) fn reading(
    ui: &Ui,
    cx: ReadingCtx<'_>,
    m: Option<&Measurement>,
    folded: Option<&Folded>,
    size: f32,
    short: bool,
) -> Node {
    let full = shown_as(ui, cx, m, folded, Shape::Full(size));
    let mut forms = vec![form("full", full)];
    forms.extend(short.then(|| {
        let line = shown_as(ui, cx, m, folded, Shape::Line);
        // At least as wide whatever the mode's words are, or a turn of the
        // dial would change the form.
        form(
            "short",
            column(vec![space(ONE_LINE_READING, 0.0).into(), line.into()]),
        )
    }));
    let node = choice("reading", forms).rank(Rank::Reading);
    match m {
        Some(m) => node.epoch(epoch(&cx, m)),
        None => node,
    }
}

/// What the room held in a reading belongs to: it starts over with another
/// meter or mode, and as there come to be no, one or several sub-values.
pub(super) fn epoch<'a>(cx: &ReadingCtx<'a>, m: &'a Measurement) -> impl std::hash::Hash + 'a {
    let aux = m.aux_values.len().min(2);
    (cx.meter, &m.mode, aux)
}

/// The two shapes of a reading in a column.
#[derive(Clone, Copy)]
enum Shape {
    /// The value this large, with the rest beside or under it.
    Full(f32),
    /// All but the sub-values on one line.
    Line,
}

impl Shape {
    fn size(self) -> Len {
        pt(match self {
            Self::Full(size) => size,
            Self::Line => COMPACT_READING_FONT_SIZE,
        })
    }
}

fn shown_as(
    ui: &Ui,
    cx: ReadingCtx<'_>,
    m: Option<&Measurement>,
    folded: Option<&Folded>,
    shape: Shape,
) -> Node {
    let Some(m) = m else {
        return no_reading(ui, &cx, shape);
    };
    let reading = Reading {
        ui,
        cx,
        m,
        folded,
        said_whole: matches!(shape, Shape::Line) && !cx.choices.any_offered(),
        in_proportion: false,
    };
    let shown = match shape {
        Shape::Full(_) => reading.full(),
        Shape::Line => reading.short(),
    };
    sized_text(shape.size(), shown)
}

impl Reading<'_> {
    fn weak(&self) -> Color32 {
        self.ui.visuals().weak_text_color()
    }
    fn line_gap(&self) -> Len {
        pt(self.ui.spacing().item_spacing.y)
    }

    /// The mode line beside the value where the width has room for it, else
    /// under it.
    fn full(&self) -> Node {
        let beside = column(vec![
            self.line(MODE, RangeAtRest::Label).into(),
            self.sub_values().into(),
        ])
        .gap(self.line_gap());
        let under = column(vec![
            self.value().into(),
            self.mode_under().into(),
            self.sub_values().into(),
        ])
        .gap(self.line_gap());
        // A column dragged narrow shrinks the value rather than cut its unit.
        let under = fit_width(pt(MIN_AUX_FONT_SIZE), em(1.0, 0.0), under).fitting(self.value());
        choice(
            "reading line",
            vec![form("beside", beside), form("under", under)],
        )
        .rank(Rank::ReadingLine)
    }

    fn short(&self) -> Node {
        let small = text_size(self.ui, &TextStyle::Small);
        let aux = match self.m.aux_values.as_slice() {
            [aux] if matches!(aux.value, MeasuredValue::Absent) => nothing(),
            [aux] => self.summary(aux),
            // In the smallest text, whatever the value's size.
            _ => sized_text(SMALLEST, self.sub_values()),
        };
        column(vec![
            self.line(small, RangeAtRest::Nothing).into(),
            aux.into(),
        ])
        .gap(self.line_gap())
    }

    /// The digits and the unit, led by the reading's own name where it has
    /// one ("DC" beside an "AC" row), which reads as a sub-value's.
    fn digits(&self) -> Node {
        let ReadingCtx {
            l10n, tc, state, ..
        } = self.cx;
        let digits = text(format_value_display(self.m), VALUE)
            .mono()
            .silent()
            .color(value_color(self.m, tc, state));
        let unit = text(&*self.m.unit, VALUE)
            .mono()
            .silent()
            .color(tc.reading());
        let value = row(vec![
            Node::from(digits).hold("digits").into(),
            Node::from(unit).hold("unit").into(),
        ])
        .gap(pt(UNIT_GAP));
        // Not over blank digits: they have no DC to name.
        match self.m.main_label.filter(|_| self.m.has_main_reading()) {
            Some(label) => row(vec![
                text(l10n.main_label(label), MODE)
                    .color(self.weak())
                    .silent()
                    .into(),
                value.into(),
            ])
            .gap(em(0.5 * MODE_SIZE_RATIO, 4.0))
            .align(On::Center),
            None => value,
        }
    }

    /// The digits, said by a screen reader with all that goes with them.
    pub(super) fn value(&self) -> Node {
        self.spoken(self.digits())
    }

    fn spoken(&self, what: Node) -> Node {
        let around = Spoken {
            said: Some(self.cx.aux.said(self.m).clone()),
            no_reading: String::new(),
            help: String::new(),
        };
        what.within(Rc::new(around), Size::default()).id("value")
    }

    /// The value and the mode line beside each other. With nothing to pick on
    /// the line, all of it is the spoken reading.
    pub(super) fn line(&self, size: Len, range: RangeAtRest) -> Node {
        let value = if self.said_whole {
            self.digits()
        } else {
            self.value()
        };
        let line = row(vec![
            value.into(),
            rule(0.0).beside(VALUE).into(),
            self.mode_beside(size, range).into(),
        ])
        .gap(BLOCKS)
        .align(On::Center);
        if self.said_whole {
            self.spoken(line)
        } else {
            line
        }
    }

    /// The mode line beside something. It keeps the room its badges took once
    /// they are gone, where the value's size or the place of the sub-values
    /// would change each time.
    pub(super) fn mode_beside(&self, size: Len, range: RangeAtRest) -> Node {
        let parts = self.mode_parts(size, range).into_iter().map(Into::into);
        let line = row(parts.collect()).gap(BLOCKS).align(On::Center);
        if self.in_proportion || !self.m.aux_values.is_empty() {
            line.hold("mode beside")
        } else {
            line
        }
    }

    /// A text of the mode line: with nothing to pick on it, the spoken reading
    /// can be all of the line and says it.
    fn on_line(&self, text: Text) -> Text {
        if self.said_whole { text.silent() } else { text }
    }

    /// The mode line under the value: smaller where it would not hold on one
    /// row, and on more rows once its text is the smallest.
    fn mode_under(&self) -> Node {
        let parts = self.mode_parts(MODE, RangeAtRest::Label);
        let gap = em(0.5 * MODE_SIZE_RATIO, 2.0);
        let one = row(parts.iter().cloned().map(Into::into).collect())
            .gap(gap)
            .align(On::Center);
        let folded = wrap(parts).gap(gap);
        let (one, folded) = if self.m.aux_values.is_empty() {
            (one, folded)
        } else {
            // A badge going would move the sub-values under it.
            (one.hold("mode row"), folded.hold("mode rows"))
        };
        choice(
            "mode line",
            vec![
                form("one row", fit_width(SMALLEST, em(1.0, 0.0), one)),
                form("folded", sized_text(SMALLEST, folded)),
            ],
        )
        .rank(Rank::ModeLine)
    }

    /// The mode, the range and the badges after them.
    pub(super) fn mode_parts(&self, size: Len, range: RangeAtRest) -> Vec<Node> {
        let ReadingCtx {
            l10n,
            tc,
            state,
            choices,
            ..
        } = self.cx;
        let m = self.m;
        let readout = |kind, name: &str, label: Cow<'_, str>, offered| {
            let node: Node = if offered {
                piece(Readout::new(kind, label, size))
            } else {
                self.on_line(text(label, size).color(self.weak())).into()
            };
            node.hold(name)
        };
        let mode = l10n.label(TextKind::Mode, &m.mode);
        let mut parts = vec![readout(
            ReadoutKind::Mode,
            "mode",
            mode,
            choices.mode_offered() && !choices.plain,
        )];
        let offered = mode_switch_offered(choices.range);
        if !m.range_label.is_empty() && (offered || range == RangeAtRest::Label) {
            let label = l10n.label(TextKind::Range, &m.range_label);
            parts.push(readout(
                ReadoutKind::Range,
                "range",
                label,
                offered && !choices.plain,
            ));
        }
        let badge =
            |label: Cow<'_, str>, color| self.on_line(text(label, size).strong().color(color));
        // The meter's own, the hazard first, then the app's.
        for flag in shown_badges(m).iter() {
            if let Some(label) = l10n.flag(flag) {
                parts.push(badge(label, badge_tone(flag, tc)).into());
            }
        }
        if state.scaled {
            parts.push(badge(tr!(l10n, "reading-badge-scaled"), tc.accent()).into());
        }
        if state.alarm_set {
            // It has its place while the reading is inside the limits, so the
            // line stays put as readings cross them.
            let color = tc.status_error();
            let above = badge(tr!(l10n, "reading-badge-above"), color);
            let below = badge(tr!(l10n, "reading-badge-below"), color);
            let shown = badge(state.limit_badge(l10n).unwrap_or_default(), color);
            let shown = Node::from(shown).room_for(Rc::new(above));
            parts.push(shown.room_for(Rc::new(below)));
        }
        parts
    }

    /// The sub-values, or only the ones that stay where there is no room for
    /// all.
    fn sub_values(&self) -> Node {
        let mut forms = vec![form("all", self.sub_values_of(self.cx.aux))];
        forms.extend(self.folded.map(|folded| {
            let shown = self.sub_values_of(&folded.shown);
            // Unfolding them is not to cost another panel its form.
            let shown = match &folded.weighed_as {
                Some(weighed) => shown.weighed_as(self.sub_values_of(weighed)),
                None => shown,
            };
            form("folded", shown)
        }));
        choice("sub-values", forms).rank(Rank::SubValues)
    }

    /// The sub-values `aux` draws, with what shows the others and picks them.
    pub(super) fn sub_values_of(&self, aux: &AuxShown) -> Node {
        self.sub_values_in(aux, None)
    }

    /// [`sub_values_of`](Self::sub_values_of), in a view of that name they
    /// scroll in if they are to.
    pub(super) fn sub_values_in(
        &self,
        aux: &AuxShown,
        scrolled: Option<crate::layout::Id>,
    ) -> Node {
        let cx = ReadingCtx { aux, ..self.cx };
        let shown = aux.of(self.m);
        let many = self.m.aux_values.len() > 1;
        let mut parts = Vec::new();
        if !shown.aux_values.is_empty() {
            let rows = |cut| self.rows(shown, &aux.unspoken, cut);
            // Text shrinks before a name is cut.
            let rows: Node = if let Some(name) = scrolled {
                scroll(name, BAR_ROOM, 1, rows(false)).scrolled_by(Rc::new(SubValuesView))
            } else if self.in_proportion {
                rows(false)
            } else {
                fit_width(SMALLEST, em(1.0, 0.0), rows(true)).fitting(rows(false))
            };
            parts.push(if aux.pin && many && aux.fold.is_none() {
                row(vec![
                    rows.grow(1.0),
                    // On the first row.
                    column(vec![piece(Pin { open: aux.choosing }).into()]).into(),
                ])
                .align(On::Fill)
                .into()
            } else {
                rows.into()
            });
        }
        if let Some(fold) = &aux.fold {
            parts.push(fold_line(self.ui, &cx, fold).into());
        }
        column(parts).gap(self.line_gap())
    }

    fn rows(&self, shown: &Measurement, unspoken: &[bool], cut: bool) -> Node {
        let rows = aux_with_times(shown).map(|(aux, time)| self.row(shown, aux, time, cut));
        let rows = flow(rows.collect())
            // The value's first place is the sign's and mostly empty.
            .gaps(&[em(0.35 * MODE_SIZE_RATIO, 0.0), pt(UNIT_GAP)], MODE)
            .line_gap(pt(AUX_ROW_GAP))
            .ends(&[false, true, false]);
        if !crate::a11y::screen_reader_on(self.ui.ctx()) {
            return rows;
        }
        let mut unspoken = unspoken.iter();
        let spoken = shown.aux_values.iter().map(|aux| {
            let own = unspoken.next() == Some(&true);
            Rc::new(SpokenRow {
                label: own.then(|| aux.label.clone()),
            }) as Piece
        });
        rows.rows_within(spoken.collect())
    }

    /// A sub-value's cells: its name with its time, its value and its unit.
    fn row(
        &self,
        shown: &Measurement,
        aux: &AuxValue,
        time: Option<Elapsed>,
        cut: bool,
    ) -> Vec<Node> {
        let ReadingCtx { l10n, tc, .. } = self.cx;
        let weak = self.weak();
        let label = &aux.label;
        let mut name = text(l10n.label(TextKind::Aux, label), MODE)
            .color(weak)
            .silent();
        if cut {
            name = name.cut(0.0);
        }
        let mut named: Vec<Item<_>> = vec![name.into()];
        if let Some(time) = time {
            // Room for the longest under ten minutes from the start, then for
            // the longest under an hour, and from there on for any.
            let longest = [599, 3599, 359_999];
            let longest = longest.into_iter().find(|most| time.secs() <= *most);
            let longest = longest.unwrap_or(time.secs());
            let longest = match time {
                Elapsed::At(_) => Elapsed::At(longest),
                Elapsed::Over(_) => Elapsed::Over(longest),
            };
            let shown_at = |time| text(time_text(time), TIME).color(weak).silent();
            let slot = Node::from(shown_at(time)).room_for(Rc::new(shown_at(longest)));
            named.push(slot.into());
        }
        let absent = matches!(aux.value, MeasuredValue::Absent);
        let (value, unit, color) = if absent {
            (DASHES.into(), "", weak)
        } else {
            (
                aux.value_str(),
                aux.unit_or(&shown.unit),
                aux_color(aux, tc),
            )
        };
        let cell = |text_: String, color| text(text_, MODE).mono().color(color).silent();
        let value = cell(format!("{value:>AUX_VALUE_WIDTH$}"), color);
        let unit = cell(unit.to_owned(), tc.reading());
        vec![
            row(named)
                .gap(em(0.3 * MODE_SIZE_RATIO, 0.0))
                .align(On::Baseline)
                // With the time it had: a value that is missing has none.
                .hold(("name", label))
                .id(("name", label)),
            Node::from(value).hold(("value", label)),
            Node::from(unit).hold(("unit", label)).id(("unit", label)),
        ]
    }

    /// A lone sub-value on a line of its own, close under the short reading.
    fn summary(&self, aux: &AuxValue) -> Node {
        let ReadingCtx { l10n, tc, .. } = self.cx;
        let part = |shown: String, color| {
            text(shown, pt(MIN_AUX_FONT_SIZE))
                .mono()
                .color(color)
                .silent()
                .into()
        };
        let name = l10n.label(TextKind::Aux, &aux.label);
        let mut parts = vec![
            part(format!("{name} "), self.weak()),
            part(aux.value_str().into_owned(), aux_color(aux, tc)),
        ];
        let unit = aux.unit_or(&self.m.unit);
        if !unit.is_empty() {
            parts.push(part(format!(" {unit}"), tc.reading()));
        }
        if let Some(time) = aux.elapsed_secs {
            parts.push(part(format!(" {time}"), self.weak()));
        }
        row(parts)
    }
}

/// What stands in for a reading: dashes at its size, and the words.
fn no_reading(ui: &Ui, cx: &ReadingCtx<'_>, shape: Shape) -> Node {
    let words = tr!(cx.l10n, "reading-none");
    let weak = ui.visuals().weak_text_color();
    let dashes = |shown: String| text(shown, VALUE).mono().color(weak).silent();
    let line = match shape {
        Shape::Full(_) => row(vec![
            dashes(crate::NO_DATA.to_owned()).into(),
            text(&*words, text_size(ui, &TextStyle::Body))
                .color(weak)
                .silent()
                .into(),
        ])
        .gap(pt(ui.spacing().item_spacing.x))
        .align(On::Center),
        Shape::Line => dashes(format!("{} {words}", crate::NO_DATA)).into(),
    };
    let around = Spoken {
        said: None,
        no_reading: words.into_owned(),
        help: String::new(),
    };
    let line = line.within(Rc::new(around), Size::default()).id("value");
    sized_text(shape.size(), line)
}

/// What a screen reader hears of the reading, over what is drawn of it.
pub(super) struct Spoken {
    pub(super) said: Option<Measurement>,
    pub(super) no_reading: String,
    /// What to do about there being none, for a screen reader to describe it
    /// with.
    pub(super) help: String,
}

impl Draw for Spoken {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let (said, state, l10n) = (self.said.as_ref(), app.reading_state(), &app.l10n);
        speak_reading(
            at.ui,
            at.rect,
            state.announce,
            live_region_fingerprint(l10n, said, state, &self.no_reading),
            live_region_context(said),
            || live_region_label(l10n, said, state, &self.no_reading),
        );
        if !self.help.is_empty() {
            let reading = crate::a11y::reading_region_id();
            at.ui
                .ctx()
                .accesskit_node_builder(reading, |node| node.set_description(&*self.help));
        }
    }
}

/// A sub-value that the spoken reading leaves out, as an item of its own over
/// its row. Its id is its name's, so that a screen reader's cursor keeps its
/// place whatever the row shows.
struct SpokenRow {
    label: Option<Cow<'static, str>>,
}

impl Draw for SpokenRow {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let (Some(label), Some(m)) = (&self.label, &app.last_measurement) else {
            return;
        };
        let Some(aux) = m.aux_values.iter().find(|aux| aux.label == *label) else {
            return;
        };
        speak_item(
            at.ui,
            Id::unique(("sub_value", label)),
            at.rect,
            app.reading_state().announce,
            row_fingerprint(&app.l10n, m, aux),
            live_region_context(Some(m)),
            || row_label(&app.l10n, m, aux),
        );
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{aux, plain};
    use super::*;
    use crate::app::test_support::{connected_to, drawn_texts, headless_frame, picks};
    use crate::display::{Around, Notice, ReadoutPick, UNDER_READING, big_reading};
    use crate::layout::{Kept, show, show_across};
    use dmm_lib::flags::StatusFlags;
    use eframe::egui::Pos2;

    /// Have `lay_out` draw in an app connected to a meter that shows `m` and
    /// offers `cx`'s lists, with what `ui` remembers of its layouts, and say
    /// what was picked.
    fn with_app(
        ui: &mut Ui,
        cx: &ReadingCtx<'_>,
        m: Option<&Measurement>,
        lay_out: impl FnOnce(&mut Ui, &mut App, &mut Kept),
    ) -> Option<ReadoutPick> {
        thread_local! {
            static APP: std::cell::RefCell<App> = connected_to("ut61eplus").into();
        }
        APP.with_borrow_mut(|app| {
            let mut picks = picks(app);
            app.last_measurement = m.cloned();
            app.offer(cx.choices);
            let announce = cx.state.announce;
            app.settings.announce_interval_secs =
                announce.every.map(|every| every.as_secs() as u32);
            app.settings.announce_only_focused = announce.focus_only;
            let id = ui.scope_id().with("layouts");
            let mut kept: Kept = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            lay_out(ui, app, &mut kept);
            ui.data_mut(|d| d.insert_temp(id, kept));
            picks().pop()
        })
    }

    /// Draw the reading in a column as wide as `ui`.
    pub(in super::super) fn draw(
        ui: &mut Ui,
        cx: &ReadingCtx<'_>,
        m: Option<&Measurement>,
        size: Option<f32>,
    ) -> Option<ReadoutPick> {
        with_app(ui, cx, m, |ui, app, kept| {
            let shape = size.map_or(Shape::Line, Shape::Full);
            let mut node = shown_as(ui, *cx, m, None, shape);
            if let Some(m) = m {
                node = node.epoch(epoch(cx, m));
            }
            show_across(app, ui, &node, kept);
        })
    }

    /// Draw the big meter, a text under its reading, in all of `ui`.
    pub(in super::super) fn draw_big(
        ui: &mut Ui,
        cx: &ReadingCtx<'_>,
        m: Option<&Measurement>,
        notice: Option<Notice<'_>>,
    ) -> Option<ReadoutPick> {
        with_app(ui, cx, m, |ui, app, kept| {
            let around = Around {
                notice,
                gone: None,
                below: vec![text("below", UNDER_READING).into()],
                corner: None,
                warnings: None,
            };
            let node = big_reading(ui, *cx, m, None, &around);
            show(app, ui, ui.max_rect(), &node, kept);
        })
    }

    /// The texts of `m` on one line, each with its colour.
    fn short(cx: &ReadingCtx<'_>, m: &Measurement) -> Vec<(String, Color32)> {
        let ctx = crate::app::styled_context();
        let out = headless_frame(&ctx, None, None, vec![], |ui| {
            draw(ui, cx, Some(m), None);
        });
        let colored = drawn_texts(&out).into_iter().map(|t| {
            let color = t.galley.job.sections[0].format.color;
            (t.galley.text().trim().to_owned(), color)
        });
        colored.collect()
    }

    /// The line of a lone sub-value is coloured as its row is: the value and
    /// unit in the reading colour (an overload in the error colour),
    /// everything else weak.
    #[test]
    fn a_lone_sub_value_s_line_is_coloured_as_its_row_is() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let weak = crate::app::styled_context()
            .style_of(eframe::egui::Theme::Dark)
            .visuals
            .weak_text_color();
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(5.0), "V", StatusFlags::default());
        let mut over = aux("Max", "0", "");
        over.value = MeasuredValue::Overload;
        over.elapsed_secs = Some(Elapsed::At(12));
        let mut average = aux("Average", "4.99", "");
        average.elapsed_secs = Some(Elapsed::Over(125));
        for (lone, value, time) in [
            (over, ("OL", tc.status_error()), "@12s"),
            (average, ("4.99", tc.reading()), "(2m 5s)"),
            (aux("Frequency", "50.01", "Hz"), ("50.01", tc.reading()), ""),
        ] {
            let name = lone.label.clone().into_owned();
            let unit = lone.unit_or("V").to_owned();
            m.aux_values = vec![lone];
            let drawn = short(&plain(&tc, Default::default()), &m);
            let at = drawn.iter().position(|(text, _)| *text == name);
            let mut want = vec![(&*name, weak), value, (&*unit, tc.reading()), (time, weak)];
            want.retain(|(text, _)| !text.is_empty());
            let line = drawn[at.unwrap()..].iter();
            let line: Vec<(&str, Color32)> = line.map(|(t, c)| (&**t, *c)).collect();
            assert_eq!(line, want);
        }
    }

    /// An overload is in the error colour and so is a value past a limit; the
    /// unit is in the reading colour whatever the alarm says.
    #[test]
    fn the_short_reading_is_coloured_as_the_large_ones_are() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        for (value, alarm, want) in [
            (MeasuredValue::Normal(5.0), None, tc.reading()),
            (MeasuredValue::Overload, None, tc.status_error()),
            (
                MeasuredValue::Normal(5.0),
                Some(Zone::Above),
                tc.status_error(),
            ),
        ] {
            let m = Measurement::test_fixture(value, "V", StatusFlags::default());
            let cx = ReadingCtx {
                state: ReadingState {
                    alarm_set: alarm.is_some(),
                    alarm,
                    ..ReadingState::PLAIN
                },
                ..plain(&tc, Default::default())
            };
            let drawn = short(&cx, &m);
            let digits = format_value_display(&m).trim().to_owned();
            assert_eq!(drawn[0], (digits, want));
            assert_eq!(drawn[1], ("V".to_owned(), tc.reading()));
        }
    }

    /// A window made narrow and wide again: each form is laid out as in one
    /// that opened with it.
    #[test]
    fn neither_form_takes_room_for_the_other() {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(5.0),
            "V",
            StatusFlags {
                auto_range: true,
                ..Default::default()
            },
        );
        m.aux_values = vec![aux("AC", "1.234", "")];
        let cx = plain(&tc, Default::default());
        let ctx = crate::app::styled_context();
        let texts = |ctx: &eframe::egui::Context, size| -> Vec<(String, Pos2)> {
            let out = headless_frame(ctx, None, None, vec![], |ui| {
                draw(ui, &cx, Some(&m), size);
            });
            let texts = drawn_texts(&out).into_iter();
            texts.map(|t| (t.galley.text().to_owned(), t.pos)).collect()
        };
        for size in [Some(36.0), None, Some(36.0), Some(72.0), None] {
            let alone = texts(&crate::app::styled_context(), size);
            assert_eq!(texts(&ctx, size), alone, "{size:?}");
        }
    }

    fn timed(label: &'static str, digits: &str, unit: &'static str, at: Elapsed) -> AuxValue {
        AuxValue {
            elapsed_secs: Some(at),
            ..aux(label, digits, unit)
        }
    }

    fn reading_with(aux_values: Vec<AuxValue>) -> Measurement {
        let value = MeasuredValue::Normal(5.0);
        let mut m = Measurement::test_fixture(value, "V", StatusFlags::default());
        m.aux_values = aux_values;
        m
    }

    /// A MIN/MAX session `secs` long.
    fn min_max(secs: u32) -> Measurement {
        reading_with(vec![
            timed("Max", "3.6107", "", Elapsed::At(secs)),
            timed("Average", "3.1900", "", Elapsed::Over(secs)),
            timed("Min", "2.7893", "", Elapsed::At(secs)),
        ])
    }

    fn power() -> Measurement {
        reading_with(vec![
            aux("Voltage", "229.53", "V"),
            aux("Current", "142.71", "mA"),
            timed("Energy", "23.665", "Wh", Elapsed::Over(2412)),
            aux("PF", "0.412", ""),
            aux("Frequency", "50.1", "Hz"),
        ])
    }

    /// Where each text is that a reading of `m` draws `width` wide on `ctx`.
    fn places(ctx: &eframe::egui::Context, m: &Measurement, width: f32) -> Vec<(String, Pos2)> {
        let tc = crate::settings::Settings::default().theme_colors(true);
        let screen = eframe::egui::vec2(width, 600.0);
        let screen = eframe::egui::Rect::from_min_size(Pos2::ZERO, screen);
        let out = headless_frame(ctx, Some(screen), None, vec![], |ui| {
            draw(ui, &plain(&tc, Default::default()), Some(m), Some(36.0));
        });
        let texts = drawn_texts(&out).into_iter();
        texts.map(|t| (t.galley.text().to_owned(), t.pos)).collect()
    }

    /// The texts of `before` that are elsewhere in `after`, one that says
    /// something else now aside.
    fn moved(before: &[(String, Pos2)], after: &[(String, Pos2)]) -> Vec<String> {
        assert_eq!(before.len(), after.len());
        let both = before.iter().zip(after);
        let moved = both.filter(|(b, a)| b.0 == a.0 && b.1 != a.1);
        moved.map(|(b, _)| b.0.clone()).collect()
    }

    /// Digits, a sign and an overload have their room from the start.
    #[test]
    fn a_change_of_digits_moves_nothing() {
        for width in [240.0, 446.0, 900.0] {
            let ctx = crate::app::styled_context();
            let before = places(&ctx, &power(), width);
            let mut m = power();
            m.aux_values[0].display_raw = Some("-1.5".into());
            m.aux_values[1].value = MeasuredValue::Overload;
            m.aux_values[3].display_raw = Some("-0.041".into());
            let after = places(&ctx, &m, width);
            assert_eq!(moved(&before, &after), [""; 0], "{width} wide");
        }
    }

    /// A time past its first minute moves nothing. At ten minutes and at the
    /// first hour it takes more room, once each, and a session started again
    /// keeps that.
    #[test]
    fn a_time_growing_moves_its_row_twice_at_most() {
        for width in [240.0, 446.0, 900.0] {
            let ctx = crate::app::styled_context();
            let mut last = places(&ctx, &min_max(0), width);
            for secs in [59, 60, 599, 600, 610, 3599, 3600, 35_999, 359_999, 5] {
                let now = places(&ctx, &min_max(secs), width);
                if ![600, 3600].contains(&secs) {
                    let moved = moved(&last, &now);
                    assert_eq!(moved, [""; 0], "{secs} s, {width} wide");
                }
                last = now;
            }
        }
    }

    #[test]
    fn other_sub_values_keep_none_of_the_last_ones_room() {
        let ctx = crate::app::styled_context();
        for width in [240.0, 446.0, 900.0] {
            let alone = places(&crate::app::styled_context(), &min_max(17), width);
            places(&ctx, &power(), width);
            assert_eq!(places(&ctx, &min_max(17), width), alone, "{width} wide");
        }
    }

    /// The sub-values of a big meter are where they leave the value the
    /// largest: beside it in a wide, short window, all of it centred, and
    /// under it in a narrow or a tall one.
    #[test]
    fn the_shape_of_the_window_places_the_sub_values() {
        let m = min_max(17);
        let tc = crate::settings::Settings::default().theme_colors(true);
        for (w, h, beside) in [
            (1998.0, 275.0, true),
            (1200.0, 200.0, true),
            (420.0, 300.0, false),
            (900.0, 640.0, false),
            (1998.0, 1400.0, false),
        ] {
            let ctx = crate::app::styled_context();
            let screen = eframe::egui::Rect::from_min_size(Pos2::ZERO, eframe::egui::vec2(w, h));
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let cx = plain(&tc, Default::default());
                draw_big(ui, &cx, Some(&m), None);
            });
            let texts = drawn_texts(&out);
            let at = |shown: &str| {
                let text = texts.iter().find(|t| t.galley.text().trim() == shown);
                text.unwrap().visual_bounding_rect()
            };
            let value = format_value_display(&m).trim().to_owned();
            let (value, max, min, mode) = (at(&value), at("Max"), at("Min"), at(&m.mode));
            let case = format!("{w} by {h}: {value:?}, {max:?} to {min:?}, {mode:?}");
            assert_eq!(value.right() < max.left(), beside, "{case}");
            assert_eq!(value.bottom() < max.top(), !beside, "{case}");
            if beside {
                assert!(max.right() < mode.left(), "{case}");
                let rows = max.union(min).center().y;
                for other in [value.center().y, mode.center().y] {
                    // The ink of digits and of words is not as high in a line.
                    assert!((rows - other).abs() < 0.12 * value.height(), "{case}");
                }
            }
        }
    }
}
