//! Which of several sub-values stay in view when the rest are folded, and are
//! said with the reading: the user's choice per meter and mode, or the first
//! ones the meter sends, and the list the pin opens to choose them.
//!
//! The choice is the settings' (`settings/meters.rs`), looked up by the
//! model whose readings are on screen. How the values left are drawn, with
//! the line that shows the others, is `display/aux_fold.rs`.

use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
use dmm_lib::text::TextKind;
use dmm_lib::transform::RAW_LABEL;
use dmm_shared::tr;
use eframe::egui::{self, Key, Modifiers, Popup, Response, Role, Ui, vec2};

use super::{App, BigMeterMode, Sizing};
use crate::a11y::ResponseA11yExt;
use crate::display::{self, AuxFold, AuxShown};
use crate::listbox::{self, TICK, TickList, ValueRow, navigate_choice_entries};
use crate::settings::Meters;

/// A meter that sends no more than this many keeps them all in view until
/// the user chooses.
const FEW: usize = 5;
/// Of more, how many stay when they don't all fit.
const FIRST: usize = 4;

/// What the folding keeps from one frame to the next, and for the session.
#[derive(Default)]
pub(super) struct Pins {
    /// The choices made for readings of no known meter, those of an imported
    /// CSV or JSON, the graph's lines among them: under an empty id, and
    /// never saved.
    session: Meters,
    /// The meters and modes whose folded values are shown for now.
    unfolded: Vec<(Option<&'static str>, String)>,
    /// Whether all the values were shown when last drawn.
    all_shown: bool,
    list: Option<OpenList>,
}

impl Pins {
    /// The choices kept for `meter`, in the settings' `saved` ones or the
    /// session's, and the id they are kept under.
    pub(super) fn choices<'a>(
        &'a self,
        saved: &'a Meters,
        meter: Option<&'static str>,
    ) -> (&'a Meters, &'static str) {
        match meter {
            Some(id) => (saved, id),
            None => (&self.session, ""),
        }
    }
}

/// The open list of values to pin.
struct OpenList {
    list: TickList,
    /// The mode it was opened in: it closes with it.
    mode: String,
}

/// Which sub-values stay when the rest are folded, in the reading's order.
struct Choice {
    pinned: Vec<bool>,
    /// The user's, rather than automatic.
    own: bool,
}

/// A reading with some of its sub-values folded.
struct Folded {
    /// The reading with the others.
    rest: Measurement,
    fold: AuxFold,
}

/// Which of `labels` stay until the user chooses: all of a few, else the
/// first ones. A Scale's `Raw`, which the app adds, is not one the meter
/// sends.
fn automatic(labels: &[&str]) -> Vec<bool> {
    let sent = labels.iter().filter(|label| **label != RAW_LABEL).count();
    (0..labels.len())
        .map(|i| sent <= FEW || i < FIRST)
        .collect()
}

fn labels(m: &Measurement) -> Vec<&str> {
    m.aux_values.iter().map(|aux| &*aux.label).collect()
}

fn list_id() -> egui::Id {
    egui::Id::unique("pin_list")
}

impl App {
    /// The choices kept for the meter on screen, and what it is kept under.
    fn meter_choices(&self) -> (&Meters, &'static str) {
        self.pins
            .choices(&self.settings.meters, self.capture.meter_id)
    }

    pub(super) fn meter_choices_mut(&mut self) -> (&mut Meters, &'static str) {
        match self.capture.meter_id {
            Some(id) => (&mut self.settings.meters, id),
            None => (&mut self.pins.session, ""),
        }
    }

    fn pin_choice(&self, m: &Measurement) -> Choice {
        let labels = labels(m);
        let (meters, id) = self.meter_choices();
        let chosen = meters.pins(id, &m.mode, &labels);
        let pinned = chosen.iter().zip(automatic(&labels));
        Choice {
            pinned: pinned
                .map(|(chosen, auto)| chosen.unwrap_or(auto))
                .collect(),
            own: chosen.iter().any(Option::is_some),
        }
    }

    /// Which of `m`'s sub-values stay, `None` for all of them. `all_fit` is
    /// whether they all have room, which counts until the user chooses.
    fn staying(&self, m: &Measurement, all_fit: bool) -> Option<Vec<bool>> {
        if m.aux_values.len() < 2 {
            return None;
        }
        let Choice { pinned, own } = self.pin_choice(m);
        let all = if own {
            // Something has to be on screen.
            !m.has_main_reading() && !pinned.contains(&true)
        } else {
            all_fit
        };
        (!all && pinned.contains(&false)).then_some(pinned)
    }

    /// `m` as a screen reader says it, and which of its sub-values are said
    /// for being pinned; `None` when all are. The ones that stay where they
    /// don't all fit, so that the speech never depends on the window.
    ///
    /// Of the others, one the user has to know of is said too, with nothing
    /// that changes while it lasts: only its start and its end are news.
    fn spoken(&self, m: &Measurement) -> Option<(Measurement, Vec<bool>)> {
        let pinned = self.staying(m, false)?;
        let mut said = m.clone();
        let mut stays = pinned.iter();
        said.aux_values.retain_mut(|aux| {
            let stays = stays.next() == Some(&true);
            if !stays {
                aux.elapsed_secs = None;
            }
            stays || display::warns(&aux.value)
        });
        Some((said, pinned))
    }

    /// `m` with the sub-values that stay, and what is said of the others;
    /// `None` when none is folded.
    fn folded(&self, m: &Measurement, all_fit: bool) -> Option<Folded> {
        let pinned = self.staying(m, all_fit)?;
        let mut rest = m.clone();
        let mut stays = pinned.iter();
        rest.aux_values.retain(|_| stays.next() == Some(&true));
        let folded = || m.aux_values.iter().zip(&pinned).filter(|(_, on)| !**on);
        Some(Folded {
            rest,
            fold: AuxFold {
                count: folded().count(),
                unfolded: self.is_unfolded(m),
                warnings: folded()
                    .filter(|(aux, _)| display::warns(&aux.value))
                    .map(|(aux, _)| (aux.label.clone(), aux.value_str().into_owned()))
                    .collect(),
            },
        })
    }

    fn is_unfolded(&self, m: &Measurement) -> bool {
        let meter = self.capture.meter_id;
        let mut unfolded = self.pins.unfolded.iter();
        unfolded.any(|(id, mode)| *id == meter && **mode == *m.mode)
    }

    /// Show the folded sub-values of this meter's mode, or fold them again:
    /// for the session, whatever happens to the window.
    pub(super) fn unfold(&mut self, show: bool) {
        let Some(m) = &self.last_measurement else {
            return;
        };
        let (meter, mode) = (self.capture.meter_id, m.mode.to_string());
        self.pins
            .unfolded
            .retain(|(id, kept)| (*id, kept) != (meter, &mode));
        if show {
            self.pins.unfolded.push((meter, mode));
        }
    }

    /// What a reading layout draws of the sub-values on screen, where they
    /// `all_fit` or don't. The minimal mode shows as little as it can: what is
    /// pinned, whatever was unfolded elsewhere, and none of the controls.
    pub(super) fn aux_shown_where(&self, all_fit: bool) -> AuxShown {
        let m = self.last_measurement.as_ref();
        let folded = m.and_then(|m| self.folded(m, all_fit));
        let mut shown = AuxShown::default();
        if self.big_meter_mode == BigMeterMode::Minimal {
            shown.rows = folded.map(|folded| folded.rest);
        } else {
            shown.choosing = self.pins.list.is_some();
            shown.pin = true;
            if let Some(Folded { rest, fold }) = folded {
                shown.rows = (!fold.unfolded).then_some(rest);
                shown.fold = Some(fold);
            }
        }
        if let Some((said, pinned)) = m.and_then(|m| self.spoken(m)) {
            shown.spoken = Some(said);
            // Folded, only the pinned ones are drawn.
            if shown.rows.is_none() {
                shown.unspoken = pinned.iter().map(|pinned| !pinned).collect();
            }
        }
        shown
    }

    /// The sub-values that stay in a column without room for all of them;
    /// `None` where that changes nothing: there are few, or the user has
    /// chosen.
    pub(super) fn aux_folded(&self) -> Option<display::Folded> {
        let m = self.last_measurement.as_ref()?;
        if self.folded(m, true).is_some() {
            return None;
        }
        let Folded { rest, fold } = self.folded(m, false)?;
        let shown = self.aux_shown_where(false);
        let weighed_as = fold.unfolded.then(|| AuxShown {
            rows: Some(rest),
            fold: Some(AuxFold {
                unfolded: false,
                ..fold
            }),
            ..shown.clone()
        });
        Some(display::Folded { shown, weighed_as })
    }

    /// Whether the layout was found to show `all` the sub-values.
    pub(super) fn set_all_shown(&mut self, all: bool) {
        self.pins.all_shown = all;
    }

    /// The folded values the user has to know of, for the minimal mode's
    /// corner; `None` where none is ever folded.
    pub(super) fn corner_warnings(&self) -> Option<display::CornerWarnings> {
        let m = self.last_measurement.as_ref()?;
        let Folded { fold, .. } = self.folded(m, false)?;
        Some(display::CornerWarnings {
            folded: fold.count,
            warnings: fold.warnings,
        })
    }

    /// Open the list of values to pin under the pin, or close it.
    pub(super) fn toggle_pin_list(&mut self, ctx: &egui::Context) {
        if self.pins.list.is_some() {
            Popup::close_id(ctx, list_id());
            return;
        }
        let (Some(m), Some(pin)) = (&self.last_measurement, ctx.read_response(display::pin_id()))
        else {
            return;
        };
        let names: Vec<_> = m
            .aux_values
            .iter()
            .map(|aux| self.l10n.label(TextKind::Aux, &aux.label))
            .collect();
        let size = vec2(
            listbox::values_width(ctx, names.iter().map(|name| &**name)),
            self.pin_list_height(ctx, m.aux_values.len()),
        );
        // From the pin's left end on the line with its words, back from its
        // right end at the values' edge.
        let folded = self.folded(m, self.pins.all_shown);
        self.pins.list = Some(OpenList {
            list: TickList::open(ctx, list_id(), pin.rect, folded.is_none(), size),
            mode: m.mode.to_string(),
        });
    }

    /// The height of the list with `rows` values, its two buttons included.
    fn pin_list_height(&self, ctx: &egui::Context, rows: usize) -> f32 {
        let buttons = Sizing::of(ctx).control + ctx.global_style().spacing.item_spacing.y;
        buttons + rows as f32 * listbox::row_height(ctx)
    }

    /// Draw the open list of values to pin: who chooses, then a row for each
    /// value on offer. It stays open, and where it is, while they are ticked.
    ///
    /// The keyboard goes into it as it opens and walks it with the arrows;
    /// Esc and Tab close it, and the focus goes back to the pin, wherever
    /// ticking has left it.
    pub(super) fn show_pin_list(&mut self, ctx: &egui::Context) {
        let Some(OpenList { list, mode }) = self.pins.list.take() else {
            return;
        };
        // Nor is there a pin to hang it from, or to go back to, in minimal
        // mode.
        if self.big_meter_mode == BigMeterMode::Minimal {
            Popup::close_id(ctx, list_id());
            if let Some(focus) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(focus));
            }
            return;
        }
        let Some(m) = &self.last_measurement else {
            Popup::close_id(ctx, list_id());
            ctx.memory_mut(|m| m.request_focus(display::pin_id()));
            return;
        };
        let wanted_open = m.aux_values.len() > 1 && *m.mode == *mode;
        let Choice { pinned, own } = self.pin_choice(m);
        let few = !automatic(&labels(m)).contains(&false);
        let tc = self
            .settings
            .theme_colors(ctx.global_style().visuals.dark_mode);
        let mut wanted = None;
        let name = tr!(self.l10n, "reading-pins-list.a11y");
        let list = list.show(
            ctx,
            list_id(),
            display::pin_id(),
            &name,
            wanted_open,
            |ui, take_focus| {
                let mut entries = Vec::with_capacity(pinned.len() + 2);
                ui.horizontal(|ui| {
                    let mut choice = |on, text: &str, hover: &str| {
                        let button = egui::Button::new(text).selected(on);
                        entries.push(
                            ui.add(button.frame(true))
                                .on_hover_text(hover)
                                .a11y_role(egui::accesskit::Role::RadioButton),
                        );
                    };
                    let hover = if few {
                        tr!(self.l10n, "reading-pins-automatic.few")
                    } else {
                        tr!(self.l10n, "reading-pins-automatic.hover")
                    };
                    let l10n = &self.l10n;
                    choice(!own, &tr!(l10n, "reading-pins-automatic"), &hover);
                    let hover = tr!(l10n, "reading-pins-own.hover");
                    choice(own, &tr!(l10n, "reading-pins-own"), &hover);
                });
                if own && entries[0].clicked() {
                    wanted = Some(None);
                }
                if !own && entries[1].clicked() {
                    wanted = Some(Some(pinned.clone()));
                }
                listbox::scrolled_rows(ui, |ui| {
                    for (i, (aux, on)) in m.aux_values.iter().zip(&pinned).enumerate() {
                        // Weak while the choice is automatic: the text's
                        // own colour is too close to that to tell the
                        // user's ticks from the app's.
                        let tick = if own {
                            tc.accent()
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        let name = self.l10n.label(TextKind::Aux, &aux.label);
                        let row = pin_row(ui, &name, aux, &m.unit, on.then_some(tick), &tc);
                        if row.clicked() {
                            let mut pinned = pinned.clone();
                            pinned[i] = !pinned[i];
                            wanted = Some(Some(pinned));
                            row.request_focus();
                        }
                        entries.push(row);
                    }
                    // Between the two buttons, which stand side by side.
                    for (from, to, key) in [(0, 1, Key::ArrowRight), (1, 0, Key::ArrowLeft)] {
                        if entries[from].has_focus()
                            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
                        {
                            entries[to].request_focus();
                        }
                    }
                    let first = &entries[usize::from(own)];
                    if take_focus {
                        first.request_focus();
                    }
                    navigate_choice_entries(ui.ctx(), &entries);
                });
                for button in &entries[..2] {
                    crate::a11y::paint_focus_ring(ui, button);
                }
            },
        );
        if let Some(wanted) = wanted {
            self.choose_pins(wanted);
            crate::a11y::hold_reading(ctx);
            ctx.request_repaint();
        }
        self.pins.list = list.map(|list| OpenList { list, mode });
    }

    /// Keep `pinned` as the user's choice for the sub-values on offer, or
    /// with `None` leave them to the window's room again.
    fn choose_pins(&mut self, pinned: Option<Vec<bool>>) {
        let Some(m) = self.last_measurement.take() else {
            return;
        };
        let labels = labels(&m);
        let (meters, id) = self.meter_choices_mut();
        match pinned {
            Some(pinned) => meters.set_pins(id, &m.mode, labels.into_iter().zip(pinned)),
            None => meters.clear_pins(id, &m.mode, &labels),
        }
        self.last_measurement = Some(m);
    }
}

