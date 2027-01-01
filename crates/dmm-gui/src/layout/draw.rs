//! A layout solved for a place in the window, and drawn there.

use std::hash::Hash;

use dmm_layout::{Event, Found, Host, Kept, Measure, Rect, Size};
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

/// The room held for what was laid out under a name, and which
/// [`room_is_for`] it was for.
#[derive(Clone, Default)]
pub(crate) struct Room {
    of: u64,
    kept: Kept,
}

fn room_id(name: impl Hash) -> egui::Id {
    egui::Id::unique(("layout room", super::id(name).0))
}

/// Which the room held now is for.
fn room_now(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp(egui::Id::unique("layout rooms")))
        .unwrap_or_default()
}

/// The room held for `name`, none that was for something else.
pub(crate) fn room(ctx: &egui::Context, name: impl Hash) -> Room {
    let of = room_now(ctx);
    let room: Option<Room> = ctx.data(|d| d.get_temp(room_id(name)));
    let kept = room.filter(|room| room.of == of);
    kept.unwrap_or(Room {
        of,
        kept: Kept::default(),
    })
}

pub(crate) fn set_room(ctx: &egui::Context, name: impl Hash, room: Room) {
    ctx.data_mut(|d| d.insert_temp(room_id(name), room));
}

/// Forget all the room held once this is another than in the last frame: what
/// takes room and changes only when the user says so, as a language does.
pub(crate) fn room_is_for<T>(ctx: &egui::Context, what: T)
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let id = egui::Id::unique("layout rooms are for");
    if ctx.data(|d| d.get_temp::<T>(id)).as_ref() == Some(&what) {
        return;
    }
    let next = room_now(ctx) + 1;
    ctx.data_mut(|d| {
        d.insert_temp(id, what);
        d.insert_temp(egui::Id::unique("layout rooms"), next);
    });
}

/// The least place `node` is whole in, and the least height in `width` where
/// that is wider, with the room held for it under `name`.
pub(crate) fn least<C: 'static>(ui: &Ui, name: impl Hash, node: &Node<C>, width: f32) -> Size {
    let room = room(ui.ctx(), name);
    dmm_layout::least(node, width, body(ui), &mut Fonts(ui), &room.kept)
}

/// [`least`] of something no room is held for.
pub(crate) fn size_of<C: 'static>(ui: &Ui, node: &Node<C>, width: f32) -> Size {
    dmm_layout::least(node, width, body(ui), &mut Fonts(ui), &Kept::default())
}

/// Where the part `what` of `node` would be if that was [shown](show) in `area`
/// now under `name`.
pub(crate) fn place_of<C: 'static>(
    ui: &Ui,
    area: egui::Rect,
    name: impl Hash,
    node: &Node<C>,
    what: impl Hash,
) -> Option<egui::Rect> {
    let place = ahead(ui, area, name, node).place(what)?;
    let size = egui::vec2(place.w, place.h);
    Some(egui::Rect::from_min_size(
        egui::pos2(place.x, place.y),
        size,
    ))
}

/// What [`show`] would come to, with nothing drawn or kept.
fn ahead<C: 'static>(ui: &Ui, area: egui::Rect, name: impl Hash, node: &Node<C>) -> Found {
    let mut kept = room(ui.ctx(), name).kept;
    dmm_layout::solve(node, rect(area), body(ui), &mut Fonts(ui), &mut kept).found
}

fn rect(area: egui::Rect) -> Rect {
    Rect {
        x: area.min.x,
        y: area.min.y,
        w: area.width(),
        h: area.height(),
    }
}

/// Lay `node` out in `area` and draw it there. The room it holds is kept from
/// one frame to the next under `name`, its own in the window.
pub(crate) fn show<C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    area: egui::Rect,
    name: impl Hash,
    node: &Node<C>,
) -> Found {
    show_and_least(app, ui, area, name, node, None).0
}

