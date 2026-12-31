//! A layout solved for a place in the window, and drawn there.

use dmm_layout::{Event, Host, Kept, Layout, Measure, Rect, Size};
use eframe::egui::{self, Ui, UiBuilder, emath::GuiRounding as _};

use super::piece::scroll_area;
use super::{Node, Piece, Slot};

/// Measures the pieces with a ui's fonts and spacing.
struct Fonts<'u>(&'u Ui);

impl<C: 'static> Host<Piece<C>> for Fonts<'_> {
    fn measure(&mut self, piece: &Piece<C>) -> Measure {
        piece.measure(self.0)
    }
    fn folded(&mut self, piece: &Piece<C>, text: f32, width: f32) -> f32 {
        piece.folded(self.0, text, width)
    }
    fn pixels_per_point(&self) -> f32 {
        self.0.pixels_per_point()
    }
}

/// The text size where a tree names none.
fn body(ui: &Ui) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size
}

/// The least place `node` is whole in, and the least height in `width` where
/// that is wider, with the room `kept` holds for it.
pub(crate) fn least<C: 'static>(ui: &Ui, node: &Node<C>, width: f32, kept: &Kept) -> Size {
    dmm_layout::least(node, width, body(ui), &mut Fonts(ui), kept)
}

/// How high `node` is in `width`, in the forms [`show_across`] would give it
/// there now.
pub(crate) fn height_across<C: 'static>(ui: &Ui, node: &Node<C>, width: f32, kept: &Kept) -> f32 {
    let area = Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: f32::INFINITY,
    };
    let mut kept = kept.clone();
    let layout = dmm_layout::solve(node, area, body(ui), &mut Fonts(ui), &mut kept);
    layout.size.h
}

/// Lay `node` out in `area` and draw it there. `kept` is what this place of
/// the window remembers of its layouts.
pub(crate) fn show<'t, C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    area: egui::Rect,
    node: &'t Node<C>,
    kept: &mut Kept,
) -> Layout<'t, Piece<C>> {
    let place = Rect {
        x: area.min.x,
        y: area.min.y,
        w: area.width(),
        h: area.height(),
    };
    let layout = dmm_layout::solve(node, place, body(ui), &mut Fonts(ui), kept);
    #[cfg(test)]
    assert_eq!(layout.fault, None);
    let mut events = layout.events.iter();
    draw(app, ui, &mut events, egui::Vec2::ZERO);
    // All of the place, and past it what there was no room for.
    let height = if area.height().is_finite() {
        area.height().max(layout.size.h)
    } else {
        layout.size.h
    };
    let size = egui::vec2(area.width(), height);
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(area.min, size));
    layout
}

/// Lay `node` out in the width `ui` has left, as high as it takes: for a part
/// of the window whose surroundings are laid out by egui.
pub(crate) fn show_across<'t, C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    node: &'t Node<C>,
    kept: &mut Kept,
) -> Layout<'t, Piece<C>> {
    let area = ui.available_rect_before_wrap();
    show(app, ui, area.with_max_y(f32::INFINITY), node, kept)
}

/// [`show_across`], with what `kept` of `app` remembers of it.
pub(crate) fn show_kept<C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    node: &Node<C>,
    kept: impl Fn(&mut C) -> &mut Kept,
) {
    let mut own = std::mem::take(kept(app));
    show_across(app, ui, node, &mut own);
    *kept(app) = own;
}

/// [`show_across`] a node nothing is held or chosen in, so that nothing is
/// kept of its layout.
#[cfg(test)]
pub(crate) fn show_plain<C: 'static>(app: &mut C, ui: &mut Ui, node: &Node<C>) {
    show_across(app, ui, node, &mut Kept::default());
}

