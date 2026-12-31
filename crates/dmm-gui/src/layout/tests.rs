use std::cell::Cell;
use std::rc::Rc;

use eframe::egui::{self, pos2, vec2};

use super::*;
use crate::app::test_support::{click_at, headless_frame, key_tap, test_app};
use crate::app::{App, styled_context};
use dmm_layout::Item;

/// A window `size` large, drawn from `tree` for as many frames as there are
/// `events`, with where things were in the last.
struct Window {
    ctx: egui::Context,
    app: App,
    size: egui::Vec2,
    time: f64,
}

impl Window {
    fn new(w: f32, h: f32) -> Self {
        Self {
            ctx: styled_context(),
            app: test_app(),
            size: vec2(w, h),
            time: 0.0,
        }
    }
    /// One frame of `tree`, and what `seen` makes of its layout.
    fn frame<R>(
        &mut self,
        events: Vec<egui::Event>,
        tree: &Node,
        seen: impl Fn(&dmm_layout::Found) -> R,
    ) -> R {
        let area = egui::Rect::from_min_size(pos2(0.0, 0.0), self.size);
        self.time += 1.0;
        let mut out = None;
        headless_frame(&self.ctx, Some(area), Some(self.time), events, |ui| {
            let layout = show(&mut self.app, ui, area, "test", tree);
            out = Some(seen(&layout));
        });
        out.unwrap()
    }
}

