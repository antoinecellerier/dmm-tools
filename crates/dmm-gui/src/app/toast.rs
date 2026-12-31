//! The status toasts: the transient messages actions leave behind (export
//! result, a refused mode switch, "Recording stopped — buffer full", …),
//! stacked over the window's top-right corner with the newest on top.
//!
//! They float in an overlay [`egui::Area`] rather than sit in the top bar's
//! status row, so minimal mode — where there is no bar — shows them, a narrow
//! bar neither cuts them off nor wraps to hold them.
//!
//! Each message is a card of its own, with its own clock and close button,
//! so one arriving a second after another covers nothing. [`Toasts::push`]
//! keeps the stack honest: a repeat or a newer word from the same control
//! takes its card's place, and the stack is bounded by a count and by the
//! height it may cover. While the pointer is over the stack it holds still
//! (see [`Toasts::push`]), so the × under the pointer stays the one aimed at.

use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, RichText};
use std::time::{Duration, Instant};

use super::App;
use crate::a11y::{ResponseA11yExt, UiA11yExt};

/// How long a toast stays up unless the user closes it first.
const TOAST_DURATION: Duration = Duration::from_secs(8);

/// How long a caution stays up: it is longer to read, and nothing on screen
/// explains it.
const CAUTION_DURATION: Duration = Duration::from_secs(15);

/// Widest a toast box gets (logical points). Long export paths would
/// otherwise stretch it across the whole window.
const TOAST_MAX_WIDTH: f32 = 420.0;

/// Gap between the toast and the window edge, and between it and whatever it
/// is anchored under.
const TOAST_MARGIN: f32 = 8.0;

/// Room between the box's border and its contents, sideways and vertically.
/// Logical points, like everything egui lays out, so the box grows with the
/// zoom setting and the screen's scale factor rather than staying a fixed
/// number of pixels.
const TOAST_PADDING: egui::Margin = egui::Margin::symmetric(12, 8);

/// The border, in the status colour: what makes the box read as a
/// notification from across the room, where the text colour alone did not.
const TOAST_STROKE_WIDTH: f32 = 1.5;

/// The glyph in front of the message, so the kind of news does not rest on
/// colour alone. The heavy check mark, not U+2713: the bundled fonts have no
/// glyph for the light one and draw a box — `the_glyphs_have_fonts` below
/// keeps it that way.
const OK_GLYPH: &str = "\u{2714}";
const CAUTION_GLYPH: &str = "\u{2139}";
pub(super) const ERROR_GLYPH: &str = "\u{26A0}";

/// The × that closes a toast, a finger's size under Touch.
pub(super) fn dismiss_button(ui: &mut egui::Ui, l10n: &Localizer) -> egui::Response {
    let size = crate::app::Sizing::of(ui.ctx()).glyph();
    dismiss_button_sized(ui, l10n, size)
}

/// The × that closes a note drawn in a panel, beside its title. It keeps its
/// Compact size under Touch, where a finger-sized button would stand taller
/// than the title and push the note's text down from it; [`note_dismissed`]
/// gives it a finger's reach.
pub(super) fn note_dismiss_button(ui: &mut egui::Ui, l10n: &Localizer) -> egui::Response {
    let touch = crate::app::Sizing::of(ui.ctx()).touch;
    ui.scope(|ui| {
        if touch {
            // Touch's padding alone stands the button taller than the title.
            ui.spacing_mut().button_padding.y = 0.0;
        }
        dismiss_button_sized(ui, l10n, egui::Vec2::ZERO)
    })
    .inner
}

/// Whether a note's × ([`note_dismiss_button`]) was clicked, or under Touch
/// tapped within a finger's reach of it. Called once the note's text is
/// placed, so the reach over it takes the tap.
pub(super) fn note_dismissed(ui: &egui::Ui, close: &egui::Response) -> bool {
    let reach = egui::Vec2::splat(crate::app::Sizing::of(ui.ctx()).control);
    close.clicked() || crate::app::Sizing::tapped_around(ui, close, reach)
}

