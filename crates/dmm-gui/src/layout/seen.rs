//! What was last drawn, for the tests.

use std::hash::Hash;
use std::sync::{Arc, Mutex};

use dmm_layout::Found;
use eframe::egui::{self, Context, Ui, Vec2};

use super::{Id, Node, id, show_across};

/// What a page came to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scrolled {
    pub(crate) content_size: egui::Vec2,
    pub(crate) inner_rect: egui::Rect,
    pub(crate) offset: egui::Vec2,
}

fn found_id(name: impl Hash) -> egui::Id {
    egui::Id::unique(("found", id(name).0))
}

fn scrolled_id(name: Id) -> egui::Id {
    egui::Id::unique(("scrolled", name.0))
}

pub(super) fn note(ctx: &Context, name: impl Hash, found: &Found) {
    ctx.data_mut(|d| d.insert_temp(found_id(name), found.clone()));
}

pub(super) fn note_scroll(
    ctx: &Context,
    name: Id,
    shown: &egui::scroll_area::ScrollAreaOutput<()>,
) {
    let seen = Scrolled {
        content_size: shown.content_size,
        inner_rect: shown.inner_rect,
        offset: shown.state.clamped_offset(),
    };
    ctx.data_mut(|d| d.insert_temp(scrolled_id(name), seen));
}

/// With `WHY=1` set, and `--nocapture`, a test prints why the choices of what
/// it lays out have the forms they do, each time that changes.
pub(super) fn say_why(ctx: &Context, name: impl Hash, why: impl FnOnce() -> Vec<String>) {
    if std::env::var_os("WHY").is_none() {
        return;
    }
    let (now, id) = (why(), egui::Id::unique(("why", id(name).0)));
    if ctx.data(|d| d.get_temp::<Vec<String>>(id)).as_ref() != Some(&now) {
        now.iter().for_each(|line| println!("{line}"));
        ctx.data_mut(|d| d.insert_temp(id, now));
    }
}

/// Lays a part of the window out in a place of another size, without drawing
/// it: with the room the last one held, or `true` for as if it were the first.
pub(crate) type Solve<'a> = dyn FnMut(Vec2, bool) -> Found + 'a;
type Look = Arc<Mutex<dyn FnMut(Id, &mut Solve<'_>) + Send>>;

fn look_id() -> egui::Id {
    egui::Id::unique("layout look")
}

/// Have `look` called with each part of the window as it is laid out.
pub(crate) fn look_into(ctx: &Context, look: impl FnMut(Id, &mut Solve<'_>) + Send + 'static) {
    let look: Look = Arc::new(Mutex::new(look));
    ctx.data_mut(|d| d.insert_temp(look_id(), look));
}

pub(crate) fn look_no_more(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Look>(look_id()));
}

pub(super) fn look(ctx: &Context, name: impl Hash, solve: &mut Solve<'_>) {
    if let Some(look) = ctx.data(|d| d.get_temp::<Look>(look_id())) {
        look.lock().expect("no look failed")(id(name), solve);
    }
}

/// What was last laid out under `name`.
pub(crate) fn found(ctx: &Context, name: impl Hash) -> Option<Found> {
    ctx.data(|d| d.get_temp(found_id(name)))
}

/// The page or scroll `name` as it was last drawn.
pub(crate) fn scrolled(ctx: &Context, name: impl Hash) -> Option<Scrolled> {
    ctx.data(|d| d.get_temp(scrolled_id(id(name))))
}

/// Draw a node as large as it is across `ui`, under a name of `ui`'s own.
pub(crate) fn show_plain<C: 'static>(app: &mut C, ui: &mut Ui, node: &Node<C>) {
    show_across(app, ui, ui.scope_id(), node);
}
