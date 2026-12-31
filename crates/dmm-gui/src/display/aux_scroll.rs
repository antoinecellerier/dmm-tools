//! The view the big meter's sub-values scroll in, where a small window has no
//! room for all of them at the smallest text.

use dmm_shared::tr;
use eframe::egui::style::{ScrollFadeStyle, ScrollStyle};
use eframe::egui::{EventFilter, FontId, Id, Key, Modifiers, ScrollArea, Sense, Ui, vec2};

use super::MIN_AUX_FONT_SIZE;
use super::column::AUX_ROW_GAP;
use crate::a11y::{paint_focus_ring, set_accessible_label};
use crate::app::App;
use crate::layout::{Content, Draw, Measure, Slot};

/// The width kept off the rows for the scroll bar: that of the bar under the
/// pointer, which is wider than at rest, and a gap.
pub(super) const BAR_ROOM: f32 = 14.0;

/// The view is one Tab stop, whichever rows it shows.
fn view_id() -> Id {
    Id::unique("aux_view")
}

/// The view, scrolled by the wheel, a drag or, with the keyboard focus on it,
/// the keys.
///
/// The bar shows without a pointer over the view, unlike the panels': the rows
/// can end at a whole one, with nothing else to say that more follow.
pub(super) struct SubValuesView;

impl Draw for SubValuesView {
    fn measure(&self, _ui: &Ui) -> Measure {
        Measure::fixed(0.0, 0.0)
    }
    fn draw(&self, _app: &mut App, _at: Slot<'_>) {}
    fn scroll(&self, app: &mut App, at: Slot<'_>, height: f32, content: &mut Content<'_>) {
        let (ui, rect) = (at.ui, at.rect);
        // Of another mode or meter: from its first row.
        let (own, shown) = (ui.scope_id(), Id::unique("aux_view_of"));
        let last = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(shown, own), own));
        let start = (last != own).then_some(0.0);
        if height <= rect.height() {
            // Nothing to scroll, and no stop for the Tab key.
            content(app, ui);
            return;
        }
        let view = ui.interact(rect, view_id(), Sense::focusable_noninteractive());
        set_accessible_label(ui, view.id, &tr!(app.l10n, "reading-sub-values.a11y"));
        let by = if view.has_focus() {
            // They scroll at the smallest text only.
            let text = FontId::monospace(MIN_AUX_FONT_SIZE);
            let row = ui.fonts_mut(|f| f.row_height(&text)) + AUX_ROW_GAP;
            scroll_keys(ui, view.id, row, rect.height())
        } else {
            0.0
        };
        // Not for the ring, which is drawn over them.
        ui.scope(|ui| {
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
            let mut area = ScrollArea::vertical();
            if let Some(start) = start {
                area = area.vertical_scroll_offset(start);
            }
            area.auto_shrink(false)
                .max_height(rect.height())
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    content(app, ui);
                    if by != 0.0 {
                        // To either end and no further: egui does not hold a
                        // scroll to them while a flick springs back from one.
                        let rows = ui.min_rect();
                        let down = (rect.bottom() - rows.bottom()).min(0.0);
                        let up = (rect.top() - rows.top()).max(0.0);
                        ui.scroll_with_delta(vec2(0.0, by.clamp(down, up)));
                    }
                });
        });
        paint_focus_ring(ui, &view);
    }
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