fn dismiss_button_sized(ui: &mut egui::Ui, l10n: &Localizer, size: egui::Vec2) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new("\u{00D7}").small())
            .frame_when_inactive(false)
            .min_size(size),
    )
    .on_hover_text(tr!(l10n, "connection-dismiss.hover"))
    .a11y_label(&tr!(l10n, "connection-dismiss.a11y"))
}

/// How far the ring showing a toast's time left stands off its ×.
const RING_CLEARANCE: f32 = 2.0;

/// Draw the time a toast has left as a ring around its × at `close`: whole
/// when the toast goes up, running out clockwise from the top, so a card is
/// seen to be on its way out rather than vanishing unannounced. `left` is the
/// share of its time remaining.
fn paint_time_left(ui: &egui::Ui, close: egui::Rect, left: f32, color: egui::Color32) {
    use std::f32::consts::TAU;
    let radius = close.size().max_elem() / 2.0 + RING_CLEARANCE;
    // Segments short enough to read as a curve at this size.
    let steps = (48.0 * left).ceil().max(1.0) as usize;
    let gone = TAU * (1.0 - left);
    let points = (0..=steps)
        .map(|i| {
            // From where the time already gone ends, round to the top.
            let angle = gone + (TAU - gone) * i as f32 / steps as f32 - TAU / 4.0;
            close.center() + radius * egui::Vec2::angled(angle)
        })
        .collect();
    let stroke = egui::Stroke::new(TOAST_STROKE_WIDTH, color);
    ui.painter().add(egui::Shape::line(points, stroke));
}

/// How often a visible toast asks for a repaint. Also the cadence the app
/// already repaints at while connected.
const TOAST_REPAINT_INTERVAL: Duration = Duration::from_millis(100);

/// What kind of news a toast is, which its colour and glyph say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Ok,
    /// Nothing went wrong, but something the user may want to act on.
    Caution,
    Error,
}

/// The most cards on screen at once, however tall the window.
const MAX_TOASTS: usize = 4;

/// The share of the height under the top bar the stack may cover: what is
/// under it — the reading, in minimal mode — stays mostly in view.
const STACK_HEIGHT_SHARE: f32 = 0.5;

/// The order cards go in when the stack is full: plain news first, a failure
/// last.
const EVERY_KIND: [ToastKind; 3] = [ToastKind::Ok, ToastKind::Caution, ToastKind::Error];

/// Gap between two cards.
const TOAST_GAP: f32 = 4.0;

/// A control whose every toast replaces its last one: each says where the
/// control stands now, and the one before it no longer holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastSlot {
    /// An import's progress and its result.
    Import,
    Alarm,
    Scale,
    /// A jump along the graph that found nothing: a held key asks again
    /// with every repeat.
    Jump,
}

/// A transient status message: what it says, what kind of news it is, and
/// when it went up. Timed on real time, not the session clock — it is UI
/// cadence, and a scaled mock clock must not hold one on screen for hours.
pub(super) struct Toast {
    pub(super) message: String,
    pub(super) kind: ToastKind,
    slot: Option<ToastSlot>,
    /// Names its card's widgets, given by [`Toasts::push`]: a card keeps its
    /// close button's id as others come and go around it.
    id: u64,
    /// When it was first drawn. A toast raised while the window is hidden
    /// (readings drain from `App::logic` then) has its clock start when the
    /// window comes back, so it is not gone before anyone could read it.
    shown_at: Option<Instant>,
    /// How tall its card was drawn, once it has been.
    height: Option<f32>,
}

impl Toast {
    /// Good or neutral news, up for its full time from its first frame.
    pub(super) fn info(message: impl Into<String>) -> Self {
        Self::new(message.into(), ToastKind::Ok)
    }

