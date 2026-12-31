use super::*;
use crate::app::BigMeterMode;
use crate::app::test_support::{a11y, click_at, headless_frame, node_rect, test_app, to_rect};
use eframe::egui::accesskit::{Node, NodeId, Role};
use eframe::egui::{Id, Pos2, Rect, vec2};

/// A message long enough to need wrapping in any window this app opens,
/// and long enough that appending it to the top bar's status row would
/// have widened the row well past the window.
const LONG_MESSAGE: &str = "Nothing to export: record some samples first, \
    then choose where the CSV file should be written to on disk.";

/// What one headless frame left behind.
struct ToastFrame {
    nodes: Vec<(NodeId, Node)>,
}

/// The top bar and the toast over it, in `App::ui`'s order, driven a
/// frame at a time in a `w` x `h` window.
struct ToastRun {
    app: App,
    ctx: egui::Context,
    screen: Rect,
    /// Jumps a second per frame, so egui's fade-in — a fraction of a
    /// second — has always finished by the next one.
    seconds: f64,
}

impl ToastRun {
    fn new(w: f32, h: f32) -> Self {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        Self {
            app: test_app(),
            ctx,
            screen: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
            seconds: 0.0,
        }
    }

    /// The panels-then-overlay order `App::ui` uses, including the
    /// anchor it hands the toast.
    fn frame(&mut self) -> ToastFrame {
        self.frame_with(Vec::new())
    }

    /// One frame with `events` delivered to it.
    fn frame_with(&mut self, events: Vec<egui::Event>) -> ToastFrame {
        self.seconds += 1.0;
        let app = &mut self.app;
        let minimal = app.big_meter_mode == BigMeterMode::Minimal;
        let out = headless_frame(
            &self.ctx,
            Some(self.screen),
            Some(self.seconds),
            events,
            |ui| {
                let ctx = ui.ctx().clone();
                let mut anchor_top = ctx.content_rect().top();
                if !minimal {
                    let top = egui::Panel::top("top_bar").show(ui, |ui| {
                        app.show_top_bar(ui);
                    });
                    anchor_top = top.response.rect.bottom();
                }
                app.show_toast(&ctx, anchor_top);
            },
        );
        ToastFrame {
            nodes: a11y(&out).0,
        }
    }

    /// Three frames: an `Area` sizes itself from the previous one, and
    /// the bar's row decision comes from cached widths.
    fn settle(&mut self) -> ToastFrame {
        self.frame();
        self.frame();
        self.frame()
    }

    fn show_toast(&mut self, message: &str) {
        self.app.toasts.push(Toast::error(message));
    }

    /// The space the stack may take: half of what is under the bar.
    fn stack_budget(&self) -> f32 {
        (self.screen.bottom() - self.toast_rect().top() + TOAST_MARGIN) * STACK_HEIGHT_SHARE
    }

    /// The window width the bar's left group fitted last frame — the
    /// number that decides whether the bar wraps to two rows, and feeds
    /// the window's minimum width.
    fn bar_left_width(&self) -> f32 {
        self.app.bar.min_width()
    }

    fn toast_rect(&self) -> Rect {
        egui::AreaState::load(&self.ctx, Id::unique("toast"))
            .expect("a visible toast registers an area")
            .rect()
    }
}

/// Every node under `root`, however deep.
fn descendants(nodes: &[(NodeId, Node)], root: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        if let Some((_, n)) = nodes.iter().find(|(nid, _)| *nid == id) {
            for child in n.children() {
                out.push(*child);
                todo.push(*child);
            }
        }
    }
    out
}

/// The label a screen reader finds under a `Role::Status` landmark. A
/// label carries its text as the node's value, not its label.
fn status_landmark_holding(frame: &ToastFrame, text: &str) -> Option<NodeId> {
    frame
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Status)
        .find(|(id, _)| {
            descendants(&frame.nodes, *id).iter().any(|child| {
                frame
                    .nodes
                    .iter()
                    .any(|(nid, n)| nid == child && n.value() == Some(text))
            })
        })
        .map(|(id, _)| *id)
}

/// Where the toast's own text sits, as AccessKit reports it. A label
/// carries its text as the node's value, and only the widget nodes carry
/// bounds — the landmark scope around it has none.
fn text_bounds(frame: &ToastFrame, text: &str) -> Rect {
    node_rect(&frame.nodes, |n| n.value() == Some(text)).expect("the toast label is in the tree")
}

