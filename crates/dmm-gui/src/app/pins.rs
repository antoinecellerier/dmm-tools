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
        if self.big_meter_shown() == BigMeterMode::Minimal {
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

    /// Whether the minimal mode draws any sub-value of the reading on screen.
    pub(super) fn minimal_has_rows(&self) -> bool {
        let m = self.last_measurement.as_ref();
        m.is_some_and(|m| match self.staying(m, false) {
            Some(pinned) => pinned.contains(&true),
            None => !m.aux_values.is_empty(),
        })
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
            listbox::values_width(ctx, names.iter().map(|name| &**name), 0.0),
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
        if self.big_meter_shown() == BigMeterMode::Minimal {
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
    pub(super) fn choose_pins(&mut self, pinned: Option<Vec<bool>>) {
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
        sign: 0.0,
        enabled: true,
    };
    listbox::value_row(ui, Role::CheckBox, name, &row)
}

#[cfg(test)]
mod tests;