    /// Worth knowing, with nothing gone wrong yet: up for its full time from
    /// its first frame.
    pub(super) fn caution(message: impl Into<String>) -> Self {
        Self::new(message.into(), ToastKind::Caution)
    }

    /// A failure, up for its full time from its first frame.
    pub(super) fn error(message: impl Into<String>) -> Self {
        Self::new(message.into(), ToastKind::Error)
    }

    fn new(message: String, kind: ToastKind) -> Self {
        Self {
            message,
            kind,
            slot: None,
            id: 0,
            shown_at: None,
            height: None,
        }
    }

    /// This toast in `slot`, where it takes the place of the slot's last one.
    pub(super) fn replacing(mut self, slot: ToastSlot) -> Self {
        self.slot = Some(slot);
        self
    }

    /// Whether it is a failure.
    #[cfg(test)]
    pub(super) fn is_error(&self) -> bool {
        self.kind == ToastKind::Error
    }

    /// Whether it is a caution.
    #[cfg(test)]
    pub(super) fn is_caution(&self) -> bool {
        self.kind == ToastKind::Caution
    }

    /// How long it stays up from its first frame.
    fn duration(&self) -> Duration {
        match self.kind {
            ToastKind::Caution => CAUTION_DURATION,
            ToastKind::Ok | ToastKind::Error => TOAST_DURATION,
        }
    }

    /// How long it has left on screen: all of it until it is first drawn.
    fn remaining(&self) -> Duration {
        self.shown_at.map_or(self.duration(), |at| {
            self.duration().saturating_sub(at.elapsed())
        })
    }

    /// The share of its time it has left, from 1 down to 0.
    fn left(&self) -> f32 {
        self.remaining().as_secs_f32() / self.duration().as_secs_f32()
    }

    /// Whether it has been up its full time.
    fn expired(&self) -> bool {
        self.remaining().is_zero()
    }

    /// Whether `newer` makes this card redundant: it speaks for the same
    /// control, or says the same thing again.
    fn superseded_by(&self, newer: &Toast) -> bool {
        (newer.slot.is_some() && self.slot == newer.slot)
            || (self.kind == newer.kind && self.message == newer.message)
    }
}

/// The toasts on screen, oldest first. Everything that raises one goes
/// through [`Toasts::push`].
#[derive(Default)]
pub(super) struct Toasts {
    cards: Vec<Toast>,
    next_id: u64,
    /// When the stack was last drawn with the pointer over it, while it
    /// still is: the stack is held, so nothing in it moves or runs out
    /// under a click on its way to a ×.
    held_at: Option<Instant>,
}

impl Toasts {
    /// Put `toast` up as the newest card.
    ///
    /// It takes the place of the cards it supersedes — the last word from
    /// the same [`ToastSlot`], or the same message still on screen — so a
    /// repeated failure or a control toggled back and forth holds one card,
    /// with a fresh clock, however often it is raised. Past [`MAX_TOASTS`]
    /// an older card makes room, whatever its kind (see `evict`).
    ///
    /// A held stack keeps its cards where they are: the toast goes where
    /// the card it supersedes was, or under the others, out of order. Only
    /// a full stack still moves, to stay in its bound.
    pub(super) fn push(&mut self, mut toast: Toast) {
        // Here too, not only on a drawn frame: toasts are also raised while
        // the window is hidden, and a card past its time must neither absorb
        // a repeat nor count against the bound.
        self.expire();
        // Its card's id and height with it: an import's progress is raised
        // afresh every frame, and its close button has to stay one widget
        // and its card one the height bound counts.
        let first = self.cards.iter().position(|c| c.superseded_by(&toast));
        let mut taken = None;
        self.cards.retain(|card| {
            let superseded = card.superseded_by(&toast);
            if superseded && taken.is_none() {
                taken = Some((card.id, card.height));
            }
            !superseded
        });
        (toast.id, toast.height) = taken.unwrap_or_else(|| {
            self.next_id += 1;
            (self.next_id, None)
        });
        match (self.held_at, first) {
            (None, _) => {
                self.cards.push(toast);
                while self.cards.len() > MAX_TOASTS && self.evict(&EVERY_KIND) {}
            }
            (Some(_), Some(at)) => self.cards.insert(at, toast),
            (Some(_), None) => {
                while self.cards.len() >= MAX_TOASTS && self.evict(&EVERY_KIND) {}
                self.cards.insert(0, toast);
            }
        }
    }