/// Where the node with this accessible label was drawn.
fn labelled_bounds(frame: &ToastFrame, label: &str) -> Rect {
    node_rect(&frame.nodes, |n| n.label() == Some(label))
        .unwrap_or_else(|| panic!("no node labelled {label:?} in the tree"))
}

/// Where each card's close button was drawn, top to bottom.
fn close_buttons(frame: &ToastFrame) -> Vec<Rect> {
    let mut rects: Vec<Rect> = frame
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some("Dismiss notification"))
        .filter_map(|(_, n)| n.bounds())
        .map(to_rect)
        .collect();
    rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rects
}

/// A card that has been up its full time, or `None` where the monotonic
/// clock started less than that ago.
fn stale(toast: Toast) -> Option<Toast> {
    let long_ago = Instant::now().checked_sub(CAUTION_DURATION)?;
    Some(Toast {
        shown_at: Some(long_ago),
        ..toast
    })
}

/// Mashing a button that fails raises the same failure each time: one
/// card says it, as the newest, with its full time again.
#[test]
fn a_repeat_takes_its_cards_place() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::error("HOLD failed"));
    toasts.push(Toast::info("Copied"));
    toasts.cards[0].shown_at = Some(Instant::now());
    let id = toasts.cards[0].id;
    toasts.push(Toast::error("HOLD failed"));
    assert_eq!(toasts.messages(), ["Copied", "HOLD failed"]);
    let repeat = toasts.latest().expect("the repeat");
    assert_eq!(repeat.id, id, "the card's widgets changed id");
    assert_eq!(repeat.remaining(), TOAST_DURATION);
    // The same words as another kind of news are other news.
    toasts.push(Toast::info("HOLD failed"));
    assert_eq!(toasts.messages().len(), 3);
}

/// A control says where it stands now: its last word goes, whatever it
/// said, and other news stays.
#[test]
fn a_slot_holds_one_card() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::info("Alarm on").replacing(ToastSlot::Alarm));
    let id = toasts.cards[0].id;
    toasts.push(Toast::info("Scale on").replacing(ToastSlot::Scale));
    toasts.push(Toast::info("Exported"));
    toasts.push(Toast::error("Low limit above high").replacing(ToastSlot::Alarm));
    assert_eq!(
        toasts.messages(),
        ["Scale on", "Exported", "Low limit above high"]
    );
    assert_eq!(toasts.latest().map(|t| t.id), Some(id));
    // A card it also repeats goes with the slot's.
    toasts.push(Toast::info("Alarm off"));
    toasts.push(Toast::info("Alarm on").replacing(ToastSlot::Alarm));
    toasts.push(Toast::info("Alarm off").replacing(ToastSlot::Alarm));
    assert_eq!(toasts.messages(), ["Scale on", "Exported", "Alarm off"]);
    // Another control taking the alarm down takes its word down too.
    toasts.retire(ToastSlot::Alarm);
    assert_eq!(toasts.messages(), ["Scale on", "Exported"]);
}

/// Past the bound the oldest plain news goes, then the oldest caution;
/// with only failures behind the newest, the oldest of them.
#[test]
fn a_full_stack_drops_old_news_before_a_failure() {
    let mut toasts = Toasts::default();
    toasts.push(Toast::error("first failure"));
    toasts.push(Toast::info("news"));
    for n in 2..=MAX_TOASTS {
        toasts.push(Toast::error(format!("failure {n}")));
    }
    assert_eq!(toasts.messages().len(), MAX_TOASTS);
    assert_eq!(toasts.messages()[0], "first failure", "news goes first");
    assert!(!toasts.messages().contains(&"news"));
    toasts.cards[1] = Toast::caution("a caution");
    toasts.push(Toast::error("one more failure"));
    assert!(!toasts.messages().contains(&"a caution"));
    assert_eq!(toasts.messages()[1], "failure 3");
    toasts.push(Toast::info("the newest stays"));
    assert_eq!(toasts.messages().len(), MAX_TOASTS);
    assert_eq!(toasts.messages()[0], "failure 3");
    assert_eq!(
        toasts.latest().map(|t| &*t.message),
        Some("the newest stays")
    );
}

/// Each card runs its own clock: one past its time goes and the others
/// stay, and a push sweeps too — toasts are raised while the window is
/// hidden — so a card past its time does not absorb a repeat.
#[test]
fn a_card_expires_on_its_own() {
    let Some(old) = stale(Toast::info("Exported")) else {
        return;
    };
    let mut toasts = Toasts::default();
    toasts.push(Toast::error("Export failed"));
    toasts.cards.push(old);
    toasts.expire();
    assert_eq!(toasts.messages(), ["Export failed"]);

    let Some(old) = stale(Toast::info("Exported")) else {
        return;
    };
    toasts.cards.insert(0, Toast { id: 99, ..old });
    toasts.push(Toast::info("Exported"));
    assert_eq!(toasts.messages(), ["Export failed", "Exported"]);
    assert_ne!(toasts.latest().map(|t| t.id), Some(99));
}

