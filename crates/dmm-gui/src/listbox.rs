//! The open-list widgets the readout selectors, the language and device
//! pickers, the graph's menu and its lists of series, the pinned values, the
//! export menu and a log row's share: an entry marked when it is the live
//! one, a listbox popup that takes focus, a menu, a list that stays open
//! while its rows are ticked, a row with a value's name and reading, and
//! arrow-key navigation over the entries.

use eframe::egui::{
    self, Align2, Color32, ComboBox, Context, EventFilter, FocusDirection, FontId, Id, IdSalt, Key,
    Modifiers, Popup, Pos2, Rect, Response, Role, Sense, SetOpenCommand, TextStyle, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};

use crate::app::Sizing;

/// Marks the live entry in a readout selector's popup, in text as well as in
/// the selection colour.
pub(crate) const LIVE_CHOICE_MARK: &str = "\u{25CF}";

/// An entry of an open choice list: `text`, marked when it is the live one.
pub(crate) fn choice_entry_text(text: &str, live: bool) -> String {
    // Three spaces sit close enough under the mark to keep the entries
    // aligned without a figure space the bundled fonts may not have.
    if live {
        format!("{LIVE_CHOICE_MARK} {text}")
    } else {
        format!("   {text}")
    }
}

/// A `ComboBox` whose open list behaves as a native listbox, for every
/// dropdown that lists choices: the readouts' and the Settings device list.
///
/// `combo` styles the box (`selected_text`, width, height); `add_entries`
/// draws the list and returns what was picked this frame. It is handed
/// whether the list was already open last frame, false on the frame it
/// opens, which is when it moves focus onto an entry; arrow keys between
/// entries are its own (`navigate_choice_entries`).
///
/// `layout` names the list's shape, such as its column count, and is asked
/// only while the list is open: egui sizes a popup on the frame it opens and
/// only ever widens it after, so when the shape changes under an open list,
/// the list closes for a frame and opens again at its new size.
///
/// This owns the rest. Esc and Tab close the list without a pick, a pick
/// closes it, and focus returns to the box on every close but a click
/// elsewhere. The mechanisms are the ones `color_edit` uses for its picker:
/// a was-open flag to see the open and close transitions, consumed keys plus
/// a cancelled focus move, and a focus lock filter on the entry.
pub(crate) fn listbox_dropdown<'a, R>(
    ui: &mut Ui,
    id_salt: &'static str,
    layout: impl Fn() -> usize,
    combo: impl FnOnce(ComboBox<'a>) -> ComboBox<'a>,
    add_entries: impl FnOnce(&mut Ui, bool) -> Option<R>,
) -> (Response, Option<R>) {
    let ctx = ui.ctx().clone();
    // The id `ComboBox::from_id_salt` derives below, known up front so the
    // list's state can be read before the box is drawn. The salt is wrapped
    // in `IdSalt::new` the way `from_id_salt` wraps it: hashing the bare
    // string, or an `Id`, gives a different id.
    let button_id = ui.make_persistent_id(IdSalt::new(id_salt));
    let was_open_key = button_id.with("was_open");
    let was_open: bool = ctx.data(|d| d.get_temp(was_open_key)).unwrap_or(false);

    // The popup's id as `ComboBox` derives it from the box's (its private
    // `widget_to_popup_id`, behind `ComboBox::is_open`).
    let popup_id = button_id.with("popup");
    let layout_key = button_id.with("layout");
    let reopen_key = button_id.with("reopen");
    if ctx.data_mut(|d| d.remove_temp::<bool>(reopen_key)) == Some(true) {
        Popup::open_id(&ctx, popup_id);
    }
    // Handled before the list is drawn, so this frame already shows it closed.
    if was_open {
        let leave = take_leaving_keys(&ctx);
        if leave {
            Popup::close_all(&ctx);
        }
        // A list left this frame stays closed, whatever its shape did.
        let shape = layout();
        let last: Option<usize> = ctx.data(|d| d.get_temp(layout_key));
        ctx.data_mut(|d| d.insert_temp(layout_key, shape));
        if !leave && last.is_some_and(|last| last != shape) {
            Popup::close_id(&ctx, popup_id);
            ctx.data_mut(|d| d.insert_temp(reopen_key, true));
        }
    }

    let mut picked = None;
    // No `set_modal_layer` here, unlike `color_edit`: Tab and the arrows are
    // handled outright, and the modal layer outlives the list by a frame, in
    // which egui surrenders the focus just handed back to the box
    // (`Context::create_widget` on a layer below the modal).
    let inner =
        combo(ComboBox::from_id_salt(id_salt)).show_ui(ui, |ui| picked = add_entries(ui, was_open));

    // Enter/Space "clicks" the focused entry without a pointer click, which
    // is the only thing a menu popup closes on by itself.
    let activated = picked.is_some();
    if activated {
        Popup::close_all(&ctx);
    }
    let is_open = ComboBox::is_open(&ctx, button_id);
    if is_open && !was_open {
        // The shape it opened at, for the next frame to compare against.
        ctx.data_mut(|d| d.insert_temp(layout_key, layout()));
    }
    // A click outside the list that closed it may have landed on another
    // widget, which took the focus as it was drawn; that click is the user's
    // choice of focus. A click on an entry is `activated` and not
    // "elsewhere" in this sense.
    let clicked_away = inner.response.clicked_elsewhere() && !activated;
    if was_open && !is_open && !clicked_away {
        // Closed by pick, Esc or Tab: focus goes back to the box rather than
        // to the top of the Tab order.
        ctx.memory_mut(|m| m.request_focus(button_id));
    }
    ctx.data_mut(|d| d.insert_temp(was_open_key, is_open));
    (inner.response, picked)
}