    /// Take down what `slot`'s control last said: something else is about
    /// to say where it stands now.
    pub(super) fn retire(&mut self, slot: ToastSlot) {
        self.cards.retain(|card| card.slot != Some(slot));
    }

    /// Drop the cards that have been up their full time, unless the stack
    /// is held: its clocks are stopped, and are put back by the next frame.
    pub(super) fn expire(&mut self) {
        if self.held_at.is_none() {
            self.cards.retain(|toast| !toast.expired());
        }
    }

    /// Drop one card to make room, and say whether one went: the oldest of
    /// the first of `kinds` there is a card of — never the newest, which is
    /// why room is being made. Dropped rather than held back until there is
    /// room: news shown tens of seconds late reads as if it had just
    /// happened.
    fn evict(&mut self, kinds: &[ToastKind]) -> bool {
        let Some((_newest, older)) = self.cards.split_last() else {
            return false;
        };
        let at = kinds
            .iter()
            .find_map(|kind| older.iter().position(|card| card.kind == *kind));
        if let Some(at) = at {
            self.cards.remove(at);
        }
        at.is_some()
    }

    /// Keep the stack within `budget` points of height where dropping older
    /// news does it, by the heights the cards were last drawn at. A caution
    /// or a failure stays: many are said once, and covering more of the
    /// window for a few seconds costs less than losing one. A card not
    /// drawn yet counts from the next frame.
    fn fit(&mut self, budget: f32) {
        let height = |cards: &[Toast]| {
            let drawn = cards.iter().filter_map(|c| c.height);
            drawn.clone().sum::<f32>() + TOAST_GAP * drawn.count().saturating_sub(1) as f32
        };
        while height(&self.cards) > budget && self.evict(&[ToastKind::Ok]) {}
    }

    /// The toast raised last, if it is still up.
    #[cfg(test)]
    pub(super) fn latest(&self) -> Option<&Toast> {
        self.cards.last()
    }

    /// Take down the toast raised last, and hand it over.
    #[cfg(test)]
    pub(super) fn take_latest(&mut self) -> Option<Toast> {
        self.cards.pop()
    }

    /// What the cards say, oldest first.
    #[cfg(test)]
    pub(super) fn messages(&self) -> Vec<&str> {
        self.cards.iter().map(|c| c.message.as_str()).collect()
    }

    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    #[cfg(test)]
    pub(super) fn clear(&mut self) {
        self.cards.clear();
    }
}