/// [`show`], and what [`least`] says of the same node in a `width`.
pub(crate) fn show_and_least<C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    area: egui::Rect,
    name: impl Hash,
    node: &Node<C>,
    width: Option<f32>,
) -> (Found, Option<Size>) {
    let place = rect(area);
    let mut room = room(ui.ctx(), &name);
    let (layout, least) =
        dmm_layout::solve_and_least(node, place, width, body(ui), &mut Fonts(ui), &mut room.kept);
    set_room(ui.ctx(), &name, room);
    if let Some(fault) = &layout.fault {
        report(ui.ctx(), &name, fault);
    }
    #[cfg(test)]
    {
        assert_eq!(layout.fault, None);
        super::seen::note(ui.ctx(), &name, &layout.found);
        super::seen::say_why(ui.ctx(), &name, || {
            let kept = &self::room(ui.ctx(), &name).kept;
            dmm_layout::why(node, place, body(ui), &mut Fonts(ui), kept)
        });
        let mut kept = Kept::default();
        super::seen::look(ui.ctx(), &name, &mut |size, afresh| {
            if afresh {
                kept = Kept::default();
            }
            let h = if place.h.is_finite() { size.y } else { place.h };
            let place = Rect {
                w: size.x,
                h,
                ..place
            };
            let layout = dmm_layout::solve(node, place, body(ui), &mut Fonts(ui), &mut kept);
            assert_eq!(layout.fault, None, "in {size}");
            layout.found
        });
    }
    let mut events = layout.events.iter();
    draw(app, ui, &mut events, egui::Vec2::ZERO, false);
    // All of the place, and past it what there was no room for.
    let height = if area.height().is_finite() {
        area.height().max(layout.size.h)
    } else {
        layout.size.h
    };
    let size = egui::vec2(area.width(), height);
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(area.min, size));
    (layout.found, least)
}

/// Log the first `fault` of the engine in the layout `name`: the next frames
/// have it too.
fn report(ctx: &egui::Context, name: impl Hash, fault: &str) {
    let id = egui::Id::unique(("layout fault", super::id(name).0));
    let is_logged = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(id), true));
    if !is_logged {
        log::warn!("layout: a part has less room than it takes: {fault}");
    }
}

/// The place `ui` has left, from pixel to pixel as what is drawn in it is: a
/// part as wide as it is as wide on the screen.
pub(crate) fn area_left(ui: &Ui) -> egui::Rect {
    let area = ui.available_rect_before_wrap();
    area.round_to_pixels(ui.pixels_per_point())
}

/// Lay `node` out in the width `ui` has left, as high as it takes: for a part
/// of the window whose surroundings are laid out by egui.
pub(crate) fn show_across<C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    name: impl Hash,
    node: &Node<C>,
) -> Found {
    let area = area_left(ui);
    show(app, ui, area.with_max_y(f32::INFINITY), name, node)
}

/// Draw `events` up to the end of what they are in, moved by `shift`, and
/// `silent` where that says it all.
fn draw<'e, 't: 'e, C: 'static>(
    app: &mut C,
    ui: &mut Ui,
    events: &mut impl Iterator<Item = &'e Event<'t, Piece<C>>>,
    shift: egui::Vec2,
    silent: bool,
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
                    silent,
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
                    silent,
                };
                around.draw(app, slot);
                draw(app, &mut ui, events, shift, silent || around.says_it_all());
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
                    draw(app, ui, events, shift + (all.min - rect.min), silent);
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
                            silent,
                        };
                        by.scroll(app, slot, height, &mut content);
                    }
                    None => {
                        let shown = scroll_area().show(&mut ui, |ui| content(app, ui));
                        #[cfg(test)]
                        super::seen::note_scroll(ui.ctx(), *id, &shown);
                        #[cfg(not(test))]
                        let _ = shown;
                    }
                }
            }
            Event::Leave | Event::EndScroll => return,
        }
    }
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
