//! The reading in a column of the window: what it is made of, and the ways it
//! can be shown. The layout engine picks among them (`docs/layout-design.md`).

use std::borrow::Cow;
use std::rc::Rc;

use dmm_lib::measurement::{AuxValue, Elapsed, MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use dmm_shared::tr;

use super::aux_columns::{DASHES, time_text};
use super::aux_fold::{AUX_TEXT as MODE, Pin, fold_line};
use super::aux_grid::{AUX_ROW_GAP, AUX_VALUE_WIDTH, UNIT_GAP, aux_color};
use super::readout::{RangeAtRest, Readout, ReadoutKind, mode_switch_offered};
use super::text::{aux_with_times, row_fingerprint, row_label};
use super::*;
use crate::a11y::{speak_item, speak_reading};
use crate::app::{App, Sizing};
use crate::layout::{
    Align as On, Draw, Item, Len, Measure, Node, Piece, Rank, Size, Slot, Text, choice, column, em,
    fit_width, flow, form, nothing, piece, pt, row, rule, sized_text, space, text, text_size, wrap,
};

/// The value's own size, and what stands by it as a part of that.
const VALUE: Len = em(1.0, MIN_AUX_FONT_SIZE);
/// A row's time, smaller than its name.
const TIME: Len = em(0.8 * MODE_SIZE_RATIO, MIN_AUX_FONT_SIZE);
/// The value's size under which the text by it shrinks no more.
const SMALLEST: Len = pt(MIN_AUX_FONT_SIZE / MODE_SIZE_RATIO);
/// The least column width, at the Compact density, for the reading on one line
/// with its mode, range and badges.
const ONE_LINE_READING: f32 = 340.0;
/// Between the blocks of a reading on one line.
const BLOCKS: Len = em(0.3 * MODE_SIZE_RATIO, 2.0);

/// A measurement and what it is drawn with.
struct Reading<'a> {
    ui: &'a Ui,
    cx: ReadingCtx<'a>,
    m: &'a Measurement,
    /// The sub-values that stay where they don't all have room.
    folded: Option<&'a Folded>,
    /// The spoken reading is the whole line, not the value alone.
    said_whole: bool,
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
    let mut forms = vec![form("full", shown_as(ui, cx, m, folded, Some(size)))];
    forms.extend(short.then(|| {
        let line = shown_as(ui, cx, m, folded, None);
        // Not by the mode's own words: the dial would change the form.
        let wide = ONE_LINE_READING * Sizing::of(ui.ctx()).scale();
        form("short", column(vec![space(wide, 0.0).into(), line.into()]))
    }));
    let node = choice("reading", forms).rank(Rank::Reading);
    match m {
        Some(m) => node.epoch(epoch(&cx, m)),
        None => node,
    }
}

/// What the room held in a reading belongs to. A Scale's unit is not one of
/// the meter's, whose longest is kept for.
fn epoch<'a>(cx: &ReadingCtx<'a>, m: &'a Measurement) -> impl std::hash::Hash + 'a {
    let aux = m.aux_values.len().min(2);
    (cx.meter, &m.mode, cx.state.scaled, aux)
}