/// Two messages a second apart are both on screen, each a landmark of
/// its own, the newest where the single toast has always been and the
/// older one under it at the same width.
#[test]
fn toasts_stack_newest_on_top_in_every_layout() {
    for mode in [BigMeterMode::Off, BigMeterMode::Minimal] {
        let mut run = ToastRun::new(900.0, 600.0);
        run.app.big_meter_mode = mode;
        run.app.toasts.push(Toast::info("Exported 1234 samples"));
        let frame = run.settle();
        let alone = text_bounds(&frame, "Exported 1234 samples");
        run.show_toast(LONG_MESSAGE);
        let frame = run.settle();
        for text in ["Exported 1234 samples", LONG_MESSAGE] {
            assert!(
                status_landmark_holding(&frame, text).is_some(),
                "{mode:?}: no Status landmark holds {text:?}"
            );
        }
        let (older, newer) = (
            text_bounds(&frame, "Exported 1234 samples"),
            text_bounds(&frame, LONG_MESSAGE),
        );
        assert_eq!(newer.top(), alone.top(), "{mode:?}: the newest moved");
        assert!(
            newer.bottom() < older.top(),
            "{mode:?}: {newer:?} {older:?}"
        );
        assert_eq!(
            newer.left(),
            older.left(),
            "{mode:?}: cards differ in width"
        );
        let closes = close_buttons(&frame);
        assert_eq!(closes.len(), 2, "{mode:?}");
        assert_eq!(closes[0].right(), closes[1].right(), "{mode:?}");
    }
}

/// A card's × closes that card and no other.
#[test]
fn a_close_button_dismisses_its_own_card() {
    let mut run = ToastRun::new(900.0, 600.0);
    for message in ["oldest", "middle", "newest"] {
        run.show_toast(message);
    }
    let frame = run.settle();
    let closes = close_buttons(&frame);
    assert_eq!(closes.len(), 3);
    run.frame_with(click_at(closes[1].center()));
    assert_eq!(run.app.toasts.messages(), ["oldest", "newest"]);
    // The card under it kept its button: one more click closes it.
    let frame = run.settle();
    let closes = close_buttons(&frame);
    run.frame_with(click_at(closes[1].center()));
    assert_eq!(run.app.toasts.messages(), ["newest"]);
}

/// With the pointer over the stack nothing in it moves or runs out: a
/// click on its way to a × lands on the card it was aimed at. A new
/// message goes under the others, a repeat stays where its card was, and
/// the clocks wait until the pointer leaves.
#[test]
fn a_stack_under_the_pointer_holds_still() {
    let mut run = ToastRun::new(900.0, 600.0);
    for message in ["oldest", "middle", "newest"] {
        run.show_toast(message);
    }
    let frame = run.settle();
    let closes = close_buttons(&frame);
    let aim = closes[1].center();
    run.frame_with(vec![egui::Event::PointerMoved(aim)]);
    assert!(run.app.toasts.held_at.is_some(), "the pointer is over it");

    let clock = run.app.toasts.cards[1].shown_at;
    run.app.toasts.push(Toast::info("news"));
    run.show_toast("oldest");
    let frame = run.settle();
    assert_eq!(
        run.app.toasts.messages(),
        ["news", "oldest", "middle", "newest"]
    );
    assert_eq!(close_buttons(&frame)[..3], closes[..]);
    assert!(run.app.toasts.cards[2].shown_at > clock, "its clock ran");

    // A card past its time stays while the stack is held, and its ×
    // still closes the card it is on.
    let Some(long_ago) = Instant::now().checked_sub(CAUTION_DURATION) else {
        return;
    };
    run.app.toasts.cards[3].shown_at = Some(long_ago);
    run.app.toasts.expire();
    run.frame_with(click_at(aim));
    assert_eq!(run.app.toasts.messages(), ["news", "oldest", "newest"]);
    run.frame_with(vec![egui::Event::PointerGone]);
    assert!(run.app.toasts.held_at.is_none());
    run.app.toasts.expire();
    assert_eq!(run.app.toasts.messages(), ["news", "oldest"]);
}