fn centre(r: dmm_layout::Rect) -> egui::Pos2 {
    pos2(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// A button that counts its clicks.
fn counting(name: &'static str, clicks: &Rc<Cell<u32>>) -> Node {
    let clicks = clicks.clone();
    let act = move |_: &mut App, _: &egui::Response| clicks.set(clicks.get() + 1);
    Node::from(button(name, text(name, pt(12.0)), act)).id(name)
}

/// Every piece is drawn in the place it was measured for: `show` checks each
/// in a test, at every size here.
#[test]
fn pieces_are_drawn_as_large_as_they_are_measured() {
    let clicks = Rc::default();
    for size in [11.0, 13.3, 18.0, 41.7, 96.0, 300.0] {
        for ppp in [1.0, 1.25, 1.5, 2.0, 2.625] {
            let mut window = Window::new(4000.0, 2000.0);
            window.ctx.set_pixels_per_point(ppp);
            let some = |words: &str| sized_text(pt(size), text(words, em(1.0, 11.0)));
            let tree: Node = column(vec![
                some("Statistics").into(),
                sized_text(pt(size), text("-220.00", em(1.0, 11.0)).mono()).into(),
                sized_text(pt(size), text("AC+DC µA ⚠", em(0.4, 11.0)).strong()).into(),
                row(vec![counting("Connect", &clicks).into(), some("V").into()]).into(),
            ]);
            // The new zoom counts from the second frame.
            for _ in 0..2 {
                window.frame(vec![], &tree, |_| ());
            }
        }
    }
}

#[test]
fn a_button_acts_where_it_is_drawn() {
    let clicks = Rc::default();
    let mut window = Window::new(400.0, 300.0);
    let tree: Node = column(vec![
        text("above", pt(12.0)).into(),
        counting("Connect", &clicks).into(),
    ]);
    let at = window.frame(vec![], &tree, |l| centre(l.place("Connect").unwrap()));
    window.frame(click_at(at), &tree, |_| ());
    window.frame(vec![], &tree, |_| ());
    assert_eq!(clicks.get(), 1);
}

/// What a part of the window holds goes on through a change of form around
/// it: the button keeps its id, and the focus with it.
#[test]
fn a_piece_keeps_the_focus_through_a_change_of_form() {
    let clicks = Rc::default();
    let tree = || -> Node {
        let word = || text("a rather long word", pt(12.0));
        choice(
            "form",
            vec![
                form(
                    "beside",
                    row(vec![word().into(), counting("Connect", &clicks).into()]),
                ),
                form("alone", counting("Connect", &clicks)),
            ],
        )
    };
    let mut window = Window::new(400.0, 100.0);
    let form = window.frame(vec![], &tree(), |l| l.form("form"));
    assert_eq!(form, Some("beside"));
    window.frame(key_tap(egui::Key::Tab), &tree(), |_| ());
    window.frame(vec![], &tree(), |_| ());
    let focus = window.ctx.memory(|m| m.focused());
    assert!(focus.is_some());
    window.size.x = 100.0;
    for _ in 0..3 {
        let form = window.frame(vec![], &tree(), |l| l.form("form"));
        assert_eq!(form, Some("alone"));
    }
    assert_eq!(window.ctx.memory(|m| m.focused()), focus);
}

#[test]
fn a_scrolled_button_is_clicked_where_it_is_seen() {
    let clicks = Rc::default();
    let mut window = Window::new(200.0, 100.0);
    let mut lines: Vec<Item<Piece>> = (0..20)
        .map(|n| text(format!("line {n}"), pt(12.0)).into())
        .collect();
    lines.push(counting("Last", &clicks).into());
    let tree: Node = page("page", column(lines));
    let place = window.frame(vec![], &tree, |l| l.place("Last").unwrap());
    assert!(place.y > 100.0);
    let wheel = |by: f32| egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    let over = egui::Event::PointerMoved(pos2(50.0, 50.0));
    window.frame(vec![over.clone()], &tree, |_| ());
    window.frame(vec![over, wheel(-5000.0)], &tree, |_| ());
    for _ in 0..5 {
        window.frame(vec![], &tree, |_| ());
    }
    // At the end of the page, its last line ends where the window does.
    let at = pos2(place.x + place.w / 2.0, 100.0 - place.h / 2.0);
    window.frame(click_at(at), &tree, |_| ());
    window.frame(vec![], &tree, |_| ());
    assert_eq!(clicks.get(), 1);
}

/// A page that fits has nothing to scroll, wherever between two pixels its
/// place starts and ends.
#[test]
fn a_page_that_fits_does_not_scroll() {
    let tree: Node = page("page", Node::from(text("line", pt(12.0))));
    for part in 0..20 {
        let mut window = Window::new(200.0, 100.0);
        let from = part as f32 / 20.0;
        let area = egui::Rect::from_min_max(pos2(0.0, from), pos2(200.0, 100.0));
        headless_frame(&window.ctx, None, None, vec![], |ui| {
            show(&mut window.app, ui, area, "test", &tree);
        });
        let page = scrolled(&window.ctx, "page").unwrap();
        let (all, seen) = (page.content_size.y, page.inner_rect.height());
        assert!(all <= seen, "from {from}: {all} in {seen}");
    }
}

/// Tab goes to what is out of sight too, and brings it into view.
#[test]
fn a_scrolled_part_follows_the_focus() {
    let clicks = Rc::default();
    let mut window = Window::new(200.0, 100.0);
    let mut lines: Vec<Item<Piece>> = (0..20)
        .map(|n| text(format!("line {n}"), pt(12.0)).into())
        .collect();
    lines.push(counting("Last", &clicks).into());
    let tree: Node = page("page", column(lines));
    let place = window.frame(vec![], &tree, |l| l.place("Last").unwrap());
    window.frame(key_tap(egui::Key::Tab), &tree, |_| ());
    for _ in 0..5 {
        window.frame(vec![], &tree, |_| ());
    }
    let seen = pos2(place.x + place.w / 2.0, 100.0 - place.h / 2.0);
    window.frame(click_at(seen), &tree, |_| ());
    window.frame(vec![], &tree, |_| ());
    assert_eq!(clicks.get(), 1);
}

/// A part one line high scrolls in that line, and what is under it is not
/// drawn over.
#[test]
fn a_part_one_line_high_stays_in_it() {
    let clicks = Rc::default();
    let rows = (0..10)
        .map(|n| text(format!("row {n}"), pt(12.0)).into())
        .collect();
    let tree: Node = column(vec![
        scroll("rows", 14.0, 1, column(rows)).into(),
        counting("Under", &clicks).into(),
    ]);
    let mut window = Window::new(200.0, 0.0);
    window.size.y = 40.0;
    let at = window.frame(vec![], &tree, |l| centre(l.place("Under").unwrap()));
    window.frame(click_at(at), &tree, |_| ());
    window.frame(vec![], &tree, |_| ());
    assert_eq!(clicks.get(), 1);
}

/// Folded and cut texts stay in their places as well.
#[test]
fn texts_that_give_way_stay_in_their_places() {
    let words = "Turn the dial to a voltage range, and connect the cable again";
    let tree: Node = column(vec![
        text(words, pt(13.0)).folds().into(),
        text(words, pt(13.0)).cut(30.0).into(),
        text(words, pt(13.0)).folds().strong().into(),
    ]);
    for w in [61.0, 100.3, 177.7, 240.0, 600.0] {
        for ppp in [1.0, 1.25, 1.5, 2.625] {
            let mut window = Window::new(w, 900.0);
            window.ctx.set_pixels_per_point(ppp);
            for _ in 0..2 {
                window.frame(vec![], &tree, |_| ());
            }
        }
    }
}

/// What egui keeps under an id made up inside a panel is found again when the
/// panel is drawn in another place, as it is each time the window changes
/// layout.
#[test]
fn a_panel_keeps_its_ids_in_another_place() {
    type Ids = Rc<std::cell::RefCell<Vec<egui::Id>>>;
    struct Nameless(Ids);
    impl Draw for Nameless {
        fn measure(&self, _ui: &egui::Ui) -> Measure {
            Measure::fixed(10.0, 10.0)
        }
        fn draw(&self, _app: &mut App, at: Slot<'_>) {
            let fold = at.ui.make_persistent_id("fold");
            self.0.borrow_mut().extend([at.ui.next_auto_id(), fold]);
        }
    }
    let ids = Ids::default();
    let panel = |name: &'static str| {
        let inside = piece(Nameless(ids.clone()));
        inside.inside(panel(("panel", name)))
    };
    let mut window = Window::new(400.0, 300.0);
    window.frame(vec![], &panel("reading"), |_| ());
    let alone = ids.take();
    let below = || {
        column(vec![
            text("above", pt(12.0)).into(),
            panel("reading").into(),
        ])
    };
    let tree = page("another column", below());
    window.frame(vec![], &tree, |_| ());
    assert_eq!(ids.take(), alone);
    window.frame(vec![], &panel("statistics"), |_| ());
    let other = ids.take();
    assert!(other.iter().all(|id| !alone.contains(id)));
}

/// A text is measured with zeros for its digits, which has to give what the
/// text itself would, beside anything a digit can stand by.
#[test]
fn a_text_is_as_wide_as_it_is_measured() {
    let beside = (' '..='~').chain("\u{a0}\u{202f}éàçüµ°Ωσ∆±×·–—…".chars());
    let pairs = beside.flat_map(|c| ('0'..='9').map(move |digit| format!("{digit}{c}{digit}")));
    let texts: Vec<String> = pairs.chain(["OL".into(), String::new()]).collect();
    let ctx = styled_context();
    for pixels_per_point in [1.0, 1.25, 2.625] {
        ctx.set_pixels_per_point(pixels_per_point);
        headless_frame(&ctx, None, None, vec![], |ui| {
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                let font = egui::FontId::new(14.0, family.clone());
                let line = ui.fonts_mut(|f| f.row_height(&font));
                for text in &texts {
                    let measured = measure_text(ui, text, pt(14.0), &family);
                    let color = egui::Color32::PLACEHOLDER;
                    let drawn =
                        ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), color));
                    assert_eq!(measured.width, drawn.size().x / 14.0, "{text:?}");
                    assert_eq!(measured.line, line / 14.0, "{text:?}");
                }
            }
        });
    }
}
