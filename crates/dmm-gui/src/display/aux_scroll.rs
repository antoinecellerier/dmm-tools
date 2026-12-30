//! The view the big meter's sub-values scroll in, where a small window has no
//! room for all of them at the smallest text.

use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::style::{ScrollFadeStyle, ScrollStyle};
use eframe::egui::{
    Context, EventFilter, Id, Key, Modifiers, Rect, ScrollArea, Sense, Ui, UiBuilder, Vec2, vec2,
};

use crate::a11y::{paint_focus_ring, set_accessible_label};

/// The width kept off the rows for the scroll bar: that of the bar under the
/// pointer, which is wider than at rest, and a gap.
pub(super) const BAR_ROOM: f32 = 14.0;

/// The view is one Tab stop, whichever rows it shows.
fn view_id() -> Id {
    Id::unique("aux_view")
}

/// Where the view is, while the sub-values scroll.
pub(super) fn scrolled_view(ctx: &Context) -> Option<Rect> {
    ctx.read_response(view_id()).map(|view| view.rect)
}

/// Draw `add_rows` in a view of `size` at the cursor, scrolled by the wheel, a
/// drag or, with the keyboard focus on it, the keys; `row` is what an arrow
/// scrolls by. `id` is the scroll position's.
///
/// The bar shows without a pointer over the view, unlike the panels': the rows
/// can end at a whole one, with nothing else to say that more follow.
pub(super) fn show_scrolled<R>(
    ui: &mut Ui,
    l10n: &Localizer,
    id: Id,
    size: Vec2,
    row: f32,
    add_rows: impl FnOnce(&mut Ui) -> R,
) -> (Rect, R) {
    let rect = Rect::from_min_size(ui.cursor().min, size);
    let view = ui.interact(rect, view_id(), Sense::focusable_noninteractive());
    set_accessible_label(ui, view.id, &tr!(l10n, "reading-sub-values.a11y"));
    let by = if view.has_focus() {
        scroll_keys(ui, view.id, row, size.y)
    } else {
        0.0
    };
    let drawn = ui
        .scope_builder(UiBuilder::new().scope_id(id).max_rect(rect), |ui| {
            // egui's own handle is a button's grey, too faint to be seen at
            // rest.
            let handle = ui.visuals().weak_text_color();
            ui.visuals_mut().widgets.inactive.fg_stroke.color = handle;
            ui.spacing_mut().scroll = ScrollStyle {
                foreground_color: true,
                interact_handle_opacity: 1.0,
                // Over the few rows of a small view it would wash the text out.
                fade: ScrollFadeStyle {
                    strength: 0.0,
                    ..Default::default()
                },
                ..ScrollStyle::thin()
            };
            ScrollArea::vertical()
                .auto_shrink([false; 2])
                .max_height(size.y)
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    let drawn = add_rows(ui);
                    if by != 0.0 {
                        // To either end and no further: egui does not hold a
                        // scroll to them while a flick springs back from one.
                        let rows = ui.min_rect();
                        let down = (rect.bottom() - rows.bottom()).min(0.0);
                        let up = (rect.top() - rows.top()).max(0.0);
                        ui.scroll_with_delta(vec2(0.0, by.clamp(down, up)));
                    }
                    drawn
                })
                .inner
        })
        .inner;
    paint_focus_ring(ui, &view);
    (rect, drawn)
}

/// How far the keys pressed this frame scroll the focused view `id`, down
/// being negative. The arrows, Page and Home and End keys are its own while it
/// has the focus; Tab leaves it.
fn scroll_keys(ui: &Ui, id: Id, row: f32, height: f32) -> f32 {
    let filter = EventFilter {
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    // A row of overlap, where there is more than one.
    let page = (height - row).max(row);
    [
        (Key::ArrowUp, row),
        (Key::ArrowDown, -row),
        (Key::PageUp, page),
        (Key::PageDown, -page),
        (Key::Home, f32::INFINITY),
        (Key::End, f32::NEG_INFINITY),
    ]
    .into_iter()
    .filter(|(key, _)| ui.input_mut(|i| i.consume_key(Modifiers::NONE, *key)))
    .map(|(_, by)| by)
    .sum()
}