/// A row of the list: a tick where the value stays, its name, and what it
/// reads now. A check box to a screen reader, which hears the reading apart.
fn pin_row(
    ui: &mut Ui,
    name: &str,
    aux: &AuxValue,
    main_unit: &str,
    tick: Option<egui::Color32>,
    tc: &crate::theme::ThemeColors,
) -> Response {
    let (value, unit, color) = match aux.value {
        MeasuredValue::Absent => (display::DASHES.into(), "", ui.visuals().weak_text_color()),
        _ => (
            aux.value_str(),
            aux.unit_or(main_unit),
            display::aux_color(aux, tc),
        ),
    };
    let row = ValueRow {
        name,
        value: (value.trim(), color),
        unit: (unit, tc.reading()),
        mark: tick.map(|color| (TICK, color)),
        enabled: true,
    };
    listbox::value_row(ui, Role::CheckBox, name, &row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::DmmMessage;
    use crate::app::test_support::{
        ColumnSeen, Columns, a11y, assert_glyphs_drawn, click_frames, connected_to, drawn_texts,
        finger_down, finger_up, headless_frame, key_tap, node_rect, to_rect,
    };
    use crate::layout::{Room, room, set_room};
    use crate::settings::Density;
    use crate::settings::layouts::MAX_COLUMNS;
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{Elapsed, NO_UNIT};
    use eframe::egui::accesskit::{Node, NodeId, Toggled};
    use eframe::egui::{FontId, Rect, Vec2, pos2};

    const POWER: [(&str, &str, &str); 15] = [
        ("Voltage", "229.53", "V"),
        ("Current", "142.71", "mA"),
        ("Energy", "23.665", "Wh"),
        ("PF", "0.412", NO_UNIT),
        ("Apparent power", "32.76", "VA"),
        ("Reactive power", "29.85", "var"),
        ("Frequency", "50.1", "Hz"),
        ("Apparent energy", "31.994", "VAh"),
        ("Burden voltage", "0.071", "V"),
        ("DC power", "0.01", "W"),
        ("AC power", "13.49", "W"),
        ("DC V", "1.39", "V"),
        ("AC V", "229.53", "V"),
        ("DC A", "4.28", "mA"),
        ("AC A", "142.64", "mA"),
    ];

    fn aux(label: &'static str, digits: &str, unit: &'static str) -> AuxValue {
        AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(digits.parse().unwrap()),
            unit: unit.into(),
            display_raw: Some(digits.to_owned()),
            elapsed_secs: label.ends_with("nergy").then_some(Elapsed::Over(2412)),
        }
    }

    fn reading(mode: &'static str, aux_values: Vec<AuxValue>) -> Measurement {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(13.5), "W", StatusFlags::default());
        m.mode = mode.into();
        m.display_raw = Some("  13.50".into());
        m.aux_values = aux_values;
        m
    }

    fn power() -> Measurement {
        reading("AC+DC Power", POWER.map(|(l, d, u)| aux(l, d, u)).to_vec())
    }

    fn few(labels: &[&'static str]) -> Measurement {
        reading("V DC", labels.iter().map(|l| aux(l, "1.25", "V")).collect())
    }

    /// One text as a frame drew it: where its glyphs are, what cuts them off,
    /// and its smallest size.
    struct Ink {
        text: String,
        rect: Rect,
        clip: Rect,
        size: f32,
    }

    impl Ink {
        fn of(shape: &egui::epaint::ClippedShape) -> Option<Self> {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            let rect = text.galley.mesh_bounds.translate(text.pos.to_vec2());
            let sizes = text.galley.job.sections.iter();
            rect.is_positive().then(|| Self {
                text: text.galley.text().trim().to_owned(),
                rect,
                clip: shape.clip_rect,
                size: sizes.map(|s| s.format.font_id.size).fold(1e4, f32::min),
            })
        }

        fn seen(&self) -> Rect {
            self.rect.intersect(self.clip)
        }
    }

    /// A window with a meter of model `ut181a` in it, whose buttons take the
    /// lines a real one's do.
    struct Window {
        app: App,
        ctx: egui::Context,
        size: Vec2,
        time: f64,
        nodes: Vec<(NodeId, Node)>,
        focus: Option<NodeId>,
        texts: Vec<(String, Rect)>,
        inks: Vec<Ink>,
        /// The height the reading's column holds past what it shows.
        overflow: f32,
    }

    impl Window {
        fn new(m: Measurement, width: f32, height: f32) -> Self {
            let mut app = connected_to("ut181a");
            app.capture.meter_id = Some("ut181a");
            app.last_measurement = Some(m);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let mut window = Self {
                app,
                ctx,
                size: vec2(width, height),
                time: 0.0,
                nodes: Vec::new(),
                focus: None,
                texts: Vec::new(),
                inks: Vec::new(),
                overflow: 0.0,
            };
            window.settle();
            window
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            // Time for a scroll to land, but not between a click's press and
            // its release.
            self.time += if events.is_empty() { 1.0 } else { 0.01 };
            let screen = Rect::from_min_size(egui::Pos2::ZERO, self.size);
            let app = &mut self.app;
            let out = headless_frame(&self.ctx, Some(screen), Some(self.time), events, |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            self.overflow = if app.meter_only() || app.big_meter_mode != BigMeterMode::Off {
                0.0
            } else {
                let column = Columns::drawn(app, &self.ctx).reading;
                column.content_size.y - column.inner_rect.height()
            };
            self.texts = drawn_texts(&out)
                .iter()
                .map(|t| {
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    (t.galley.text().trim().to_owned(), rect)
                })
                .collect();
            self.inks = out.shapes.iter().filter_map(Ink::of).collect();
            (self.nodes, self.focus) = a11y(&out);
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame(vec![]);
            }
        }

        fn settle(&mut self) {
            self.frames(6);
        }

        /// The room the columns hold, to look at another size and come back.
        fn room(&self) -> [Room; MAX_COLUMNS] {
            std::array::from_fn(|column| room(&self.ctx, ("column", column)))
        }

        fn set_room(&self, rooms: [Room; MAX_COLUMNS]) {
            for (column, room) in rooms.into_iter().enumerate() {
                set_room(&self.ctx, ("column", column), room);
            }
        }

        /// Whether every value fits at `size`, a couple of frames in.
        fn fits_at(&mut self, size: Vec2) -> bool {
            self.size = size;
            self.frames(2);
            self.app.pins.all_shown
        }

        /// Grow in height until every value shows: in strides, then by
        /// `step` from the last size where they don't.
        fn grow_until_all_fit(&mut self, step: f32) {
            let all = |window: &Window| window.app.pins.all_shown;
            if all(self) {
                return;
            }
            for by in [160.0, 40.0, step] {
                loop {
                    let (room, height) = (self.room(), self.size.y);
                    self.size.y += by;
                    self.frames(3);
                    assert!(self.size.y < 3000.0, "never at {}", self.size.x);
                    if all(self) {
                        if by > step {
                            self.set_room(room);
                            self.resize(self.size.x, height);
                            assert!(!all(self));
                        }
                        break;
                    }
                }
            }
        }

        fn resize(&mut self, width: f32, height: f32) {
            self.size = vec2(width, height);
            self.settle();
        }

        fn show(&mut self, m: Measurement) {
            self.app.last_measurement = Some(m);
            self.settle();
        }

        fn key(&mut self, key: Key) {
            self.frame(key_tap(key));
            self.frame(vec![]);
            self.frame(vec![]);
        }

        fn node(&self, label: &str) -> Option<&Node> {
            let mut nodes = self.nodes.iter().map(|(_, node)| node);
            nodes.find(|n| n.label() == Some(label))
        }

        fn click(&mut self, label: &str) {
            let at = node_rect(&self.nodes, |n| n.label() == Some(label))
                .unwrap_or_else(|| panic!("no {label:?}"))
                .center();
            for events in click_frames(at, egui::PointerButton::Primary) {
                self.frame(events);
            }
            self.settle();
        }

        /// What the reading draws of the sub-values.
        fn shown(&self) -> AuxShown {
            self.app.aux_shown_where(self.app.pins.all_shown)
        }

        /// The sub-values the reading draws, by name, in their order.
        fn drawn(&self) -> Vec<&str> {
            let m = self.app.last_measurement.as_ref().unwrap();
            let shown = self.shown();
            let rows = shown.rows.as_ref().unwrap_or(m);
            m.aux_values
                .iter()
                .map(|aux| &*aux.label)
                .filter(|label| rows.aux_values.iter().any(|aux| aux.label == *label))
                .inspect(|label| {
                    // Its name cut short in the narrowest windows.
                    let is = |t: &str| match t.strip_suffix('\u{2026}') {
                        Some(cut) => label.starts_with(cut),
                        None => t == *label,
                    };
                    assert!(self.texts.iter().any(|(t, _)| is(t)), "{label} not drawn");
                })
                .collect()
        }

        fn focused(&self) -> Option<&str> {
            let focus = self.focus?;
            let (_, node) = self.nodes.iter().find(|(id, _)| *id == focus)?;
            node.label()
        }

        fn ticks(&self) -> Vec<&str> {
            let ticked: Vec<&str> = self
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::CheckBox && n.toggled() == Some(Toggled::True))
                .filter_map(|(_, n)| n.label())
                .collect();
            let rows = POWER.iter().map(|(label, ..)| *label);
            rows.filter(|label| ticked.contains(label)).collect()
        }

        fn list_open(&self) -> bool {
            self.node("Automatic").is_some()
        }

        fn saved(&self) -> serde_json::Value {
            serde_json::to_value(&self.app.settings.meters).unwrap()
        }
    }

    const MORE: &str = "Show 11 more sub-values";
    const FEWER: &str = "Show only the pinned sub-values";
    const PINS: &str = "Choose pinned sub-values";

    #[test]
    fn the_symbols_have_a_glyph() {
        for size in [11.0, 14.0] {
            assert_glyphs_drawn(FontId::proportional(size), &[TICK]);
        }
    }

    #[test]
    fn a_few_values_are_all_automatic_and_more_leave_the_first() {
        assert_eq!(automatic(&["a"; 5]), [true; 5]);
        let six = [true, true, true, true, false, false];
        assert_eq!(automatic(&["a"; 6]), six);
        // The app's own is not one the meter sends, but is folded with them.
        assert_eq!(automatic(&["a", "a", "a", "a", "a", RAW_LABEL]), [true; 6]);
        let mut seven = six.to_vec();
        seven.push(false);
        assert_eq!(automatic(&["a", "a", "a", "a", "a", "a", RAW_LABEL]), seven);
    }

    /// Fifteen where there is room and four where there is not; five and
    /// fewer are never folded, with the bare pin from two up.
    #[test]
    fn until_chosen_the_values_fold_only_where_they_do_not_fit() {
        let first: Vec<&str> = POWER[..4].iter().map(|(l, ..)| *l).collect();
        let mut window = Window::new(power(), 1280.0, 800.0);
        assert_eq!(window.drawn().len(), 15, "beside the graph");
        assert!(window.node(MORE).is_none() && window.node(PINS).is_some());
        for (w, h) in [
            (462.0, 700.0),
            (400.0, 700.0),
            (860.0, 412.0),
            (900.0, 520.0),
        ] {
            window.resize(w, h);
            assert_eq!(window.drawn(), first, "{w}x{h}");
            assert!(window.node(MORE).is_some() && window.node(PINS).is_some());
        }
        for (w, h) in [(462.0, 860.0), (780.0, 360.0), (1280.0, 800.0)] {
            for labels in [vec!["Max", "Min"], vec!["A", "B", "C", "D", "E"]] {
                window.resize(w, h);
                window.show(few(&labels));
                assert_eq!(window.drawn(), labels, "{w}x{h}");
                assert!(window.node(PINS).is_some());
            }
            window.show(few(&["Frequency"]));
            assert!(window.node(PINS).is_none(), "one value has no pin");
        }
    }

    /// Wherever all the values show beside the graph, their column holds
    /// them, and where the graph is under them it keeps its height.
    #[test]
    fn what_is_shown_as_fitting_fits() {
        let mut window = Window::new(power(), 700.0, 600.0);
        let mut shown = [0, 0];
        for w in (300..=1600).step_by(100) {
            for h in (400..=1200).step_by(100) {
                window.size = vec2(w as f32, h as f32);
                window.frames(3);
                if window.drawn().len() < 15 {
                    continue;
                }
                let columns = window.app.settings.layouts.current().columns();
                shown[usize::from(columns > 1)] += 1;
                assert!(window.overflow <= 0.5, "{w}x{h}: {} over", window.overflow);
                if columns == 1 {
                    let seen = ColumnSeen::drawn(&window.ctx, 0).unwrap();
                    let left = seen.graph.unwrap() + seen.recording.unwrap();
                    let least = 320.0 + window.app.settings.recording_height();
                    assert!(left >= least, "{w}x{h}: {left} left the graph and log");
                }
            }
        }
        assert!(shown.iter().all(|n| *n > 5), "{shown:?}");
    }

    /// The decision holds through any change of a value, unit, time or dash,
    /// at the sizes where it is closest.
    #[test]
    fn values_never_flip_the_fold() {
        let folds = |window: &Window| window.node(MORE).is_some();
        for w in [440.0, 640.0, 1100.0] {
            let mut window = Window::new(power(), w, 300.0);
            window.grow_until_all_fit(5.0);
            for back in [0.0, 1.0, 5.0, 30.0] {
                window.resize(w, window.size.y - back);
                let before = folds(&window);
                let mut flips = 0;
                for i in 0..12 {
                    let mut m = power();
                    match i % 4 {
                        0 => m.aux_values[1] = aux("Current", "-1234.56", "uA"),
                        1 => m.aux_values[6].value = MeasuredValue::Absent,
                        2 => m.unit = "mW".into(),
                        _ => m.aux_values[2].elapsed_secs = Some(Elapsed::Over(360_000)),
                    }
                    let was = folds(&window);
                    window.show(m);
                    flips += usize::from(folds(&window) != was);
                }
                // Text longer than any before may cost the room, once.
                assert!(flips <= usize::from(!before), "{w}, {back} back: {flips}");
            }
        }
    }

    /// A window dragged a pixel to and fro over any edge of the decision
    /// changes it once at most. The edges are looked for in strides, and
    /// then a pixel at a time.
    #[test]
    fn a_pixel_of_resize_never_flips_the_fold() {
        let mut window = Window::new(power(), 462.0, 700.0);
        let mut edges = 0;
        let mut sweep = |sizes: Vec<Vec2>| {
            window.fits_at(sizes[0]);
            for stride in sizes.windows(26).step_by(25) {
                let (before, room) = (window.app.pins.all_shown, window.room());
                if window.fits_at(stride[25]) == before {
                    continue;
                }
                window.set_room(room);
                window.fits_at(stride[0]);
                for pair in stride.windows(2) {
                    let before = window.app.pins.all_shown;
                    if window.fits_at(pair[1]) == before {
                        continue;
                    }
                    edges += 1;
                    let mut fits = vec![!before];
                    for size in [pair[0], pair[1], pair[0], pair[1]] {
                        fits.push(window.fits_at(size));
                    }
                    fits.dedup();
                    assert!(fits.len() <= 2, "{pair:?}: {fits:?}");
                }
            }
        };
        sweep((650..=1100).map(|h| vec2(462.0, h as f32)).collect());
        sweep((650..=1100).rev().map(|h| vec2(462.0, h as f32)).collect());
        sweep((500..=1000).map(|h| vec2(1280.0, h as f32)).collect());
        sweep((325..=1300).map(|w| vec2(w as f32, 900.0)).collect());
        assert!(edges >= 4, "{edges} edges met");
    }

    /// The graph's list of lines, opened over the list of pins by a click,
    /// keeps the keyboard: the one it replaces doesn't take it back.
    #[test]
    fn a_list_opened_over_the_pins_keeps_the_keyboard() {
        let mut window = Window::new(power(), 900.0, 800.0);
        window.app.last_measurement = None;
        for _ in 0..3 {
            window.app.deliver(DmmMessage::Measurement(power()));
        }
        window.settle();
        window.click(PINS);
        assert!(window.list_open());
        let mut names = window.nodes.iter().filter_map(|(_, node)| node.label());
        let more = names.find(|name| name.starts_with("Choose the traces to draw"));
        let more = more.expect("a button for the rest").to_owned();
        window.click(&more);
        assert!(!window.list_open());
        assert_eq!(window.focused(), Some("Show Voltage trace"));
        // And hands it back to its own button.
        window.key(Key::Escape);
        assert_eq!(window.focused(), Some(&*more));

        window.click(&more);
        window.click(PINS);
        assert!(window.list_open());
        assert_eq!(window.focused(), Some("Automatic"));
    }

    /// Nothing the fold and the pin add leaves the reading's column, nor
    /// touches what is beside it, at any width.
    #[test]
    fn nothing_overflows_at_any_width() {
        let mut ol = power();
        ol.aux_values[11].value = MeasuredValue::Overload;
        for (m, unfold) in [
            (power(), false),
            (ol, false),
            (power(), true),
            (few(&["Max", "Average", "Min"]), false),
            (few(&["A", "B"]), false),
        ] {
            for big in [BigMeterMode::Off, BigMeterMode::Full] {
                let mut window = Window::new(m.clone(), 700.0, 620.0);
                window.app.big_meter_mode = big;
                window.app.unfold(unfold);
                // Every 20 points where the pin and the values are tight.
                for w in (240..600).step_by(20).chain((600..=1600).step_by(100)) {
                    let w = w as f32;
                    window.size.x = w;
                    window.frames(3);
                    let pin = window.node(PINS).expect("the pin").bounds().unwrap();
                    let pin = to_rect(pin);
                    assert!(pin.right() <= w && pin.width() > 8.0, "{w}: {pin:?}");
                    if let Some(more) = window.node(MORE).or(window.node(FEWER)) {
                        let more = to_rect(more.bounds().unwrap());
                        assert!(more.right() < pin.left(), "{w}: {more:?} {pin:?}");
                    }
                    for (text, rect) in &window.texts {
                        let on_pin = text.starts_with('\u{1F4CC}');
                        assert!(
                            !on_pin || pin.expand(3.0).contains_rect(*rect),
                            "{w}, {big:?}: drawn at {rect:?}, not in {pin:?}"
                        );
                        assert!(
                            on_pin || !rect.shrink(1.0).intersects(pin.shrink(1.0)),
                            "{w}, {big:?}: {text:?} at {rect:?} under the pin at {pin:?}"
                        );
                    }
                }
            }
        }
    }

    /// The pin stands at the right edge of the reading, in line with the big
    /// meter's button, on the first row: neither the values, their widths nor
    /// a scroll bar move it.
    #[test]
    fn the_pin_stands_in_line_with_the_big_meter_button() {
        let toggle = |window: &Window| {
            // What a press does next, by the big meter's mode.
            let names = ["Hide side panels", "Show the reading alone"];
            let mut nodes = window.nodes.iter().map(|(_, n)| n);
            let button = nodes.find(|n| {
                let label = n.label().unwrap_or_default();
                names.iter().any(|name| label.starts_with(name))
            });
            to_rect(button.expect("the button").bounds().unwrap())
        };
        let short = few(&["Max", "Average", "Min"]);
        let mut long = short.clone();
        long.aux_values[0] = aux("Max", "-1234.5678", "mV");
        let mut checked = 0;
        for big in [BigMeterMode::Off, BigMeterMode::Full] {
            for (w, h) in [
                (462.0, 860.0),
                (1280.0, 800.0),
                (860.0, 300.0),
                (300.0, 400.0),
            ] {
                let mut window = Window::new(short.clone(), w, h);
                window.app.big_meter_mode = big;
                window.settle();
                let pin = |window: &Window| to_rect(window.node(PINS).unwrap().bounds().unwrap());
                let at = pin(&window);
                // Beside the value, the values have an area of their own.
                let row = |window: &Window, text: &str| {
                    let mut texts = window.texts.iter();
                    texts.find(|(t, _)| t == text).unwrap().1
                };
                assert!((row(&window, "Max").center().y - at.center().y).abs() < 3.0);
                let stacked = row(&window, "Max").top() >= row(&window, "13.50").bottom();
                if stacked {
                    checked += 1;
                    let edge = toggle(&window).right();
                    assert!(
                        (edge - at.right()).abs() < 1.0,
                        "{big:?} {w}x{h}: {at:?}, {edge}"
                    );
                    if big == BigMeterMode::Off {
                        window.show(long.clone());
                        assert_eq!(pin(&window), at, "{w}x{h}");
                    }
                }
            }
        }
        assert!(checked >= 6, "{checked} stacked");
    }

    /// Give the window's meter modes and ranges to pick.
    fn list_choices(window: &mut Window) {
        use dmm_lib::protocol::{Choice, Setting};
        let listed = |labels: [&'static str; 3]| -> Vec<Choice> {
            let choice = |(id, label): (usize, &'static str)| Choice {
                id: id as u16,
                label: label.into(),
                current: id == 0,
            };
            labels.into_iter().enumerate().map(choice).collect()
        };
        let choices = &mut window.app.connection.choices;
        choices.set(Setting::Mode, listed(["V DC", "V AC", "V AC Hz"]));
        choices.set(Setting::Range, listed(["Auto", "2.2V", "22V"]));
        window.app.last_measurement.as_mut().unwrap().range_label = "22V".into();
        window.settle();
    }

    /// The mode line is right above the first sub-value and its pin, and the
    /// two dropdowns, the fold line and the pin each take the presses on all
    /// of their own area, the pin's reach for a finger included. Tab goes
    /// down the screen: mode, range, fold line, pin.
    #[test]
    fn the_mode_line_and_the_pin_keep_their_presses() {
        let mut stacked = 0;
        for density in [Density::Compact, Density::Touch] {
            for big in [BigMeterMode::Off, BigMeterMode::Full] {
                let sizes = [(1280.0, 560.0), (300.0, 900.0), (260.0, 640.0)];
                for (m, sizes) in [
                    (few(&["Max", "Average", "Min"]), &sizes[..]),
                    (power(), &sizes[..2]),
                ] {
                    for &(w, h) in sizes {
                        let case = format!("{density:?} {big:?} {w}x{h}, {}", m.mode);
                        let mut window = Window::new(m.clone(), w, h);
                        window.app.settings.density = Some(density);
                        window.app.big_meter_mode = big;
                        list_choices(&mut window);
                        let mut names = vec!["Mode", "Range"];
                        if window.node(MORE).is_some() {
                            names.push(MORE);
                        }
                        names.push(PINS);
                        let rects: Vec<Rect> = names
                            .iter()
                            .map(|name| to_rect(window.node(name).unwrap().bounds().unwrap()))
                            .collect();
                        for (i, a) in rects.iter().enumerate() {
                            for (j, b) in rects.iter().enumerate().skip(i + 1) {
                                assert!(
                                    !a.shrink(0.1).intersects(b.shrink(0.1)),
                                    "{case}: {} {a:?} over {} {b:?}",
                                    names[i],
                                    names[j]
                                );
                            }
                        }
                        let first = window.texts.iter().find(|(t, _)| t == window.drawn()[0]);
                        if first.unwrap().1.top() >= rects[0].bottom() - 1.0 {
                            stacked += 1;
                        }

                        // A press by the top and the bottom of each.
                        for (name, rect) in names.iter().zip(&rects) {
                            for y in [rect.top() + 1.0, rect.bottom() - 1.0] {
                                let at = pos2(rect.center().x, y);
                                for events in click_frames(at, egui::PointerButton::Primary) {
                                    window.frame(events);
                                }
                                window.frames(2);
                                let lists = window
                                    .nodes
                                    .iter()
                                    .any(|(_, n)| n.label().is_some_and(|l| l.contains("V AC Hz")));
                                let rungs = window
                                    .nodes
                                    .iter()
                                    .any(|(_, n)| n.label().is_some_and(|l| l.contains("2.2V")));
                                let unfolded = window.node(FEWER).is_some();
                                let got = match (lists, rungs, unfolded, window.list_open()) {
                                    (true, false, false, false) => "Mode",
                                    (false, true, false, false) => "Range",
                                    (false, false, true, false) => MORE,
                                    (false, false, false, true) => PINS,
                                    other => panic!("{case}, {name} at {at:?}: {other:?}"),
                                };
                                assert_eq!(got, *name, "{case} at {at:?}");
                                if unfolded {
                                    window.app.unfold(false);
                                } else {
                                    window.frame(key_tap(Key::Escape));
                                }
                                window.frames(2);
                            }
                        }

                        // The order is that of the widgets, at any density.
                        if density == Density::Touch {
                            continue;
                        }
                        window.ctx.memory_mut(|memory| {
                            memory.request_focus(egui::Id::unique("nowhere"));
                        });
                        let mut tabs = Vec::new();
                        for _ in 0..60 {
                            if tabs.len() == names.len() {
                                break;
                            }
                            window.frame(key_tap(Key::Tab));
                            window.frame(vec![]);
                            let focused = window.focused().unwrap_or_default();
                            if let Some(name) = names.iter().find(|name| **name == focused)
                                && !tabs.contains(name)
                            {
                                tabs.push(*name);
                            }
                        }
                        assert_eq!(tabs, names, "{case}");
                    }
                }
            }
        }
        assert!(stacked >= 12, "{stacked} stacked");
    }

    /// In the big meter the fit follows the badges, and still the sub-values
    /// move once at most while the reading keeps its size.
    #[test]
    fn a_badge_moves_the_sub_values_of_the_big_meter_once_at_most() {
        let mut moved = 0;
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for (w, h) in (260..620).step_by(40).flat_map(|w| [(w, 860), (w, 420)]) {
                let mut window =
                    Window::big(few(&["Max", "Average", "Min"]), mode, w as f32, h as f32);
                let place = |window: &Window| {
                    let of = |text: &str| window.texts.iter().find(|(t, _)| t == text).unwrap().1;
                    (of("13.50").height(), of("Max").top())
                };
                let mut places = vec![place(&window)];
                for _ in 0..2 {
                    for lit in [true, false] {
                        let flags = &mut window.app.last_measurement.as_mut().unwrap().flags;
                        (flags.hold, flags.rel, flags.auto_range) = (lit, lit, lit);
                        window.settle();
                        places.push(place(&window));
                    }
                }
                // Fitted afresh, it settles within a pixel or two. Where the
                // badges make the line the widest thing in the window the
                // reading itself shrinks for them, sub-values and all.
                let moves = places
                    .windows(2)
                    .filter(|p| (p[0].0 - p[1].0).abs() <= 2.0 && (p[0].1 - p[1].1).abs() > 2.0)
                    .count();
                assert!(moves <= 1, "{mode:?} {w}x{h}: {places:?}");
                moved += moves;
            }
        }
        assert!(moved > 0, "no window wraps the line");
    }

    /// Unfolding shows them all under the same form, for as long as the
    /// session is in the mode, and saves nothing.
    #[test]
    fn unfolding_lasts_for_the_mode_and_changes_no_form() {
        let mut window = Window::new(power(), 462.0, 700.0);
        let forms = ColumnSeen::drawn(&window.ctx, 0).unwrap().forms();
        window.click(MORE);
        assert_eq!(window.drawn().len(), 15);
        assert_eq!(ColumnSeen::drawn(&window.ctx, 0).unwrap().forms(), forms);
        let mut other = power();
        other.mode = "AC Power".into();
        window.show(other);
        assert_eq!(window.drawn().len(), 4, "another mode");
        window.show(power());
        assert_eq!(window.drawn().len(), 15, "back in the mode");
        window.click(FEWER);
        assert_eq!(window.drawn().len(), 4);
        assert_eq!(window.saved(), serde_json::json!({}));
    }

    /// What the user chose shows at every size, and in no other mode.
    #[test]
    fn chosen_values_show_in_every_window() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        window.click(PINS);
        window.click("My pins");
        assert_eq!(window.drawn().len(), 4, "the ticked ones");
        // The list writes every value on offer, on or off.
        let pins = &window.saved()["ut181a"]["modes"]["AC+DC Power"]["pins"];
        assert_eq!(pins.as_object().unwrap().len(), 15);
        assert_eq!((&pins["PF"], &pins["DC V"]), (&true.into(), &false.into()));
        window.click("DC V");
        window.click("PF");
        window.key(Key::Escape);
        let mine = ["Voltage", "Current", "Energy", "DC V"];
        for (w, h) in [(1600.0, 1000.0), (462.0, 860.0), (780.0, 360.0)] {
            window.resize(w, h);
            assert_eq!(window.drawn(), mine, "{w}x{h}");
        }
        window.app.big_meter_mode = BigMeterMode::Full;
        window.settle();
        assert_eq!(window.drawn(), mine, "the big meter");
        window.app.big_meter_mode = BigMeterMode::Off;
        let mut other = power();
        other.mode = "AC Power".into();
        window.resize(1600.0, 1000.0);
        window.show(other);
        assert_eq!(window.drawn().len(), 15);
        window.show(power());
        window.click(PINS);
        window.click("Automatic");
        assert_eq!(window.drawn().len(), 15);
        assert_eq!(window.saved(), serde_json::json!({}));
    }

    /// With nothing pinned the main reading stands alone over the line; a
    /// frame without one shows every value rather than none.
    #[test]
    fn nothing_pinned_leaves_the_main_reading() {
        let mut window = Window::new(few(&["DC", "AC"]), 462.0, 860.0);
        window.click(PINS);
        window.click("DC");
        window.click("AC");
        assert_eq!(window.drawn(), [""; 0]);
        assert!(window.node("Show 2 more sub-values").is_some());
        assert!(window.texts.iter().any(|(t, _)| t == "13.50"));
        let mut no_main = few(&["DC", "AC"]);
        no_main.value = MeasuredValue::Absent;
        window.show(no_main);
        assert_eq!(window.drawn(), ["DC", "AC"]);
    }

    /// A folded value over range, or a comparison that failed, is named on
    /// the line; neither is while it shows.
    #[test]
    fn a_folded_warning_is_on_the_line() {
        let line = |window: &Window| {
            let mut texts = window.texts.iter().map(|(t, _)| t.clone());
            texts.find(|t| t.contains("more"))
        };
        let mut m = power();
        m.aux_values[11].value = MeasuredValue::Overload;
        let mut window = Window::new(m.clone(), 462.0, 700.0);
        assert_eq!(line(&window).unwrap(), "\u{25BE} 11 more · DC V OL");
        assert!(window.node("Show 11 more sub-values · DC V OL").is_some());
        m.aux_values.swap(0, 11);
        window.show(m);
        assert_eq!(line(&window).unwrap(), "\u{25BE} 11 more");

        let mut comp = few(&["COMP", "High"]);
        comp.aux_values[0].value = MeasuredValue::Verdict { pass: false };
        comp.aux_values[0].display_raw = None;
        window.show(comp);
        window.click(PINS);
        window.click("COMP");
        assert_eq!(line(&window).unwrap(), "\u{25BE} 1 more · COMP FAIL");
    }

    /// In a narrow place the pin loses its words before a warning is cut, and
    /// both buttons stay whole in it.
    #[test]
    fn the_fold_line_gives_way_in_order() {
        let mut m = power();
        for aux in &mut m.aux_values[9..12] {
            aux.value = MeasuredValue::Overload;
        }
        let (mut seen, mut whole) = (Vec::new(), 0.0);
        for width in (180..=520).rev().step_by(4) {
            let window = Window::new(m.clone(), width as f32, 640.0);
            let text = |has: &str| {
                let mut texts = window.texts.iter();
                texts.find(|(t, _)| t.contains(has)).cloned().unwrap()
            };
            let ((fold, fold_at), (pin, pin_at)) = (text("more"), text("\u{1F4CC}"));
            assert!(fold.starts_with("\u{25BE} 11 more"), "{width}: {fold}");
            assert!(fold_at.right() < pin_at.left(), "{width}");
            assert!(pin_at.right() <= width as f32, "{width}");
            whole = f32::max(whole, fold_at.width());
            let now = (pin.contains("pinned"), fold_at.width() == whole);
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        }
        assert_eq!(seen, [(true, true), (false, true), (false, false)]);
    }

    /// `window` with the reading three times its size, and how high `text` is
    /// in it before and after.
    fn heights_zoomed(window: &mut Window, text: &str) -> [f32; 2] {
        [100, 300].map(|pct| {
            for layout in window.app.settings.layouts.all_mut() {
                layout.reading_zoom_pct = pct;
            }
            window.settle();
            let mut texts = window.texts.iter();
            let found = texts.find(|(t, _)| t.contains(text));
            found.unwrap_or_else(|| panic!("no {text}")).1.height()
        })
    }

    /// The fold line and its pin are no part of what is read from afar.
    #[test]
    fn the_fold_line_does_not_grow_with_the_reading() {
        let mut window = Window::new(power(), 462.0, 700.0);
        for text in ["11 more", "Choose pinned"] {
            let [small, large] = heights_zoomed(&mut window, text);
            assert_eq!(small, large, "{text}");
        }
        window.app.big_meter_mode = BigMeterMode::Full;
        window.size = vec2(462.0, 330.0);
        let [_, big] = heights_zoomed(&mut window, "11 more");
        window.app.big_meter_mode = BigMeterMode::Off;
        assert_eq!([big; 2], heights_zoomed(&mut window, "11 more"));
    }

    /// Too little height is no reason to make the mode line the smallest.
    #[test]
    fn a_low_window_leaves_the_mode_line_its_size() {
        let mut window = Window::new(power(), 420.0, 800.0);
        let [small, large] = heights_zoomed(&mut window, "AC+DC Power");
        assert!(large > 1.5 * small, "{small} to {large}");
    }

    /// The keyboard goes into the list, walks it, ticks without closing it,
    /// and comes back to the pin wherever ticking has left it.
    #[test]
    fn the_list_by_keyboard() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        window
            .ctx
            .memory_mut(|m| m.request_focus(display::pin_id()));
        window.frame(vec![]);
        for open in [Key::Enter, Key::Space] {
            window.key(open);
            assert!(window.list_open(), "{open:?}");
            window.key(Key::Tab);
            assert!(!window.list_open(), "Tab closes it");
            assert_eq!(window.focused(), Some(PINS));
        }
        // The bare pin, at the values' right.
        let bare = window.node(PINS).unwrap().bounds();
        window.key(Key::Enter);
        assert_eq!(window.focused(), Some("Automatic"));
        let node = window.node("Automatic").unwrap();
        assert_eq!(node.role(), Role::RadioButton);
        assert_eq!(node.toggled(), Some(Toggled::True));
        assert_eq!(window.ticks(), ["Voltage", "Current", "Energy", "PF"]);
        window.key(Key::ArrowRight);
        assert_eq!(window.focused(), Some("My pins"));
        window.key(Key::ArrowDown);
        window.key(Key::ArrowDown);
        assert_eq!(window.focused(), Some("Current"));
        let at = window.app.pins.list.as_ref().unwrap().list.at();
        window.key(Key::Space);
        assert_eq!(window.ticks(), ["Voltage", "Energy", "PF"]);
        assert_eq!(window.focused(), Some("Current"));
        let node = window.node("My pins").unwrap();
        assert_eq!(node.toggled(), Some(Toggled::True));
        window.key(Key::End);
        assert_eq!(window.focused(), Some("AC A"));
        window.key(Key::Enter);
        assert_eq!(window.ticks(), ["Voltage", "Energy", "PF", "AC A"]);
        assert_eq!(window.app.pins.list.as_ref().unwrap().list.at(), at);
        window.key(Key::Escape);
        assert!(!window.list_open());
        assert_eq!(window.focused(), Some(PINS));
        assert_ne!(window.node(PINS).unwrap().bounds(), bare, "on the line");
        assert!(!window.app.settings_open);
    }

    /// The list stays inside the window and scrolls where it is the taller,
    /// and closes with a click elsewhere, on its opener, or with the mode.
    #[test]
    fn the_list_keeps_to_the_window_and_closes() {
        for (w, h) in [
            (240.0, 400.0),
            (462.0, 260.0),
            (860.0, 412.0),
            (1280.0, 800.0),
        ] {
            let mut window = Window::new(power(), w, h);
            window.click(PINS);
            let list = window.ctx.read_response(list_id()).expect("open").rect;
            let screen = Rect::from_min_size(egui::Pos2::ZERO, window.size);
            assert!(screen.contains_rect(list), "{w}x{h}: {list:?}");
            window.key(Key::End);
            let last =
                node_rect(&window.nodes, |n| n.label() == Some("AC A")).expect("scrolled to");
            assert!(list.contains_rect(last), "{w}x{h}: {last:?} in {list:?}");
        }
        let mut window = Window::new(power(), 1280.0, 800.0);
        window.click(PINS);
        window.click(PINS);
        assert!(!window.list_open(), "the pin closes it");
        window.click(PINS);
        for events in click_frames(pos2(900.0, 500.0), egui::PointerButton::Primary) {
            window.frame(events);
        }
        window.settle();
        assert!(!window.list_open(), "a click elsewhere closes it");
        window.click(PINS);
        assert!(window.list_open());
        let mut other = power();
        other.mode = "AC Power".into();
        window.show(other);
        assert!(!window.list_open(), "another mode closes it");
    }

    /// The choices are kept under the model connected, not the one the
    /// settings name, and for a file that names none for the session only.
    #[test]
    fn choices_are_kept_under_the_model_on_screen() {
        use crate::app::connection::{ConnectedMeter, DmmMessage};
        let mut window = Window::new(power(), 462.0, 700.0);
        window.app.settings.shared.device_family = "auto".into();
        window.app.connection.detecting = true;
        window.app.deliver(DmmMessage::Connected(ConnectedMeter {
            device: dmm_lib::protocol::registry::find_device("ut61eplus"),
            ..ConnectedMeter::test_fixture(None)
        }));
        assert_eq!(window.app.capture.meter_id, Some("ut61eplus"));
        window.app.choose_pins(Some(vec![false; 15]));
        assert!(window.saved().get("ut61eplus").is_some());

        window.app.capture.meter_id = None;
        let saved = window.saved();
        window.settle();
        assert_eq!(window.drawn().len(), 4, "a file of an unknown meter");
        window.click(PINS);
        window.click("DC V");
        window.key(Key::Escape);
        assert_eq!(window.drawn().len(), 5);
        assert_eq!(window.saved(), saved);
    }

    impl Window {
        fn big(m: Measurement, mode: BigMeterMode, width: f32, height: f32) -> Self {
            let mut window = Window::new(m, width, height);
            window.app.big_meter_mode = mode;
            window.settle();
            window
        }

        /// Whether the fold line, its button or the pin is on screen.
        fn has_controls(&self) -> bool {
            let words = |t: &str| t.contains("more") || t.contains('\u{1F4CC}');
            self.node(PINS).is_some() || self.texts.iter().any(|(t, _)| words(t))
        }
    }

    /// The reading alone, at any size: the pinned values and no control,
    /// whatever was unfolded elsewhere, which is still so afterwards.
    #[test]
    fn the_minimal_mode_draws_the_pinned_values_alone() {
        let first: Vec<&str> = POWER[..4].iter().map(|(l, ..)| *l).collect();
        let mut window = Window::new(power(), 462.0, 700.0);
        window.click(MORE);
        window.app.big_meter_mode = BigMeterMode::Minimal;
        for w in (240..600).step_by(60).chain((600..=1600).step_by(200)) {
            for h in [182.0, 360.0, 800.0] {
                window.size = vec2(w as f32, h);
                window.frames(3);
                assert!(!window.has_controls(), "{w}x{h}");
                let drawn = window.drawn();
                assert!(drawn == first || drawn.len() == 15, "{w}x{h}: {drawn:?}");
            }
        }
        window.app.big_meter_mode = BigMeterMode::Off;
        window.resize(462.0, 700.0);
        assert!(window.node(FEWER).is_some(), "still unfolded");

        window.app.big_meter_mode = BigMeterMode::Minimal;
        window.app.choose_pins(Some(vec![false; 15]));
        window.resize(1280.0, 800.0);
        assert_eq!(window.drawn(), [""; 0]);
        let mut no_main = power();
        no_main.value = MeasuredValue::Absent;
        window.show(no_main);
        assert_eq!(window.drawn().len(), 15);
    }

    #[test]
    fn entering_the_minimal_mode_closes_the_list() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        window.click(PINS);
        window.app.big_meter_mode = BigMeterMode::Minimal;
        window.settle();
        assert!(!window.list_open());
        assert_eq!(window.ctx.memory(|m| m.focused()), None);
        // Nor does the pin keep the focus with no list open.
        window.app.big_meter_mode = BigMeterMode::Off;
        window.settle();
        window
            .ctx
            .memory_mut(|m| m.request_focus(display::pin_id()));
        window.settle();
        assert_eq!(window.focused(), Some(PINS));
        window.app.big_meter_mode = BigMeterMode::Minimal;
        window.settle();
        assert_eq!(window.ctx.memory(|m| m.focused()), None);
    }

    /// Until the user chooses, a large window's big meter shows them all, and
    /// one where they would cost the reading its size folds them.
    #[test]
    fn a_large_big_meter_shows_every_value() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for (w, h, all) in [
                (1280.0, 800.0, true),
                (3000.0, 420.0, true),
                (1288.0, 182.0, true),
                (462.0, 860.0, true),
                (462.0, 300.0, false),
                (800.0, 150.0, false),
            ] {
                let window = Window::big(power(), mode, w, h);
                let drawn = window.drawn().len();
                assert_eq!(drawn, if all { 15 } else { 4 }, "{mode:?} {w}x{h}");
            }
        }
    }

    /// At the closest sizes, neither what the values show nor a pixel to and
    /// fro changes which of them the big meter draws.
    #[test]
    fn nothing_flips_the_fold_of_the_big_meter() {
        for (mode, widths) in [
            (BigMeterMode::Full, &[700.0, 1280.0][..]),
            (BigMeterMode::Minimal, &[700.0]),
        ] {
            for &w in widths {
                let mut window = Window::big(power(), mode, w, 200.0);
                window.grow_until_all_fit(4.0);
                assert_eq!(window.drawn().len(), 15);
                let at = window.size.y;
                for step in [-1.0, 0.0, -1.0, 0.0] {
                    window.fits_at(vec2(w, at + step));
                    assert_eq!(window.drawn().len(), 15, "{mode:?} {w}x{at} {step}");
                }
                while window.fits_at(vec2(w, window.size.y - 1.0)) {}
                let at = window.size.y;
                for step in [1.0, 0.0, 1.0, 0.0] {
                    window.fits_at(vec2(w, at + step));
                    assert_eq!(window.drawn().len(), 4, "{mode:?} {w}x{at} {step}");
                }
                // Past the room a larger form needs to spare.
                window.resize(w, at + 16.0);
                assert_eq!(window.drawn().len(), 15);
                for i in 0..4 {
                    let mut m = power();
                    match i {
                        0 => m.aux_values[1] = aux("Current", "4.7", "uA"),
                        1 => m.aux_values[6].value = MeasuredValue::Absent,
                        2 => (m.unit, m.display_raw) = ("mW".into(), Some("-1234.56".into())),
                        _ => m.value = MeasuredValue::Overload,
                    }
                    window.show(m);
                    assert_eq!(window.drawn().len(), 15, "{mode:?} {w}: change {i}");
                }
            }
        }
    }

    /// What comes and goes as readings arrive changes the size of the big
    /// meter's value once at most, and which sub-values it draws: the room
    /// it took is kept.
    #[test]
    fn passing_changes_resize_the_big_meter_once() {
        use crate::app::ConnectionIssue;
        use crate::settings::Panel;
        use dmm_lib::specs::{AccuracyBand, SpecInfo};
        const fn accurate(accuracy: &'static str) -> AccuracyBand {
            AccuracyBand {
                freq_range: None,
                accuracy,
            }
        }
        const COARSE: &SpecInfo = &SpecInfo {
            resolution: "1 V",
            accuracy: &[accurate("1%+5")],
        };
        const FINE: &SpecInfo = &SpecInfo {
            resolution: "0.001 mV",
            accuracy: &[
                accurate("0.025%+20"),
                accurate("1.2%+50"),
                accurate("3%+50"),
            ],
        };
        let badge = |window: &mut Window, on: bool| {
            let m = window.app.last_measurement.as_mut().unwrap();
            (m.flags.hold, m.flags.rel) = (on, on);
        };
        let range = |window: &mut Window, on: bool| {
            let m = window.app.last_measurement.as_mut().unwrap();
            m.range_label = if on { "220mV" } else { "22V" }.into();
            m.spec = Some(if on { FINE } else { COARSE });
        };
        let notice = |window: &mut Window, on: bool| {
            let error = || ConnectionIssue::of(dmm_lib::error::Error::Timeout);
            window.app.connection.last_error = on.then(error);
        };
        let overload = |window: &mut Window, on: bool| {
            let m = window.app.last_measurement.as_mut().unwrap();
            if let Some(aux) = m.aux_values.get_mut(6) {
                aux.value = if on {
                    MeasuredValue::Overload
                } else {
                    MeasuredValue::Normal(50.1)
                };
            }
        };
        type Change<'a> = (&'a str, &'a dyn Fn(&mut Window, bool));
        let changes: [Change<'_>; 4] = [
            ("badge", &badge),
            ("range", &range),
            ("notice", &notice),
            ("overload", &overload),
        ];
        let mut cases = Vec::new();
        for mode in [BigMeterMode::Off, BigMeterMode::Full] {
            for m in [few(&[]), power()] {
                for change in changes {
                    let sizes = [(300.0, 350.0), (600.0, 550.0), (900.0, 250.0)];
                    cases.extend(sizes.map(|size| (mode, m.clone(), change, size)));
                }
            }
        }
        let mut faults = Vec::new();
        for (mode, m, (what, change), (w, h)) in cases {
            let rows = m.aux_values.len();
            let under_it = what == "notice" && mode == BigMeterMode::Off;
            if under_it || (what == "overload" && rows == 0) {
                continue;
            }
            let mut window = Window::big(m, mode, 1500.0, 900.0);
            for layout in window.app.settings.layouts.all_mut() {
                layout.set_shown(Panel::Graph, false);
                layout.set_shown(Panel::Recording, false);
            }
            range(&mut window, false);
            window.at_least(w, h);
            let mut seen = Vec::new();
            for on in [true, false, true, false] {
                change(&mut window, on);
                window.frames(3);
                let value = window.inks.iter().find(|ink| ink.text == "13.50");
                seen.push((value.map(|ink| ink.size), window.app.pins.all_shown));
            }
            if seen.iter().any(|s| *s != seen[0]) {
                faults.push(format!("{mode:?} {rows} {what} {w}x{h}: {seen:?}"));
            }
        }
        assert!(faults.is_empty(), "{faults:#?}");
    }

    /// Room is held for what may come back, not for the unit of a Scale taken
    /// off, a language or a density left again.
    #[test]
    fn what_is_undone_leaves_no_room_behind() {
        use dmm_lib::transform::Transform;
        let scale = |window: &mut Window, on: bool| {
            let unit = on.then(|| "Ohm per square metre".to_owned());
            window.app.transform = Transform::linear(if on { 2.0 } else { 1.0 }, 0.0, unit.clone());
            let m = window.app.last_measurement.as_mut().unwrap();
            m.unit = unit.map_or("W".into(), Into::into);
        };
        let density = |window: &mut Window, on: bool| {
            let picked = if on { Density::Touch } else { Density::Compact };
            window.app.settings.density = Some(picked);
            window.app.apply_density(&window.ctx);
        };
        let language = |window: &mut Window, on: bool| {
            let language = if on { "fr" } else { "en-US" };
            window.app.l10n = crate::l10n::startup(language).into();
        };
        type Change<'a> = (&'a str, &'a dyn Fn(&mut Window, bool));
        let changes: [Change<'_>; 3] = [
            ("scale", &scale),
            ("density", &density),
            ("language", &language),
        ];
        for mode in [BigMeterMode::Off, BigMeterMode::Full, BigMeterMode::Minimal] {
            for (what, change) in changes {
                if what == "language" && mode == BigMeterMode::Minimal {
                    // Nothing in it is translated.
                    continue;
                }
                let mut window = Window::big(few(&[]), mode, 900.0, 700.0);
                change(&mut window, false);
                window.settle();
                let before = window.texts.clone();
                change(&mut window, true);
                window.settle();
                assert_ne!(window.texts, before, "{mode:?}: {what}");
                change(&mut window, false);
                window.settle();
                assert_eq!(window.texts, before, "{mode:?}: {what} undone");
            }
        }
    }

    /// In minimal mode a folded value that warns is named in the corner, over
    /// nothing that is drawn, and moves nothing as it comes and goes.
    #[test]
    fn a_folded_warning_stands_in_the_corner_of_the_minimal_mode() {
        let corner = |window: &Window| {
            let mut nodes = window.nodes.iter().map(|(_, n)| n);
            let node = nodes.find(|n| {
                let text = n.value().unwrap_or_default();
                let named = text.ends_with("OL") || text.ends_with("FAIL");
                named && n.role() == Role::Label && !text.starts_with(' ')
            });
            node.map(|n| (n.value().unwrap().to_owned(), to_rect(n.bounds().unwrap())))
        };
        let mut window = Window::big(power(), BigMeterMode::Minimal, 300.0, 300.0);
        let mut sizes = Vec::new();
        for w in (120..360).step_by(60).chain((360..1300).step_by(180)) {
            for h in (80..320).step_by(40) {
                sizes.push(vec2(w as f32, h as f32));
            }
        }
        let mut missing = Vec::new();
        for size in sizes {
            window.app.pins.all_shown = false;
            window.size = size;
            window.show(power());
            // Some of its rows can be scrolled out of view. No window gets
            // smaller than the least.
            if window.shown().rows.is_none() || window.least().max(size) != size {
                continue;
            }
            assert_eq!(corner(&window), None);
            let before = window.texts.clone();
            let mut ol = power();
            ol.aux_values[11].value = MeasuredValue::Overload;
            window.show(ol);
            let mut now = window.texts.clone();
            match corner(&window) {
                None => missing.push(size),
                Some((name, rect)) => {
                    assert_eq!(name, "DC V OL");
                    let (text, _) = now.remove(
                        now.iter()
                            .position(|(t, _)| name.contains(&**t) && t.contains("OL"))
                            .unwrap(),
                    );
                    assert!(text == name || text == "OL", "{size:?}: {text}");
                    let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                    assert!(screen.contains_rect(rect), "{size:?}: {rect:?}");
                    let view = window.view();
                    assert!(
                        view.is_none_or(|view| !view.intersects(rect)),
                        "{size:?}: {rect:?} over {view:?}"
                    );
                }
            }
            assert_eq!(now, before, "{size:?}: it moved the reading");
        }
        assert_eq!(missing, []);
        let mut two = power();
        two.aux_values[11].value = MeasuredValue::Overload;
        two.aux_values[12].value = MeasuredValue::Overload;
        window.show(two);
        window.resize(462.0, 250.0);
        assert_eq!(corner(&window).unwrap().0, "DC V OL · AC V OL");

        let mut comp = few(&["COMP", "High"]);
        comp.aux_values[0].value = MeasuredValue::Verdict { pass: false };
        comp.aux_values[0].display_raw = None;
        window.show(comp);
        assert_eq!(corner(&window), None, "in its own row");
        window.app.choose_pins(Some(vec![false, true]));
        window.settle();
        assert_eq!(corner(&window).unwrap().0, "COMP FAIL");
    }

    /// The button of the big meter stands in the corner, whatever the rows
    /// beside it leave.
    #[test]
    fn the_big_meter_s_button_stands_in_the_corner() {
        let six = &POWER.map(|(label, ..)| label)[..6];
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for pinned in [&[][..], &["Voltage"], &["Voltage", "PF"], six] {
                let mut window = Window::big(power(), mode, 600.0, 400.0);
                window.pin(pinned);
                for (w, h) in [(300, 300), (800, 420), (1280, 668), (1300, 300), (420, 900)] {
                    window.resize(w as f32, h as f32);
                    let button = node_rect(&window.nodes, |n| {
                        let does = n.label().unwrap_or_default();
                        does.starts_with("Show the reading alone") || does.starts_with("Return to")
                    });
                    let off = window.size.to_pos2() - button.unwrap().right_bottom();
                    assert!(
                        off.max_elem() < 12.0,
                        "{mode:?} {pinned:?} {w}x{h}: {off:?}"
                    );
                }
            }
        }
    }

    /// What a screen reader is told.
    impl Window {
        /// Every item it can read, in the order it meets them.
        fn readable(&self) -> Vec<(NodeId, &Node)> {
            let mut found = Vec::new();
            let mut next = vec![egui::accesskit_root_id().accesskit_id()];
            while let Some(id) = next.pop() {
                let Some((_, node)) = self.nodes.iter().find(|(of, _)| *of == id) else {
                    continue;
                };
                if !node.is_hidden() {
                    found.push((id, node));
                    next.extend(node.children().iter().rev());
                }
            }
            found
        }

        fn spoken(&self) -> &str {
            let id = crate::a11y::reading_region_id().accesskit_id();
            let (_, node) = self.nodes.iter().find(|(of, _)| *of == id).unwrap();
            node.value().unwrap()
        }

        /// The rows it can read one by one, with their ids.
        fn items(&self) -> Vec<(NodeId, &str)> {
            let m = self.app.last_measurement.as_ref().unwrap();
            let ids: Vec<NodeId> = m
                .aux_values
                .iter()
                .map(|aux| egui::Id::unique(("sub_value", &aux.label)).accesskit_id())
                .collect();
            let readable = self.readable().into_iter();
            let items = readable.filter(|(id, _)| ids.contains(id));
            items
                .inspect(|(_, node)| {
                    assert_eq!(node.role(), Role::Label);
                    assert_eq!(node.live(), Some(egui::accesskit::Live::Off));
                    assert!(!node.supports_action(egui::accesskit::Action::Focus));
                    assert!(to_rect(node.bounds().unwrap()).is_positive());
                })
                .map(|(id, node)| (id, node.value().unwrap()))
                .collect()
        }

        fn item_texts(&self) -> Vec<&str> {
            self.items().into_iter().map(|(_, text)| text).collect()
        }

        /// One frame of `m`, a second after the last.
        fn next(&mut self, m: &Measurement) -> &str {
            self.app.last_measurement = Some(m.clone());
            self.frame(vec![]);
            self.spoken()
        }

        fn pin(&mut self, pinned: &[&str]) {
            let m = self.app.last_measurement.as_ref().unwrap();
            let on = labels(m).iter().map(|l| pinned.contains(l)).collect();
            self.app.choose_pins(Some(on));
            self.settle();
        }
    }

    /// Everywhere the reading can be drawn, unfolded where it can be.
    fn everywhere(window: &mut Window, mut check: impl FnMut(&Window, &str)) {
        for big in [BigMeterMode::Off, BigMeterMode::Full, BigMeterMode::Minimal] {
            window.app.big_meter_mode = big;
            for (w, h) in [(1280.0, 800.0), (462.0, 700.0), (800.0, 150.0)] {
                for unfold in [false, true] {
                    window.app.unfold(unfold);
                    window.resize(w, h);
                    check(window, &format!("{big:?} {w}x{h}, unfolded: {unfold}"));
                }
            }
        }
        window.app.unfold(false);
        window.app.big_meter_mode = BigMeterMode::Off;
    }

    const MAIN: &str = "13.50 watts, AC+DC Power";
    const FIRST: &str = "Voltage 229.53 volts, Current 142.71 milliamperes, \
                         Energy 23.665 watt-hours over 40 minutes 12 seconds, PF 0.412";

    /// The pinned values are said with the reading, the same in every window,
    /// and each row drawn beyond them is an item of its own: no value is read
    /// twice, and none that is drawn is out of reach.
    #[test]
    fn the_speech_follows_the_pins_and_not_the_window() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        let mut no_main = power();
        no_main.value = MeasuredValue::Absent;
        for (m, pinned, want, said) in [
            (power(), None, format!("{MAIN}, {FIRST}"), 4),
            (
                power(),
                Some(vec!["Frequency", "DC V"]),
                format!("{MAIN}, Frequency 50.1 hertz, DC V 1.39 volts"),
                2,
            ),
            (power(), Some(vec![]), MAIN.to_owned(), 0),
            (
                no_main.clone(),
                Some(vec!["PF"]),
                "AC+DC Power, PF 0.412".to_owned(),
                1,
            ),
        ] {
            window.show(m);
            window.app.choose_pins(None);
            if let Some(pinned) = &pinned {
                window.pin(pinned);
            }
            let mut counts = Vec::new();
            everywhere(&mut window, |window, case| {
                assert_eq!(window.spoken(), want, "{pinned:?}, {case}");
                // Scrolled out of view included.
                let shown = window.shown().rows;
                let shown = shown.or(window.app.last_measurement.clone()).unwrap();
                let drawn = labels(&shown);
                let items = window.item_texts();
                assert_eq!(items.len(), drawn.len().max(said) - said, "{case}");
                let readable = window.readable();
                let texts = readable.iter().filter_map(|(_, node)| node.value());
                let texts: Vec<&str> = texts.collect();
                for label in drawn {
                    let start = format!("{label} ");
                    let own = items.iter().filter(|text| text.starts_with(&start)).count();
                    let with_the_reading = want.contains(&format!(", {start}"));
                    assert_eq!(own + usize::from(with_the_reading), 1, "{label}, {case}");
                    let twice = texts.iter().filter(|text| text.starts_with(&start)).count();
                    assert_eq!(twice, own, "{label}, {case}");
                }
                counts.push(items.len());
            });
            assert!(
                counts.contains(&0) && counts.contains(&(15 - said)),
                "{counts:?}"
            );
        }

        // With nothing else to say, all of them, as they are all drawn.
        window.show(no_main);
        window.pin(&[]);
        everywhere(&mut window, |window, case| {
            let spoken = window.spoken();
            assert!(
                spoken.starts_with(&format!("AC+DC Power, {FIRST}")),
                "{case}"
            );
            assert!(spoken.ends_with("AC A 142.64 milliamperes"), "{case}");
            assert_eq!(window.item_texts(), [""; 0], "{case}");
        });
    }

    /// Five and fewer are all said until the user chooses, and so is the Raw
    /// a Scale adds to them; to more, it is one more that is not.
    #[test]
    fn a_few_values_are_all_said_with_the_raw_of_a_scale() {
        let raw = |mut m: Measurement| {
            m.aux_values.push(aux(RAW_LABEL, "1.35", "V"));
            m
        };
        let mut window = Window::new(few(&["A", "B"]), 1280.0, 800.0);
        let five = ["A", "B", "C", "D", "E"];
        for (m, said) in [
            (few(&five[..1]), 1),
            (few(&five[..2]), 2),
            (few(&five), 5),
            (raw(few(&five[..1])), 2),
            (raw(few(&five)), 6),
        ] {
            window.show(m);
            everywhere(&mut window, |window, case| {
                assert_eq!(window.spoken().split(", ").count(), 2 + said, "{case}");
                assert_eq!(window.item_texts(), [""; 0], "{case}");
            });
        }
        window.resize(1280.0, 800.0);
        window.show(raw(power()));
        assert_eq!(window.spoken(), format!("{MAIN}, {FIRST}"));
        assert_eq!(window.item_texts().last(), Some(&"Raw 1.35 volts"));
        window.pin(&["PF", RAW_LABEL]);
        assert_eq!(window.spoken(), format!("{MAIN}, PF 0.412, Raw 1.35 volts"));
        assert_eq!(window.item_texts(), [""; 0], "folded");

        // Unpinned, it stays so beside another set of values.
        window.show(raw(few(&five[..2])));
        window.pin(&["A", "B"]);
        window.show(raw(few(&["C", "D"])));
        assert_eq!(window.spoken().split(", ").count(), 2 + 2);
    }

    /// A value not said with the reading never has it announced, nor uses up
    /// the interval of one that is.
    #[test]
    fn an_unpinned_value_announces_nothing() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        let before = window.spoken().to_owned();
        let mut m = power();
        for i in 0..20 {
            m.aux_values[11] = aux(
                "DC V",
                &format!("{i}.39"),
                if i % 2 == 0 { "V" } else { "mV" },
            );
            m.aux_values[7].elapsed_secs = Some(Elapsed::Over(2413 + i));
            m.aux_values[6].value = if i % 3 == 0 {
                MeasuredValue::Absent
            } else {
                MeasuredValue::Normal(50.0)
            };
            assert_eq!(window.next(&m), before);
        }
        m.aux_values[0] = aux("Voltage", "230.01", "V");
        assert!(window.next(&m).contains("Voltage 230.01 volts"));
    }

    /// An unpinned value over range, or a comparison that fails, is said by
    /// name for as long as it lasts. Its start and its end wait for the
    /// interval, so one that ends within it is never heard, and nothing that
    /// changes meanwhile is news.
    #[test]
    fn an_unpinned_warning_is_said_while_it_lasts() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        let quiet = format!("{MAIN}, {FIRST}");
        let ol = |i: usize| {
            let mut m = power();
            m.aux_values[i].value = MeasuredValue::Overload;
            m
        };
        // Something said, which starts an interval.
        let mut m = power();
        m.aux_values[3] = aux("PF", "0.500", NO_UNIT);
        window.next(&m);
        assert!(window.spoken().ends_with("PF 0.500"));
        for m in [&ol(11), &power(), &ol(11), &power()] {
            assert!(window.next(m).ends_with("PF 0.500"), "within the interval");
        }
        assert_eq!(window.next(&ol(11)), format!("{quiet}, DC volts overload"));
        for m in [&power(), &ol(11), &power(), &ol(11)] {
            assert!(window.next(m).ends_with("DC volts overload"));
        }
        // Lasting, with its unit and its time going on changing.
        let mut m = ol(7);
        window.show(m.clone());
        let lasting = format!("{quiet}, Apparent energy overload");
        assert_eq!(window.spoken(), lasting);
        for i in 0..12 {
            m.aux_values[7].elapsed_secs = Some(Elapsed::Over(2413 + i));
            m.aux_values[7].unit = if i % 2 == 0 { "VAh" } else { "mVAh" }.into();
            assert_eq!(window.next(&m), lasting);
        }
        assert_eq!(
            window.next(&power()),
            quiet,
            "its end, as none was said since"
        );
        // One that is pinned is said once, in its place.
        window.show(ol(0));
        assert_eq!(window.spoken().matches("overload").count(), 1);
        // Everywhere, the corner of the minimal mode included.
        window.pin(&[]);
        window.show(ol(11));
        everywhere(&mut window, |window, case| {
            assert_eq!(
                window.spoken(),
                format!("{MAIN}, DC volts overload"),
                "{case}"
            );
            let readable = window.readable();
            let bare = readable
                .iter()
                .filter(|(_, n)| n.value() == Some("DC V OL"));
            assert_eq!(bare.count(), 0, "{case}");
        });

        let mut comp = few(&["COMP", "High"]);
        comp.aux_values[0] = AuxValue {
            value: MeasuredValue::Verdict { pass: false },
            unit: NO_UNIT.into(),
            display_raw: None,
            ..aux("COMP", "0", "")
        };
        window.show(comp.clone());
        window.pin(&["High"]);
        assert!(
            window
                .spoken()
                .ends_with("volts DC, COMP FAIL, High 1.25 volts")
        );
        comp.aux_values[0].value = MeasuredValue::Verdict { pass: true };
        window.show(comp);
        assert!(window.spoken().ends_with("volts DC, High 1.25 volts"));
    }

    /// Ticking values, though the reading has been the same for long, leaves
    /// the screen reader to say the tick: the reading follows once, an
    /// interval after the last.
    #[test]
    fn a_change_of_pins_is_said_once_after_an_interval() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        window.settle();
        window.click(PINS);
        let before = window.spoken().to_owned();
        let tick = |window: &mut Window, name: &str| {
            let at = node_rect(&window.nodes, |n| n.label() == Some(name)).unwrap();
            for events in click_frames(at.center(), egui::PointerButton::Primary) {
                window.frame(events);
            }
        };
        for name in ["PF", "Frequency"] {
            tick(&mut window, name);
            for _ in 0..4 {
                assert_eq!(window.next(&power()), before, "{name}");
            }
        }
        for _ in 0..2 {
            window.next(&power());
        }
        let after = format!(
            "{}, Frequency 50.1 hertz",
            before.strip_suffix(", PF 0.412").unwrap()
        );
        assert_eq!(window.spoken(), after);
    }

    /// The items are where the rows are, between the mode line and the fold
    /// line, and one keeps its id while its value and unit change and while
    /// the meter leaves it out. Its text changes at the reading's pace.
    #[test]
    fn a_row_keeps_its_item() {
        let mut window = Window::new(power(), 462.0, 700.0);
        list_choices(&mut window);
        assert_eq!(window.item_texts(), [""; 0]);
        window.click(MORE);
        assert_eq!(
            window.item_texts(),
            [
                "Apparent power 32.76 volt-amperes",
                "Reactive power 29.85 vars",
                "Frequency 50.1 hertz",
                "Apparent energy 31.994 volt-ampere-hours over 40 minutes 12 seconds",
                "Burden voltage 0.071 volts",
                "DC power 0.01 watts",
                "AC power 13.49 watts",
                "DC V 1.39 volts",
                "AC V 229.53 volts",
                "DC A 4.28 milliamperes",
                "AC A 142.64 milliamperes",
            ]
        );
        let ids = |window: &Window| -> Vec<NodeId> {
            window.items().into_iter().map(|(id, _)| id).collect()
        };
        let before = ids(&window);
        let readable: Vec<NodeId> = window.readable().into_iter().map(|(id, _)| id).collect();
        let place = |id: NodeId| readable.iter().position(|of| *of == id).unwrap();
        let named = |name: &str| {
            let mut nodes = window.nodes.iter();
            nodes.find(|(_, n)| n.label() == Some(name)).unwrap().0
        };
        let mut order = vec![
            place(crate::a11y::reading_region_id().accesskit_id()),
            place(named("Mode")),
            place(named("Range")),
        ];
        order.extend(before.iter().map(|id| place(*id)));
        order.extend([place(named(FEWER)), place(named(PINS))]);
        assert!(order.is_sorted(), "{order:?}");

        let mut m = window.app.last_measurement.clone().unwrap();
        m.aux_values[6].value = MeasuredValue::Absent;
        m.aux_values[6].display_raw = None;
        m.aux_values[9] = aux("DC power", "10.5", "mW");
        m.aux_values[11].value = MeasuredValue::Overload;
        window.next(&m);
        window.settle();
        assert_eq!(ids(&window), before);
        let texts = window.item_texts();
        assert_eq!(texts[2], "Frequency no reading (---)");
        assert_eq!(texts[5], "DC power 10.5 milliwatts");
        assert_eq!(texts[7], "DC volts overload");
        m.aux_values[6] = aux("Frequency", "50.2", "Hz");
        for _ in 0..3 {
            m.aux_values[9] = aux("DC power", "11.5", "mW");
            window.next(&m);
        }
        let texts = window.item_texts();
        assert_eq!(texts[2], "Frequency 50.2 hertz", "the same for long before");
        assert_eq!(ids(&window), before);
        m.aux_values[6] = aux("Frequency", "50.3", "Hz");
        window.next(&m);
        assert_eq!(window.item_texts()[2], "Frequency 50.2 hertz", "paced");
        window.settle();
        assert_eq!(window.item_texts()[2], "Frequency 50.3 hertz");
        window.click(FEWER);
        assert_eq!(window.item_texts(), [""; 0]);
    }

    /// The screen reader settings hold as without pins, and no item is ever
    /// live or a Tab stop.
    #[test]
    fn the_screen_reader_settings_leave_the_items_alone() {
        use egui::accesskit::Live;
        for (every, focus_only) in [(None, false), (Some(5), true), (None, true)] {
            let mut window = Window::new(power(), 1280.0, 800.0);
            window.app.settings.announce_interval_secs = every;
            window.app.settings.announce_only_focused = focus_only;
            let mut m = power();
            m.aux_values[0] = aux("Voltage", "230.01", "V");
            window.show(m);
            assert!(window.spoken().contains("Voltage 230.01 volts"));
            assert_eq!(window.items().len(), 11);
            let mut live = window
                .nodes
                .iter()
                .filter(|(_, n)| n.live() == Some(Live::Polite));
            assert!(live.next().is_none(), "{every:?}, {focus_only}");
            let items: Vec<NodeId> = window.items().into_iter().map(|(id, _)| id).collect();
            let mut stops = Vec::new();
            for _ in 0..60 {
                window.key(Key::Tab);
                stops.extend(window.focus);
            }
            assert!(!stops.iter().any(|id| items.contains(id)));
            let reading = crate::a11y::reading_region_id().accesskit_id();
            assert_eq!(stops.contains(&reading), focus_only, "{every:?}");
        }
    }

    /// The names are the language's, in the meter's order.
    #[test]
    fn the_pinned_values_are_said_in_french() {
        let mut window = Window::new(power(), 1280.0, 800.0);
        window.app.l10n = std::sync::Arc::new(dmm_shared::l10n::Localizer::new(
            dmm_shared::l10n::find("fr").expect("French ships"),
            &crate::l10n::resources(),
            &dmm_shared::l10n::Options::default(),
        ));
        window.pin(&["Frequency", "Current"]);
        assert_eq!(
            window.spoken(),
            "13.50 watts, AC+DC Power, Courant 142.71 milliampères, \
             Fréquence 50.1 hertz"
        );
        window.app.unfold(true);
        window.settle();
        assert_eq!(window.item_texts()[0], "Tension 229.53 volts");
    }

    const VIEW: &str = "Sub-values, scroll with the arrow keys";
    const LEAVE: &str = "Return to the normal multi-panel layout (Ctrl+B)";
    const MINIMAL: &str = "Show the reading alone, without its buttons (Ctrl+B)";

    impl Window {
        /// The big meter with the first `rows` of the fifteen sub-values, at
        /// least as large as the window may be, all of them drawn.
        fn every_row(rows: usize, mode: BigMeterMode, density: Density) -> Self {
            let mut m = power();
            m.aux_values.truncate(rows);
            let mut window = Window::new(m, 480.0, 480.0);
            window.app.settings.density = Some(density);
            crate::app::appearance::install_styles(&window.ctx, density, 1.0);
            window.app.big_meter_mode = mode;
            window.app.choose_pins(Some(vec![true; rows]));
            window.fit(window.size);
            window
        }

        /// The smallest size the app lets the window have.
        fn least(&self) -> Vec2 {
            self.app.applied.min_size.unwrap().0
        }

        /// As [`resize`](Self::resize), until two frames draw the same.
        fn fit(&mut self, size: Vec2) {
            self.size = size;
            for _ in 0..6 {
                let before = std::mem::take(&mut self.texts);
                self.frame(vec![]);
                if self.texts == before {
                    break;
                }
            }
        }

        /// The size asked for, or the least the app lets the window have.
        fn at_least(&mut self, width: f32, height: f32) {
            // The buttons can wrap onto another line in a narrower window.
            for _ in 0..5 {
                let size = vec2(width, height).max(self.least());
                if size == self.size {
                    break;
                }
                self.fit(size);
            }
            assert_eq!(self.size, self.size.max(self.least()), "{width}x{height}");
        }

        /// The view the sub-values scroll in, where they do.
        fn view(&self) -> Option<Rect> {
            Some(to_rect(self.node(VIEW)?.bounds()?))
        }

        fn ink(&self, text: &str) -> Option<&Ink> {
            self.inks.iter().find(|ink| ink.text == text)
        }

        fn value_size(&self) -> f32 {
            self.inks.iter().map(|ink| ink.size).fold(0.0, f32::max)
        }

        /// The sub-values whose names can be read whole now.
        fn in_view(&self) -> Vec<&'static str> {
            let whole = |ink: &Ink| ink.clip.expand(0.5).contains_rect(ink.rect);
            let rows = POWER.iter().map(|(label, ..)| *label);
            rows.filter(|label| self.ink(label).is_some_and(whole))
                .collect()
        }

        fn events(&mut self, events: Vec<egui::Event>) {
            self.frame(events);
            for _ in 0..3 {
                self.frame(vec![]);
            }
        }

        fn wheel(&mut self, at: egui::Pos2, down: f32) {
            self.events(vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -down),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            // Before a hover shows up.
            self.events(vec![egui::Event::PointerGone]);
        }

        /// A screen reader's action on one of its items.
        fn action(
            &mut self,
            action: egui::accesskit::Action,
            target_node: egui::accesskit::NodeId,
        ) {
            let request = egui::accesskit::ActionRequest {
                action,
                target_tree: egui::accesskit::TreeId::ROOT,
                target_node,
                data: None,
            };
            self.events(vec![egui::Event::AccessKitActionRequest(request)]);
        }

        fn focus_view(&mut self) {
            let mut nodes = self.nodes.iter();
            let view = nodes.find(|(_, n)| n.label() == Some(VIEW)).unwrap().0;
            self.action(egui::accesskit::Action::Focus, view);
            assert_eq!(self.focused(), Some(VIEW));
        }

        /// What is wrong with what is drawn: a text under 11 pt, out of the
        /// window or cut off but by the view, or over another or the button.
        fn faults(&self) -> Vec<String> {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, self.size).expand(0.5);
            let (view, mut faults) = (self.view(), Vec::new());
            let button = self.node(LEAVE).or_else(|| self.node(MINIMAL));
            let button = button.map(|n| to_rect(n.bounds().unwrap()));
            for (i, ink) in self.inks.iter().enumerate() {
                let Ink { text, size, .. } = ink;
                let seen = ink.seen();
                if !seen.is_positive() {
                    continue;
                }
                if *size < 10.99 {
                    faults.push(format!("{text} at {size}"));
                }
                // A row the view ends in the middle of is cut, by its edges.
                let scrolls = view.is_some_and(|v| ink.clip.height() < v.height() + 1.0);
                if !scrolls && !ink.clip.expand(0.5).contains_rect(ink.rect)
                    || !screen.contains_rect(seen)
                {
                    faults.push(format!("{text} cut off"));
                }
                // The chips run up to the button in the big meter with buttons.
                let button = button.filter(|_| !["Scale", "Alarm"].contains(&&**text));
                if button.is_some_and(|b| b.shrink(2.5).intersects(seen) && !b.contains_rect(seen))
                {
                    faults.push(format!("{text} over the button"));
                }
                for other in &self.inks[i + 1..] {
                    let chip = other.text == "Alarm" || text == "Alarm";
                    if !chip && other.seen().shrink(0.6).intersects(seen.shrink(0.6)) {
                        faults.push(format!("{text} over {}", other.text));
                    }
                }
            }
            if let (Some(view), Some(button)) = (view, button)
                && view.shrink(0.5).intersects(button)
            {
                faults.push(format!("the view {view:?} over the button {button:?}"));
            }
            faults
        }
    }

    /// From the smallest window up, whatever is drawn is whole and readable,
    /// and the sub-values scroll from the first to the last; one that fits all
    /// of them has no view to scroll.
    #[test]
    fn every_window_holds_the_reading() {
        let mut scrolled = [0, 0];
        for (i, mode) in [BigMeterMode::Full, BigMeterMode::Minimal]
            .into_iter()
            .enumerate()
        {
            // How many the meter sends, how many of them are pinned, and
            // whether the others are unfolded.
            for (sent, pinned, unfolded, density) in [
                (3, 3, false, Density::Compact),
                (15, 4, true, Density::Compact),
                (15, 15, false, Density::Touch),
            ] {
                let mut window = Window::every_row(sent, mode, density);
                let pins = (0..sent).map(|i| i < pinned).collect();
                window.app.choose_pins(Some(pins));
                window.app.unfold(unfolded);
                window.fit(window.size);
                let full = mode == BigMeterMode::Full;
                let rows = if unfolded && full { sent } else { pinned };
                for (w, h) in [(0.0, 0.0), (480.0, 0.0), (480.0, 280.0), (1288.0, 0.0)] {
                    window.at_least(w, h);
                    let case = format!("{mode:?} {density:?} {rows} of {sent}, {}", window.size);
                    assert_eq!(window.faults(), [""; 0], "{case}");
                    let shown = window.in_view();
                    assert_eq!(shown.first(), Some(&"Voltage"), "{case}");
                    if window.view().is_none() {
                        assert_eq!(shown.len(), rows, "{case}");
                        continue;
                    }
                    scrolled[i] += 1;
                    let at_rest = window.texts.clone();
                    window.focus_view();
                    // Every row in the smallest window, and the last in others.
                    let mut seen = shown;
                    for _ in 0..rows {
                        let before = window.texts.clone();
                        window.key(if w == 0.0 { Key::PageDown } else { Key::End });
                        if window.texts == before {
                            break;
                        }
                        seen.extend(window.in_view());
                        assert_eq!(window.faults(), [""; 0], "{case}, scrolled");
                    }
                    assert_ne!(window.texts, at_rest, "{case}: nothing to scroll");
                    if w == 0.0 {
                        let missing = POWER[..rows].iter().filter(|(l, ..)| !seen.contains(l));
                        assert_eq!(missing.count(), 0, "{case}: {seen:?}");
                    }
                    window.key(Key::Home);
                }
            }
        }
        assert!(scrolled.iter().all(|n| *n >= 4), "{scrolled:?}");
    }

    /// From the least height up, one pixel after another where the rows stop
    /// scrolling: what is drawn stays from frame to frame whatever the values
    /// do, and the value does not shrink as the window grows but by what the
    /// measured ratios may settle apart.
    #[test]
    fn the_rows_scroll_or_not_at_any_size_and_never_in_turn() {
        for (mode, w, heights) in [
            (BigMeterMode::Minimal, 300.0, 61..230),
            (BigMeterMode::Minimal, 640.0, 48..140),
            (BigMeterMode::Full, 360.0, 150..530),
        ] {
            let mut window = Window::every_row(15, mode, Density::Compact);
            let mut look = |h: usize| {
                window.fit(vec2(w, h as f32));
                let now = (window.view().is_some(), window.value_size());
                let mut m = power();
                m.aux_values[1].value =
                    [MeasuredValue::Overload, MeasuredValue::Absent][h % 2].clone();
                window.app.last_measurement = Some(m);
                window.frame(vec![]);
                let next = (window.view().is_some(), window.value_size());
                assert_eq!(next, now, "{mode:?} {w}x{h}");
                // The button in the corner takes room once there is one.
                let button = window.node(LEAVE).or_else(|| window.node(MINIMAL));
                (now, button.is_some())
            };
            let coarse: Vec<usize> = heights.step_by(20).collect();
            let seen: Vec<_> = coarse.iter().map(|h| look(*h)).collect();
            let turns: Vec<usize> = (1..seen.len())
                .filter(|i| seen[*i].0.0 != seen[i - 1].0.0)
                .collect();
            let [turn] = turns[..] else {
                panic!("{mode:?} {w}: {turns:?} of {seen:?}");
            };
            let fine: Vec<_> = (coarse[turn - 1]..=coarse[turn]).map(&mut look).collect();
            for steps in [seen, fine] {
                for pair in steps.windows(2) {
                    let [((scrolls, size), button), ((later, grown), _)] = pair else {
                        unreachable!()
                    };
                    assert!(*scrolls || !later, "{mode:?} {w}: {steps:?}");
                    assert!(
                        !button || *grown >= size * 0.95,
                        "{mode:?} {w}: {size} to {grown}"
                    );
                }
            }
        }
    }

    /// The smallest window goes by what it shows in that very frame: not by
    /// the mode before, nor by a reading that is gone.
    #[test]
    fn the_smallest_window_is_that_of_what_is_shown() {
        let mut window = Window::every_row(15, BigMeterMode::Full, Density::Compact);
        window.at_least(0.0, 0.0);
        let full = window.least();
        window.app.big_meter_mode = BigMeterMode::Minimal;
        window.frame(vec![]);
        let minimal = window.least();
        window.settle();
        assert_eq!(window.least(), minimal, "from {full}");
        window.app.last_measurement = None;
        window.settle();
        let none = window.least();
        assert!(
            none.x < minimal.x && none.y <= minimal.y,
            "{none} {minimal}"
        );
    }

    /// The smallest window is one size for a mode however large the window was
    /// and whatever the values and badges do, and the value, the mode line and
    /// a row are whole in it.
    #[test]
    fn the_smallest_window_is_one_size_and_shows_a_row() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for rows in [3, 15] {
                let mut window = Window::every_row(rows, mode, Density::Compact);
                window.at_least(0.0, 0.0);
                let least = window.size;
                for start in [(420.0, 700.0), (600.0, 0.0), (1288.0, 860.0)] {
                    window.at_least(start.0, start.1);
                    // By its bottom edge, then by a corner.
                    window.at_least(start.0, 0.0);
                    window.at_least(0.0, 0.0);
                    assert_eq!(window.size, least, "{mode:?} {rows} rows from {start:?}");
                }
                assert_eq!(window.faults(), [""; 0], "{mode:?} {rows} rows at {least}");
                for text in ["13.50", "AC+DC Power", "Voltage"] {
                    assert!(window.ink(text).is_some(), "{rows} rows: no {text}");
                }
                for i in 0..4 {
                    let mut m = window.app.last_measurement.clone().unwrap();
                    m.value = [MeasuredValue::Overload, MeasuredValue::Normal(1.0)][i % 2].clone();
                    m.aux_values[0].value =
                        [MeasuredValue::Absent, MeasuredValue::Normal(2.0)][i % 2].clone();
                    m.flags.hold = i % 2 == 0;
                    window.app.last_measurement = Some(m);
                    let before = window.size;
                    window.fit(before);
                    window.at_least(before.x, before.y);
                    if i > 1 {
                        assert_eq!(window.size, before, "{mode:?} {rows}, change {i}");
                    }
                }
            }
        }
    }

    /// A window with all of the reading in it at a size to read is never made
    /// larger, however low and wide or narrow and tall.
    #[test]
    fn a_window_that_shows_it_all_is_not_grown() {
        for (mode, density, rows, w, h) in [
            (BigMeterMode::Full, Density::Compact, 3, 640.0, 100.0),
            (BigMeterMode::Full, Density::Compact, 6, 1040.0, 100.0),
            (BigMeterMode::Full, Density::Touch, 3, 720.0, 120.0),
            (BigMeterMode::Minimal, Density::Compact, 3, 160.0, 140.0),
            (BigMeterMode::Minimal, Density::Compact, 6, 600.0, 60.0),
            (BigMeterMode::Minimal, Density::Compact, 15, 1040.0, 60.0),
        ] {
            let mut window = Window::every_row(rows, mode, density);
            // As in a window just opened.
            window.app.big_meter = Default::default();
            window.size = vec2(w, h);
            window.frame(vec![]);
            let case = format!("{mode:?} {density:?} {rows} rows, {w}x{h}");
            for _ in 0..4 {
                window.frame(vec![]);
                assert_eq!(window.size.max(window.least()), window.size, "{case}");
            }
            assert_eq!(window.faults(), [""; 0], "{case}");
            assert_eq!(window.in_view().len(), rows, "{case}");
        }
    }

    /// With dropdowns for the mode and the range too, whose labels fold where
    /// they do not fit.
    #[test]
    fn the_smallest_window_holds_the_dropdowns() {
        for density in [Density::Compact, Density::Touch] {
            for rows in [2, 3] {
                let mut window = Window::every_row(rows, BigMeterMode::Minimal, density);
                let mut m = window.app.last_measurement.clone().unwrap();
                (m.mode, m.unit) = ("AC+DC V".into(), "V".into());
                // Its badge goes to a line of its own.
                m.flags.auto_range = true;
                window.show(m);
                window.app.choose_pins(Some(vec![true; rows]));
                list_choices(&mut window);
                window.at_least(0.0, 0.0);
                let case = format!("{density:?} {rows} rows, {}", window.size);
                assert_eq!(window.faults(), [""; 0], "{case}");
                for text in ["AC+DC V", "22V", "AUTO", "Voltage", "229.53"] {
                    let ink = window
                        .ink(text)
                        .unwrap_or_else(|| panic!("{case}: no {text}"));
                    assert!(ink.rect.height() < 13.0, "{case}: {text} folded");
                }
            }
        }
    }

    /// The view scrolls under a wheel, a finger and the keys, once Tab has
    /// come to it, and stays where it is as the values change; another mode or
    /// meter starts at the top.
    #[test]
    fn the_view_scrolls_by_wheel_finger_and_keys() {
        let mut window = Window::every_row(15, BigMeterMode::Minimal, Density::Compact);
        window.resize(200.0, 130.0);
        let first = window.in_view();
        assert_eq!(first[0], "Voltage");
        let view = window.view().unwrap();
        let spoken = window.spoken().to_owned();
        window.wheel(view.center(), 1e4);
        assert_eq!(window.in_view().last(), Some(&"AC A"));
        assert_eq!(
            window.spoken(),
            spoken,
            "what is said follows the pins alone"
        );

        let end = window.in_view();
        for unit in ["mW", "W", "mW"] {
            let mut m = power();
            m.unit = unit.into();
            m.value = MeasuredValue::Overload;
            window.show(m);
            assert_eq!(window.in_view(), end, "{unit}");
        }
        let mut other = power();
        other.mode = "AC Power".into();
        window.show(other);
        window.app.choose_pins(Some(vec![true; 15]));
        window.settle();
        assert_eq!(window.in_view()[0], "Voltage", "another mode");
        window.show(power());
        assert_eq!(window.in_view()[0], "Voltage", "and back");

        // egui lets go of the text under a finger once it has seen one.
        window.frame(finger_down(view.center()));
        window.events(finger_up(view.center()));
        let from = view.center() + vec2(0.0, 20.0);
        window.frame(finger_down(from));
        for step in 1..=5 {
            window.frame(vec![egui::Event::PointerMoved(
                from - vec2(0.0, 12.0 * step as f32),
            )]);
        }
        window.events(finger_up(from - vec2(0.0, 60.0)));
        assert_ne!(window.in_view().first(), Some(&"Voltage"), "a finger");

        window.key(Key::Tab);
        for _ in 0..4 {
            if window.focused() != Some(VIEW) {
                window.key(Key::Tab);
            }
        }
        assert_eq!(window.focused(), Some(VIEW));
        window.key(Key::Home);
        assert_eq!(window.in_view(), first);
        window.key(Key::ArrowDown);
        assert_eq!(window.in_view()[0], "Current");
        window.key(Key::ArrowUp);
        assert_eq!(window.in_view(), first);
        window.key(Key::PageDown);
        assert_eq!(window.in_view()[0], *first.last().unwrap());
        window.key(Key::End);
        assert_eq!(window.in_view(), end);
        assert_eq!(window.focused(), Some(VIEW), "the keys left the view");
        window.key(Key::Tab);
        assert_ne!(window.focused(), Some(VIEW), "Tab stayed");
        window.resize(900.0, 700.0);
        assert!(window.view().is_none());
    }

    /// The pin and the fold line stay in reach and work while the rows between
    /// them are scrolled, and a screen reader moving to a row out of view
    /// brings it in.
    #[test]
    fn the_controls_and_a_screen_reader_reach_past_the_view() {
        let mut window = Window::big(power(), BigMeterMode::Full, 420.0, 200.0);
        window.app.unfold(true);
        window.settle();
        let view = window.view().expect("unfolded in a low window");
        window.wheel(view.center(), 1e4);
        assert_eq!(window.in_view().last(), Some(&"AC A"));
        let said = |window: &Window| {
            let mut nodes = window.nodes.iter();
            nodes
                .find(|(_, n)| n.value().is_some_and(|v| v.starts_with("AC A 142.64")))
                .map(|(id, _)| *id)
        };
        window.wheel(view.center(), -1e4);
        let row = said(&window).expect("a row out of view keeps its item");
        assert!(!window.in_view().contains(&"AC A"));
        window.action(egui::accesskit::Action::ScrollIntoView, row);
        assert!(window.in_view().contains(&"AC A"), "{:?}", window.in_view());
        window.click(PINS);
        assert!(window.list_open());
        window.key(Key::Escape);
        window.click(FEWER);
        assert_eq!(window.drawn(), ["Voltage", "Current", "Energy", "PF"]);

        let mut window = Window::every_row(15, BigMeterMode::Full, Density::Compact);
        window.resize(440.0, 200.0);
        let view = window.view().unwrap();
        window.wheel(view.center(), 1e4);
        window.click(PINS);
        assert!(window.list_open(), "the bare pin");
    }

    /// A window shrunk under its smallest size, as it is until the app's
    /// demand reaches the desktop, is still drawn.
    #[test]
    fn a_window_under_the_smallest_is_drawn() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            let mut window = Window::every_row(15, mode, Density::Compact);
            for (w, h) in [(1.0, 1.0), (20.0, 20.0), (20.0, 700.0), (60.0, 45.0)] {
                window.size = vec2(w, h);
                window.frame(vec![]);
                window.frame(vec![]);
            }
        }
    }
}