/// The reading full, at `size` points, or without one on a line.
fn shown_as(
    ui: &Ui,
    cx: ReadingCtx<'_>,
    m: Option<&Measurement>,
    folded: Option<&Folded>,
    size: Option<f32>,
) -> Node {
    let Some(m) = m else {
        return no_reading(ui, &cx, size);
    };
    let reading = Reading {
        ui,
        cx,
        m,
        folded,
        said_whole: size.is_none() && !cx.choices.any_offered(),
    };
    match size {
        Some(size) => sized_text(pt(size), reading.full()),
        None => sized_text(pt(COMPACT_READING_FONT_SIZE), reading.short()),
    }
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
    fn value(&self) -> Node {
        self.spoken(self.digits())
    }

    fn spoken(&self, what: Node) -> Node {
        let around = Spoken {
            said: Some(self.cx.aux.said(self.m).clone()),
            no_reading: String::new(),
        };
        what.within(Rc::new(around), Size::default()).id("value")
    }

    /// The value and the mode line beside each other. With nothing to pick on
    /// the line, all of it is the spoken reading.
    fn line(&self, size: Len, range: RangeAtRest) -> Node {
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

    /// The mode line beside the value. It keeps the room its badges took once
    /// they are gone, where the sub-values under it would move each time.
    fn mode_beside(&self, size: Len, range: RangeAtRest) -> Node {
        let parts = self.mode_parts(size, range).into_iter().map(Into::into);
        let line = row(parts.collect()).gap(BLOCKS).align(On::Center);
        if self.m.aux_values.is_empty() {
            line
        } else {
            line.hold("mode beside")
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
        let parts = || self.mode_parts(MODE, RangeAtRest::Label);
        let gap = em(0.5 * MODE_SIZE_RATIO, 2.0);
        let one = row(parts().into_iter().map(Into::into).collect())
            .gap(gap)
            .align(On::Center);
        let folded = wrap(parts()).gap(gap);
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
    fn mode_parts(&self, size: Len, range: RangeAtRest) -> Vec<Node> {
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
    fn sub_values_of(&self, aux: &AuxShown) -> Node {
        let cx = ReadingCtx { aux, ..self.cx };
        let shown = aux.of(self.m);
        let many = self.m.aux_values.len() > 1;
        let mut parts = Vec::new();
        if !shown.aux_values.is_empty() {
            let rows = |cut| self.rows(shown, &aux.unspoken, cut);
            // Text shrinks before a name is cut.
            let rows = fit_width(SMALLEST, em(1.0, 0.0), rows(true)).fitting(rows(false));
            parts.push(match aux.pin {
                Some(inset) if many && aux.fold.is_none() => row(vec![
                    rows.grow(1.0),
                    piece(Pin::bare(inset, aux.choosing)).into(),
                ])
                // On the first row.
                .align(On::Start)
                .into(),
                _ => rows.into(),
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
            // Minutes from the start, so that the first one moves nothing.
            let minutes = match time {
                Elapsed::At(_) => Elapsed::At(599),
                Elapsed::Over(_) => Elapsed::Over(599),
            };
            let shown_at = |time| text(time_text(time), TIME).color(weak).silent();
            let slot = Node::from(shown_at(time)).room_for(Rc::new(shown_at(minutes)));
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
fn no_reading(ui: &Ui, cx: &ReadingCtx<'_>, size: Option<f32>) -> Node {
    let words = tr!(cx.l10n, "reading-none");
    let weak = ui.visuals().weak_text_color();
    let dashes = |shown: String| text(shown, VALUE).mono().color(weak).silent();
    let line = match size {
        Some(_) => row(vec![
            dashes(crate::NO_DATA.to_owned()).into(),
            text(&*words, text_size(ui, &TextStyle::Body))
                .color(weak)
                .silent()
                .into(),
        ])
        .gap(pt(ui.spacing().item_spacing.x))
        .align(On::Center),
        None => dashes(format!("{} {words}", crate::NO_DATA)).into(),
    };
    let around = Spoken {
        said: None,
        no_reading: words.into_owned(),
    };
    let line = line.within(Rc::new(around), Size::default()).id("value");
    sized_text(pt(size.unwrap_or(COMPACT_READING_FONT_SIZE)), line)
}

/// What a screen reader hears of the reading, over what is drawn of it.
struct Spoken {
    said: Option<Measurement>,
    no_reading: String,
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
    use crate::app::test_support::{connected_to, drawn_texts, headless_frame};
    use crate::layout::{Kept, show_across};
    use dmm_lib::flags::StatusFlags;

    /// Draw the reading in a column as wide as `ui`, which remembers its
    /// layouts, with `cx`'s lists offered by the app.
    pub(in super::super) fn draw(
        ui: &mut Ui,
        cx: &ReadingCtx<'_>,
        m: Option<&Measurement>,
        size: Option<f32>,
    ) {
        thread_local! {
            static APP: std::cell::RefCell<App> = connected_to("ut61eplus").into();
        }
        APP.with_borrow_mut(|app| {
            app.last_measurement = m.cloned();
            app.offer(cx.choices);
            let id = ui.scope_id().with("column");
            let mut kept: Kept = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let mut node = shown_as(ui, *cx, m, None, size);
            if let Some(m) = m {
                node = node.epoch(epoch(cx, m));
            }
            show_across(app, ui, &node, &mut kept);
            ui.data_mut(|d| d.insert_temp(id, kept));
        });
    }

    /// The texts of `m` on one line, each with its colour.
    fn short(cx: &ReadingCtx<'_>, m: &Measurement) -> Vec<(String, Color32)> {
        let ctx = crate::app::styled_context();
        let out = headless_frame(&ctx, None, None, vec![], |ui| draw(ui, cx, Some(m), None));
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
            let out = headless_frame(ctx, None, None, vec![], |ui| draw(ui, &cx, Some(&m), size));
            let texts = drawn_texts(&out).into_iter();
            texts.map(|t| (t.galley.text().to_owned(), t.pos)).collect()
        };
        for size in [Some(36.0), None, Some(36.0), Some(72.0), None] {
            let alone = texts(&crate::app::styled_context(), size);
            assert_eq!(texts(&ctx, size), alone, "{size:?}");
        }
    }
}