impl App {
    /// Draw the toasts, if there are any, right-aligned `anchor_top` points
    /// down the window: under the top bar where one is drawn, at the window's
    /// top edge in minimal mode.
    ///
    /// Call after the panels — [`egui::Order::Foreground`] keeps it above
    /// them. A modal drawn later still covers it, which is what we want.
    pub(super) fn show_toast(&mut self, ctx: &egui::Context, anchor_top: f32) {
        let content = ctx.content_rect();
        let now = Instant::now();
        match self.toasts.held_at {
            // Held: the time since the last frame did not count.
            Some(last) => {
                let paused = now.saturating_duration_since(last);
                for card in &mut self.toasts.cards {
                    card.shown_at = card.shown_at.map(|at| at.checked_add(paused).unwrap_or(at));
                }
            }
            None => self
                .toasts
                .fit((content.bottom() - anchor_top) * STACK_HEIGHT_SHARE),
        }
        let cards = &mut self.toasts.cards;
        let Some(soonest) = cards.iter().map(Toast::remaining).min() else {
            self.toasts.held_at = None;
            return;
        };

        // Keep repainting while one is up. Nothing else repaints when
        // disconnected or paused, so without this a toast would sit there
        // until the next input instead of expiring; the same repaint also lets
        // a changed stack correct its position (an `Area` anchors from the
        // previous frame's size) before anyone sees it.
        ctx.request_repaint_after(soonest.min(TOAST_REPAINT_INTERVAL));

        let max_width = (content.width() - 2.0 * TOAST_MARGIN).min(TOAST_MAX_WIDTH);
        // `Area::anchor` offsets from the content rect, not from the space the
        // panels left over, so the bar's height has to be taken off here.
        let offset = egui::vec2(-TOAST_MARGIN, anchor_top - content.top() + TOAST_MARGIN);
        let tc = self
            .settings
            .theme_colors(ctx.global_style().visuals.dark_mode);
        let l10n = &self.l10n;

        let mut dismissed = None;
        let stack =
        // One area for the whole stack: egui keeps an area's state for good,
        // so one per card would leave a little behind for every toast raised.
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, offset)
            // A stack taller than the window runs off its bottom edge with
            // the oldest cards; constrained, it would slide up over the bar.
            .constrain(false)
            .show(ctx, |ui| {
                // Before anything is placed: inside an `Area` the ui's
                // `max_rect` is the previous frame's box, so the labels would
                // otherwise wrap to whatever the last stack needed.
                ui.set_max_width(max_width);
                ui.spacing_mut().item_spacing.y = TOAST_GAP;
                for toast in cards.iter_mut().rev() {
                    toast.shown_at.get_or_insert_with(Instant::now);
                    let (color, glyph) = match toast.kind {
                        ToastKind::Ok => (tc.status_ok(), OK_GLYPH),
                        ToastKind::Caution => (tc.status_warning(), CAUTION_GLYPH),
                        ToastKind::Error => (tc.status_error(), ERROR_GLYPH),
                    };
                    // Under the card's own id, so its widgets keep theirs
                    // when a card above it goes.
                    let card = ui.push_id(toast.id, |ui| {
                        egui::Frame::popup(ui.style())
                            .inner_margin(TOAST_PADDING)
                            .stroke(egui::Stroke::new(TOAST_STROKE_WIDTH, color))
                            .show(ui, |ui| {
                                // Explicit id_salt, as the top bar's status
                                // landmark: the auto-derived scope id shifts
                                // with the siblings above and AT loses the
                                // landmark.
                                let role = egui::accesskit::Role::Status;
                                ui.landmark("toast_landmark", role, |ui| {
                                    // The close button goes in first, from the
                                    // right, so the text wraps in what is left
                                    // rather than pushing the button out of
                                    // the box.
                                    let rtl = egui::Layout::right_to_left(egui::Align::TOP);
                                    ui.with_layout(rtl, |ui| {
                                        let close = dismiss_button(ui, l10n);
                                        if close.clicked() {
                                            dismissed = Some(toast.id);
                                        }
                                        paint_time_left(ui, close.rect, toast.left(), color);
                                        let ltr = egui::Layout::left_to_right(egui::Align::TOP);
                                        ui.with_layout(ltr, |ui| {
                                            ui.label(RichText::new(glyph).color(color));
                                            let text = RichText::new(&toast.message).color(color);
                                            ui.add(egui::Label::new(text).wrap());
                                        });
                                    });
                                });
                            });
                    });
                    toast.height = Some(card.response.rect.height());
                }
            });
        if let Some(id) = dismissed {
            cards.retain(|toast| toast.id != id);
        }
        // Held while the pointer is anywhere over the stack, the gaps
        // between cards included: on its way from one × to the next.
        let over = ctx
            .pointer_hover_pos()
            .is_some_and(|pos| stack.response.rect.contains(pos));
        self.toasts.held_at = over.then_some(now);
    }
}

#[cfg(test)]
mod tests;