/// Take the keys that leave an open list, and whether one was pressed: Tab
/// and Shift+Tab step out of it rather than through it, Esc abandons it.
fn take_leaving_keys(ctx: &Context) -> bool {
    let leave = ctx.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::Tab)
            | i.consume_key(Modifiers::SHIFT, Key::Tab)
            | i.consume_key(Modifiers::NONE, Key::Escape)
    });
    if leave {
        // The focus jump egui queued from the press as the frame began.
        ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    }
    leave
}

/// The popup of a menu opened at the pointer, over the widget `at`; above
/// the finger, where a long press opened it. `open` opens it, or closes it.
pub(crate) fn menu_at_pointer<'a>(at: &Response, id: Id, open: Option<bool>) -> Popup<'a> {
    let by_touch = id.with("by_touch");
    if open == Some(true) {
        // Kept for as long as the menu is open: the finger lifts.
        let touched = at.ctx.input(|i| i.any_touches());
        at.ctx.data_mut(|d| d.insert_temp(by_touch, touched));
    }
    let popup = Popup::menu(at)
        .id(id)
        .open_memory(open.map(SetOpenCommand::Bool))
        .at_pointer_fixed();
    if at.ctx.data(|d| d.get_temp(by_touch)) == Some(true) {
        Sizing::above_the_finger(popup)
    } else {
        popup
    }
}