/// Draw `events` up to the end of what they are in, moved by `shift`.
fn draw<'e, 't: 'e, C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    events: &mut impl Iterator<Item = &'e Event<'t, Piece<C>>>,
    shift: egui::Vec2,
) {
    let pixels = ui.pixels_per_point();
    let at = |r: &Rect| {
        // Edge by edge: what touches in the layout touches on the screen.
        let min = egui::pos2(r.x, r.y) + shift;
        let max = min + egui::vec2(r.w, r.h);
        egui::Rect::from_min_max(min.round_to_pixels(pixels), max.round_to_pixels(pixels))
    };
    while let Some(event) = events.next() {
        match event {
            Event::Leaf { leaf, rect, scale } => {
                let rect = at(rect);
                let mut ui = child(ui, leaf, rect);
                let slot = Slot {
                    ui: &mut ui,
                    rect,
                    scale: *scale,
                };
                leaf.draw(app, slot);
                #[cfg(test)]
                assert_as_measured(&ui, leaf, rect, *scale);
            }
            Event::Enter { around, rect } => {
                let rect = at(rect);
                let mut ui = child(ui, around, rect);
                let scale = body(&ui);
                let slot = Slot {
                    ui: &mut ui,
                    rect,
                    scale,
                };
                around.draw(app, slot);
                draw(app, &mut ui, events, shift);
            }
            Event::Scroll {
                id,
                by,
                rect: place,
                height,
            } => {
                let rect = at(place);
                // What fits is as high as its place, to the pixel: a part of
                // one over would have it scroll.
                let fits = *height <= place.h;
                let height = if fits { rect.height() } else { *height };
                let builder = UiBuilder::new()
                    .max_rect(rect)
                    .scope_id(egui::Id::unique(("scroll", id.0)));
                let mut ui = ui.new_child(builder);
                let mut content = |app: &mut C, ui: &mut Ui| {
                    let all = egui::vec2(ui.available_width(), height);
                    let (_, all) = ui.allocate_space(all);
                    draw(app, ui, events, shift + (all.min - rect.min));
                    // Once all of it is placed.
                    crate::a11y::scroll_to_focus(ui);
                };
                let scale = body(&ui);
                match by {
                    Some(by) => {
                        let slot = Slot {
                            ui: &mut ui,
                            rect,
                            scale,
                        };
                        by.scroll(app, slot, height, &mut content);
                    }
                    None => {
                        let shown = scroll_area().show(&mut ui, |ui| content(app, ui));
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            let seen = Scrolled {
                                content_size: shown.content_size,
                                inner_rect: shown.inner_rect,
                                offset: shown.state.clamped_offset(),
                            };
                            d.insert_temp(scrolled_id(*id), seen);
                        });
                        #[cfg(not(test))]
                        let _ = shown;
                    }
                }
            }
            Event::Leave | Event::EndScroll => return,
        }
    }
}

/// What a page came to when it was last drawn.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scrolled {
    pub(crate) content_size: egui::Vec2,
    pub(crate) inner_rect: egui::Rect,
    pub(crate) offset: egui::Vec2,
}

#[cfg(test)]
fn scrolled_id(name: super::Id) -> egui::Id {
    egui::Id::unique(("scrolled", name.0))
}

/// The page or scroll `name` as it was last drawn.
#[cfg(test)]
pub(crate) fn scrolled(ctx: &egui::Context, name: impl std::hash::Hash) -> Option<Scrolled> {
    ctx.data(|d| d.get_temp(scrolled_id(super::id(name))))
}

/// A ui over `rect`. A named piece's id comes from its name alone, so it keeps
/// the focus wherever it is moved to; one by its place among the others would
/// change with them.
fn child<C: 'static>(ui: &mut Ui, piece: &Piece<C>, rect: egui::Rect) -> Ui {
    // An edge rounded in would cut a text short that just fits.
    let rect = rect.with_max_x(rect.max.x + 1.0 / ui.pixels_per_point());
    let mut builder = UiBuilder::new()
        .max_rect(rect)
        .layout(egui::Layout::top_down(egui::Align::Min));
    if let Some(id) = piece.id() {
        builder = builder.scope_id(egui::Id::unique(("piece", id.0)));
    }
    ui.new_child(builder)
}

/// What was drawn is no larger than what was measured, or it is over its
/// neighbours.
#[cfg(test)]
fn assert_as_measured<C: 'static>(ui: &Ui, piece: &Piece<C>, rect: egui::Rect, scale: f32) {
    let m = piece.measure(ui);
    let wish = m.text.at(scale) * m.width + m.pad.w;
    // In a window too small for it, a piece gets less than it takes.
    if rect.width() < m.least.unwrap_or(wish).min(wish) - 1.0 {
        return;
    }
    if m.folds && rect.height() < piece.folded(ui, m.text.at(scale), rect.width()) - 1.0 {
        return;
    }
    let drawn = ui.min_rect();
    // Its edges are put on pixels.
    assert!(
        rect.expand(1.0).contains_rect(drawn),
        "drawn over {drawn:?}, measured for {rect:?}"
    );
}