/// A held stack that is full still keeps to its bound.
#[test]
fn a_held_stack_stays_within_its_bound() {
    let mut toasts = Toasts {
        held_at: Some(Instant::now()),
        ..Toasts::default()
    };
    for n in 1..=MAX_TOASTS + 2 {
        toasts.push(Toast::info(format!("news {n}")));
    }
    assert_eq!(toasts.messages().len(), MAX_TOASTS);
    assert_eq!(toasts.messages()[0], format!("news {}", MAX_TOASTS + 2));
}

/// A card raised later starts its own clock at its own first frame.
#[test]
fn each_card_runs_its_clock_from_its_first_frame() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.show_toast("first");
    run.frame();
    let first = run.app.toasts.cards[0].shown_at;
    run.show_toast("second");
    assert_eq!(run.app.toasts.cards[1].remaining(), TOAST_DURATION);
    let before = Instant::now();
    run.frame();
    assert_eq!(run.app.toasts.cards[0].shown_at, first);
    assert!(
        run.app.toasts.cards[1]
            .shown_at
            .is_some_and(|at| at >= before)
    );
}

/// In a short window the stack keeps to half the height under the bar,
/// so what is under it stays mostly in view: older news goes and the
/// newest stays, as it does when it alone is taller than that.
#[test]
fn the_stack_keeps_to_half_the_height_under_the_bar() {
    let mut run = ToastRun::new(420.0, 300.0);
    for n in 1..=MAX_TOASTS {
        let message = format!("Exported run {n} to the measurements folder");
        run.app.toasts.push(Toast::info(message));
        // As an import's progress is, raised afresh before each frame.
        run.app
            .toasts
            .push(Toast::info("Importing").replacing(ToastSlot::Import));
        run.frame();
    }
    run.settle();
    let left = run.app.toasts.messages().len();
    assert!((1..MAX_TOASTS).contains(&left), "{left} cards left");
    assert!(
        run.toast_rect().height() <= run.stack_budget(),
        "the stack {:?} is over its {} pt",
        run.toast_rect(),
        run.stack_budget()
    );
    assert_eq!(run.app.toasts.messages().last(), Some(&"Importing"));
}

/// A failure or a caution is not what makes room: the settings file that
/// could not be read stays when detection answers a moment later, in a
/// window where half the height holds one card.
#[test]
fn a_short_window_keeps_a_failure_under_newer_news() {
    let mut run = ToastRun::new(300.0, 160.0);
    run.app.toasts.push(Toast::info("an earlier export"));
    run.show_toast(LONG_MESSAGE);
    run.app.toasts.push(Toast::caution("Two USB cables"));
    run.app.toasts.push(Toast::info("Detected the meter"));
    run.settle();
    assert_eq!(
        run.app.toasts.messages(),
        [LONG_MESSAGE, "Two USB cables", "Detected the meter"]
    );
}

/// A tall window holds the whole stack, and it starts under the bar
/// rather than sliding up over it.
#[test]
fn a_full_stack_fits_a_tall_window_under_the_bar() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.show_toast("one");
    run.settle();
    let top = run.toast_rect().top();
    for n in 2..=MAX_TOASTS {
        run.show_toast(&format!("failure {n}: {LONG_MESSAGE}"));
    }
    run.settle();
    assert_eq!(run.app.toasts.messages().len(), MAX_TOASTS);
    assert_eq!(run.toast_rect().top(), top);
}

/// The whole point of moving the toast off the status row: its text no
/// longer counts towards the cached left-group width, which decides
/// whether the bar wraps to two rows and how narrow the window may get.
#[test]
fn a_toast_does_not_widen_the_top_bar() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.settle();
    let quiet = run.bar_left_width();
    run.show_toast(LONG_MESSAGE);
    run.settle();
    assert_eq!(
        run.bar_left_width(),
        quiet,
        "the toast widened the bar's left group"
    );
}

/// Assistive tech still finds the message: a Status landmark carries it,
/// in the normal layout and in minimal mode, where there is no bar to
/// hang it on at all.
#[test]
fn the_toast_is_a_status_landmark_in_every_layout() {
    for mode in [BigMeterMode::Off, BigMeterMode::Minimal] {
        let mut run = ToastRun::new(900.0, 600.0);
        run.app.big_meter_mode = mode;
        run.show_toast("Exported 1234 samples");
        let frame = run.settle();
        assert!(
            status_landmark_holding(&frame, "Exported 1234 samples").is_some(),
            "{mode:?}: no Status landmark holds the toast text"
        );
    }
}