/// Show `popup` as a menu of `entries`, each a button and what it picks; the
/// pick, on the frame one is made, which closes the menu.
///
/// The first entry that can be picked takes the focus as the menu opens, the
/// arrows move it, Enter and Space pick, and Tab and Esc leave. The focus
/// then goes to `return_to`, the menu's opener, or nowhere where that is
/// `None`: the graph's keys are off while anything has the focus.
pub(crate) fn menu<T>(
    popup: Popup<'_>,
    return_to: Option<Id>,
    entries: impl FnOnce(&mut Ui) -> Vec<(Response, T)>,
) -> Option<T> {
    let ctx = popup.ctx().clone();
    let id = popup.get_id();
    // Read before `show`, which is where the opener's click toggles it.
    let was_open = Popup::is_id_open(&ctx, id);
    // Handled before the menu is drawn, so this frame already shows it closed.
    if was_open && take_leaving_keys(&ctx) {
        Popup::close_id(&ctx, id);
    }
    // The frame after it opens, not that one: its entries are laid out unseen
    // and disabled then, and the click that opened it is one outside them,
    // for which egui takes their focus back (`Context::get_response`).
    let just_opened = id.with("just_opened");
    let focus_first = was_open
        && ctx
            .data_mut(|d| d.remove_temp::<bool>(just_opened))
            .is_some();
    let mut picked = None;
    let mut ids = Vec::new();
    popup.style(Sizing::menu_style(&ctx)).show(|ui| {
        let entries = entries(ui);
        ids.extend(entries.iter().map(|(entry, _)| entry.id));
        // A disabled entry cannot take the focus, so it is not a stop for the
        // arrows either: Down would strand the focus on it.
        let enabled: Vec<Response> = entries
            .iter()
            .filter(|(entry, _)| entry.enabled())
            .map(|(entry, _)| entry.clone())
            .collect();
        if focus_first && let Some(first) = enabled.first() {
            first.request_focus();
        }
        for (entry, _) in &entries {
            // Menu entries have no frame, so egui's focus styling is a fill
            // too faint to find.
            crate::a11y::paint_focus_ring(ui, entry);
        }
        navigate_choice_entries(ui.ctx(), &enabled);
        // From the next frame on: the Enter that opened the menu is still
        // pressed in this one, a click on the entry just given the focus.
        let mut entries = entries.into_iter();
        picked = entries.find(|(entry, _)| was_open && entry.clicked());
    });
    if picked.is_some() {
        // Enter and Space click without a pointer click, which is the only
        // thing a menu closes on by itself.
        Popup::close_id(&ctx, id);
    }
    let is_open = Popup::is_id_open(&ctx, id);
    if is_open && !was_open {
        ctx.data_mut(|d| d.insert_temp(just_opened, true));
    }
    if was_open && !is_open {
        // A click outside that closed the menu may have landed on another
        // widget, which took the focus as it was drawn: the user's choice.
        let clicked_away = picked.is_none() && ctx.input(|i| i.pointer.any_click());
        ctx.memory_mut(|m| match return_to {
            Some(opener) if !clicked_away => m.request_focus(opener),
            Some(_) => {}
            None => ids.into_iter().for_each(|id| m.surrender_focus(id)),
        });
    }
    picked.map(|(_, pick)| pick)
}

/// Keyboard navigation inside an open readout list: ArrowDown/ArrowUp move
/// focus between the entries, clamped at the ends; Home/End jump to the
/// first and last. Nothing reaches the meter until Enter, Space or a click
/// picks the focused entry.
pub(crate) fn navigate_choice_entries(ctx: &Context, entries: &[Response]) {
    let Some(i) = entries.iter().position(Response::has_focus) else {
        return;
    };
    let last = entries.len() - 1;
    let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let target = if pressed(Key::ArrowDown) {
        (i + 1).min(last)
    } else if pressed(Key::ArrowUp) {
        i.saturating_sub(1)
    } else if pressed(Key::Home) {
        0
    } else if pressed(Key::End) {
        last
    } else {
        i
    };
    // egui queued its own spatial move from the same press (and would move
    // on Left/Right too); cancel it so the list's is the only one.
    ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
    if target != i {
        entries[target].request_focus();
    }
    // From the next frame on, arrows, Tab and Esc are delivered to the
    // focused entry instead of moving focus. The filter only binds once the
    // entry has held focus for a frame, which is what the reset above covers.
    ctx.memory_mut(|m| {
        m.set_focus_lock_filter(
            entries[i].id,
            EventFilter {
                tab: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        );
    });
}

/// The mark of a ticked row. `✓` has no glyph in the bundled fonts.
pub(crate) const TICK: &str = "\u{2714}";

/// The width of a row's mark, and the gaps between the parts of a row.
pub(crate) const MARK_WIDTH: f32 = 16.0;
const ROW_GAP: f32 = 8.0;
pub(crate) const ROW_PADDING: Vec2 = vec2(4.0, 2.0);
/// Characters a value and its unit have room for, so that a list keeps its
/// width as they change.
const VALUE_CHARS: usize = 8;
const UNIT_CHARS: usize = 4;
/// Between an opener and its list, and a list and the window's edge.
const LIST_GAP: f32 = 4.0;

/// The width of a list of values called `names`, each with a sign `sign` wide
/// before it, without its frame, in a window that may be narrower.
pub(crate) fn values_width<'a>(
    ctx: &Context,
    names: impl Iterator<Item = &'a str>,
    sign: f32,
) -> f32 {
    let measure = |text: &str, style: TextStyle| {
        let font = style.resolve(&ctx.global_style());
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER))
            .size()
            .x
    };
    let names = names
        .map(|name| measure(name, TextStyle::Body))
        .fold(0.0, f32::max);
    let values = (VALUE_CHARS + UNIT_CHARS) as f32 * measure("0", TextStyle::Monospace);
    let frame = egui::Frame::popup(&ctx.global_style()).total_margin().sum();
    let window = ctx.content_rect().shrink(LIST_GAP);
    (2.0 * ROW_PADDING.x + MARK_WIDTH + sign + names + 2.0 * ROW_GAP + values)
        .min(window.width() - frame.x)
        .ceil()
}