/// The toast floats below the bar at the window's right edge, not over
/// the bar and not off the edge, and a long message stays a box rather
/// than a ribbon across a wide window.
#[test]
fn the_toast_sits_under_the_top_bar() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.show_toast(LONG_MESSAGE);
    run.settle();
    let toast = run.toast_rect();
    assert!(
        toast.width() <= TOAST_MAX_WIDTH,
        "the toast {toast:?} is wider than the {TOAST_MAX_WIDTH} pt cap"
    );
    assert!(
        toast.right() <= run.screen.right() && toast.right() > run.screen.right() - 32.0,
        "the toast {toast:?} is not at the right edge of {:?}",
        run.screen
    );
    // The default top bar is one row of buttons; the toast starts below
    // it, whatever that row measures.
    assert!(
        toast.top() > 24.0,
        "the toast {toast:?} overlaps the top bar"
    );
}

/// A long message wraps instead of running off the edge of a small
/// window — the failure the status row had, where the row's horizontal
/// layout extends rather than wraps.
#[test]
fn a_long_toast_wraps_into_a_small_window() {
    let mut run = ToastRun::new(300.0, 240.0);
    run.show_toast(LONG_MESSAGE);
    let frame = run.settle();
    assert!(
        status_landmark_holding(&frame, LONG_MESSAGE).is_some(),
        "no Status landmark holds the toast text"
    );
    let bounds = text_bounds(&frame, LONG_MESSAGE);
    assert!(
        run.screen.contains_rect(bounds),
        "the toast text {bounds:?} hangs out of the {:?} window",
        run.screen
    );
    assert!(
        run.screen.contains_rect(run.toast_rect()),
        "the toast box {:?} hangs out of the {:?} window",
        run.toast_rect(),
        run.screen
    );
}

/// A toast is up for its whole duration and gone after it, whatever
/// its kind.
#[test]
fn a_toast_expires_after_its_duration() {
    let fresh = Toast {
        shown_at: Some(Instant::now()),
        ..Toast::info("Exported 1234 samples")
    };
    assert!(!fresh.expired());
    assert!(fresh.remaining() > TOAST_DURATION - Duration::from_secs(1));
    let Some(long_ago) = Instant::now().checked_sub(TOAST_DURATION) else {
        return; // the monotonic clock started less than that ago
    };
    let old = Toast {
        shown_at: Some(long_ago),
        ..Toast::error("Export failed")
    };
    assert!(old.expired());
    assert_eq!(old.remaining(), Duration::ZERO);
    // The ring around the × is whole before the first frame and gone
    // at the end.
    assert_eq!(Toast::caution("Two cables").left(), 1.0);
    assert!(fresh.left() > 0.8 && fresh.left() <= 1.0);
    assert_eq!(old.left(), 0.0);
}

/// A toast raised while the window is hidden waits for its first frame:
/// however long ago it was built, it has its full time once drawn.
#[test]
fn a_toast_runs_its_clock_from_its_first_frame() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.show_toast("Command failed");
    let toast = run.app.toasts.latest().expect("the toast was set");
    assert!(!toast.expired(), "an undrawn toast expired");
    assert_eq!(toast.remaining(), TOAST_DURATION);

    let before = Instant::now();
    run.frame();
    let shown_at = run.app.toasts.latest().and_then(|t| t.shown_at);
    assert!(
        shown_at.is_some_and(|at| at >= before),
        "drawing the toast did not start its clock"
    );
    let started = shown_at;
    run.frame();
    assert_eq!(
        run.app.toasts.latest().and_then(|t| t.shown_at),
        started,
        "a later frame restarted the clock"
    );
}

/// Eight seconds is long enough to read a buffer-full warning and too
/// long to sit under an export path already read: the × closes it.
#[test]
fn the_close_button_dismisses_the_toast() {
    let mut run = ToastRun::new(900.0, 600.0);
    run.show_toast(LONG_MESSAGE);
    let frame = run.settle();
    let close = labelled_bounds(&frame, "Dismiss notification");
    assert!(
        run.toast_rect().contains_rect(close),
        "the close button {close:?} is outside the toast {:?}",
        run.toast_rect()
    );
    run.frame_with(click_at(close.center()));
    assert!(
        run.app.toasts.is_empty(),
        "the toast survived its close button"
    );
}

/// A glyph the fonts lack is drawn as a box, which says nothing about
/// the news; egui's bundled fonts have no light check mark, only the
/// heavy one.
#[test]
fn the_glyphs_have_fonts() {
    crate::app::test_support::assert_glyphs_drawn(
        egui::FontId::proportional(14.0),
        &[OK_GLYPH, CAUTION_GLYPH, ERROR_GLYPH],
    );
}