/// The height of a [`value_row`].
pub(crate) fn row_height(ctx: &Context) -> f32 {
    let body = TextStyle::Body.resolve(&ctx.global_style());
    let text = ctx.fonts_mut(|f| f.row_height(&body));
    (text + 2.0 * ROW_PADDING.y).max(Sizing::of(ctx).glyph().y)
}

/// The rows of an open list, scrolled where the window is too short for them.
pub(crate) fn scrolled_rows(ui: &mut Ui, rows: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let left = ctx.content_rect().bottom() - LIST_GAP - ui.cursor().top();
    let margin = egui::Frame::popup(ui.style()).total_margin().bottom;
    egui::ScrollArea::vertical()
        .max_height((left - margin).max(3.0 * row_height(&ctx)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            rows(ui);
            // Last, so it brings the entry just gone to into view.
            crate::a11y::scroll_to_focus(ui);
        });
}

/// A list that stays open, and where it opened, while its rows are ticked:
/// what is under it may move and change size with each of them.
///
/// The keyboard goes into it as it opens; Esc and Tab close it, and the
/// focus goes back to its opener.
pub(crate) struct TickList {
    /// Its top left corner.
    at: Pos2,
    width: f32,
    /// Its rows are yet to take the focus: they do as they are first drawn.
    focus_pending: bool,
}

impl TickList {
    /// Open the list `id` under `opener`, `size` without its frame: from the
    /// opener's left end, or with `ends_with` back from its right end. Up
    /// from the window's edge where there is no room under it.
    pub(crate) fn open(ctx: &Context, id: Id, opener: Rect, ends_with: bool, size: Vec2) -> Self {
        let frame = egui::Frame::popup(&ctx.global_style()).total_margin().sum();
        let list = size + frame;
        let window = ctx.content_rect().shrink(LIST_GAP);
        let left = if ends_with {
            opener.right() - list.x
        } else {
            opener.left()
        };
        Popup::open_id(ctx, id);
        Self {
            at: pos2(
                left.min(window.right() - list.x).max(window.left()),
                (opener.bottom() + LIST_GAP)
                    .min(window.bottom() - list.y)
                    .max(window.top()),
            ),
            width: size.x,
            focus_pending: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn at(&self) -> Pos2 {
        self.at
    }

    /// Draw the list, called `name` to a screen reader, with `rows`, which
    /// are told whether to take the focus. `None` once it is closed: by the
    /// user, or as it is no longer `wanted`.
    pub(crate) fn show(
        mut self,
        ctx: &Context,
        id: Id,
        opener: Id,
        name: &str,
        wanted: bool,
        rows: impl FnOnce(&mut Ui, bool),
    ) -> Option<Self> {
        let leave = take_leaving_keys(ctx);
        if leave || !wanted || !Popup::is_id_open(ctx, id) {
            Popup::close_id(ctx, id);
            // One opened in its place has taken the focus.
            if !Popup::is_any_open(ctx) {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
            return None;
        }
        let shown = Popup::new(id, ctx.clone(), self.at, egui::LayerId::background())
            .style(Sizing::menu_style(ctx))
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .align(egui::RectAlign::BOTTOM_START)
            .align_alternatives(&[])
            .gap(0.0)
            .width(self.width)
            .accessible_name(name)
            .show(|ui| {
                ui.set_width(self.width);
                rows(ui, self.focus_pending);
            });
        if !Popup::is_id_open(ctx, id) {
            // A click elsewhere is the user's choice of focus.
            if !shown.is_some_and(|list| list.response.clicked_elsewhere()) {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
            return None;
        }
        if std::mem::take(&mut self.focus_pending) {
            ctx.request_repaint();
        }
        Some(self)
    }
}

/// A row of a list of values, as [`value_row`] draws it.
pub(crate) struct ValueRow<'a> {
    pub(crate) name: &'a str,
    /// What it reads now, its colour, and its unit in the readings' own.
    pub(crate) value: (&'a str, Color32),
    pub(crate) unit: (&'a str, Color32),
    /// The mark before the name, and its colour.
    pub(crate) mark: Option<(&'a str, Color32)>,
    /// The room between the mark and the name, for a sign of the caller's.
    pub(crate) sign: f32,
    /// One that is not can't be picked, nor reached with the arrows.
    pub(crate) enabled: bool,
}

/// Draw a row of a list of values: its mark, its name and what it reads now.
/// To a screen reader it is a `role` called `a11y_name`, on while it is
/// marked, and the reading is heard apart.
pub(crate) fn value_row(ui: &mut Ui, role: Role, a11y_name: &str, row: &ValueRow<'_>) -> Response {
    let size = vec2(ui.available_width(), row_height(ui.ctx()));
    let sense = if row.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let on = row.mark.is_some();
    response.widget_info(|| WidgetInfo::selected(role, row.enabled, on, a11y_name));
    if response.hovered() && row.enabled {
        let fill = ui.visuals().widgets.hovered.weak_bg_fill;
        ui.painter().rect_filled(rect, 2.0, fill);
    }
    let rect = rect.shrink2(vec2(ROW_PADDING.x, 0.0));
    let body = TextStyle::Body.resolve(ui.style());
    let mono = TextStyle::Monospace.resolve(ui.style());
    let digit = ui.fonts_mut(|f| f.glyph_width(&mono, '0'));
    let weak = ui.visuals().weak_text_color();
    let look = |color| if row.enabled { color } else { weak };
    let text = look(ui.visuals().text_color());
    let paint = |x: f32, align: Align2, text: &str, font: FontId, color| -> Rect {
        ui.painter()
            .text(pos2(x, rect.center().y), align, text, font, color)
    };
    if let Some((mark, color)) = row.mark {
        paint(rect.left(), Align2::LEFT_CENTER, mark, body.clone(), color);
    }
    let unit_left = rect.right() - UNIT_CHARS as f32 * digit;
    let (unit, color) = row.unit;
    paint(
        unit_left,
        Align2::LEFT_CENTER,
        unit,
        mono.clone(),
        look(color),
    );
    let (value, color) = row.value;
    let value = paint(
        unit_left - 2.0,
        Align2::RIGHT_CENTER,
        value,
        mono,
        look(color),
    );
    let name_left = rect.left() + MARK_WIDTH + row.sign;
    let mut job = egui::text::LayoutJob::simple_singleline(row.name.to_owned(), body, text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(value.left() - ROW_GAP - name_left);
    let name = ui.painter().layout_job(job);
    let at = pos2(name_left, rect.center().y - name.size().y / 2.0);
    ui.painter().galley(at, name, text);
    // Inside the row: the rows touch, and a ring around one would cut
    // through the text of the next.
    let mut inside = response.clone();
    inside.rect = response.rect.shrink(4.0);
    crate::a11y::paint_focus_ring(ui, &inside);
    response
}
