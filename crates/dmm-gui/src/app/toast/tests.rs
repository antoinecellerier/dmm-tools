use super::*;
use crate::app::BigMeterMode;
use crate::app::test_support::{AppRun, click_at, test_app, to_rect};
use eframe::egui::accesskit::{NodeId, Role};
use eframe::egui::{Id, Rect, vec2};

/// A message long enough to need wrapping in any window this app opens,
/// and long enough that appending it to the top bar's status row would
/// have widened the row well past the window.
const LONG_MESSAGE: &str = "Nothing to export: record some samples first, \
    then choose where the CSV file should be written to on disk.";

/// The top bar and the toasts over it, in a `w` x `h` window.
fn toast_run(w: f32, h: f32) -> AppRun {
    let run = AppRun::new(test_app(), vec2(w, h), |app, ui| {
        let ctx = ui.ctx().clone();
        let mut anchor_top = ctx.content_rect().top();
        if app.big_meter_mode != BigMeterMode::Minimal {
            let top = egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
            anchor_top = top.response.rect.bottom();
        }
        app.show_toast(&ctx, anchor_top);
    });
    run.ctx.enable_accesskit();
    run
}

/// Three frames: an `Area` sizes itself from the previous one, and the bar's
/// row decision comes from cached widths.
fn settle(run: &mut AppRun) {
    run.frames(3);
}

fn toast_rect(run: &AppRun) -> Rect {
    egui::AreaState::load(&run.ctx, Id::unique("toast"))
        .expect("a visible toast registers an area")
        .rect()
}

/// Every node under `root`, however deep.
fn descendants(run: &AppRun, root: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        if let Some((_, n)) = run.nodes.iter().find(|(nid, _)| *nid == id) {
            for child in n.children() {
                out.push(*child);
                todo.push(*child);
            }
        }
    }
    out
}

/// Whether a screen reader finds the label reading `text` under a
/// `Role::Status` landmark.
fn status_landmark_holds(run: &AppRun, text: &str) -> bool {
    let reads = |id| {
        let mut nodes = run.nodes.iter();
        nodes.any(|(nid, n)| *nid == id && n.value() == Some(text))
    };
    let mut landmarks = run.nodes.iter().filter(|(_, n)| n.role() == Role::Status);
    landmarks.any(|(id, _)| descendants(run, *id).into_iter().any(reads))
}

/// Where each card's close button was drawn, top to bottom.
fn close_buttons(run: &AppRun) -> Vec<Rect> {
    let mut rects: Vec<Rect> = run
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
        let mut run = toast_run(900.0, 600.0);
        run.app.big_meter_mode = mode;
        run.app.toasts.push(Toast::info("Exported 1234 samples"));
        settle(&mut run);
        let alone = run.text_rect("Exported 1234 samples");
        run.app.toasts.push(Toast::error(LONG_MESSAGE));
        settle(&mut run);
        for text in ["Exported 1234 samples", LONG_MESSAGE] {
            assert!(
                status_landmark_holds(&run, text),
                "{mode:?}: no Status landmark holds {text:?}"
            );
        }
        let (older, newer) = (
            run.text_rect("Exported 1234 samples"),
            run.text_rect(LONG_MESSAGE),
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
        let closes = close_buttons(&run);
        assert_eq!(closes.len(), 2, "{mode:?}");
        assert_eq!(closes[0].right(), closes[1].right(), "{mode:?}");
    }
}

/// A card's × closes that card and no other.
#[test]
fn a_close_button_dismisses_its_own_card() {
    let mut run = toast_run(900.0, 600.0);
    for message in ["oldest", "middle", "newest"] {
        run.app.toasts.push(Toast::error(message));
    }
    settle(&mut run);
    let closes = close_buttons(&run);
    assert_eq!(closes.len(), 3);
    run.frame(click_at(closes[1].center()));
    assert_eq!(run.app.toasts.messages(), ["oldest", "newest"]);
    // The card under it kept its button: one more click closes it.
    settle(&mut run);
    let closes = close_buttons(&run);
    run.frame(click_at(closes[1].center()));
    assert_eq!(run.app.toasts.messages(), ["newest"]);
}

/// With the pointer over the stack nothing in it moves or runs out: a
/// click on its way to a × lands on the card it was aimed at. A new
/// message goes under the others, a repeat stays where its card was, and
/// the clocks wait until the pointer leaves.
#[test]
fn a_stack_under_the_pointer_holds_still() {
    let mut run = toast_run(900.0, 600.0);
    for message in ["oldest", "middle", "newest"] {
        run.app.toasts.push(Toast::error(message));
    }
    settle(&mut run);
    let closes = close_buttons(&run);
    let aim = closes[1].center();
    run.frame(vec![egui::Event::PointerMoved(aim)]);
    assert!(run.app.toasts.held_at.is_some(), "the pointer is over it");

    let clock = run.app.toasts.cards[1].shown_at;
    run.app.toasts.push(Toast::info("news"));
    run.app.toasts.push(Toast::error("oldest"));
    settle(&mut run);
    assert_eq!(
        run.app.toasts.messages(),
        ["news", "oldest", "middle", "newest"]
    );
    assert_eq!(close_buttons(&run)[..3], closes[..]);
    assert!(run.app.toasts.cards[2].shown_at > clock, "its clock ran");

    // A card past its time stays while the stack is held, and its ×
    // still closes the card it is on.
    let Some(long_ago) = Instant::now().checked_sub(CAUTION_DURATION) else {
        return;
    };
    run.app.toasts.cards[3].shown_at = Some(long_ago);
    run.app.toasts.expire();
    run.frame(click_at(aim));
    assert_eq!(run.app.toasts.messages(), ["news", "oldest", "newest"]);
    run.frame(vec![egui::Event::PointerGone]);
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
    let mut run = toast_run(900.0, 600.0);
    run.app.toasts.push(Toast::error("first"));
    run.frame(vec![]);
    let first = run.app.toasts.cards[0].shown_at;
    run.app.toasts.push(Toast::error("second"));
    assert_eq!(run.app.toasts.cards[1].remaining(), TOAST_DURATION);
    let before = Instant::now();
    run.frame(vec![]);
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
    let mut run = toast_run(420.0, 300.0);
    for n in 1..=MAX_TOASTS {
        let message = format!("Exported run {n} to the measurements folder");
        run.app.toasts.push(Toast::info(message));
        // As an import's progress is, raised afresh before each frame.
        run.app
            .toasts
            .push(Toast::info("Importing").replacing(ToastSlot::Import));
        run.frame(vec![]);
    }
    settle(&mut run);
    let left = run.app.toasts.messages().len();
    assert!((1..MAX_TOASTS).contains(&left), "{left} cards left");
    let stack = toast_rect(&run);
    // Half of what is under the bar.
    let room = run.screen().bottom() - stack.top() + TOAST_MARGIN;
    assert!(
        stack.height() <= room * STACK_HEIGHT_SHARE,
        "the stack {stack:?} takes over half of {room} pt"
    );
    assert_eq!(run.app.toasts.messages().last(), Some(&"Importing"));
}

/// A failure or a caution is not what makes room: the settings file that
/// could not be read stays when detection answers a moment later, in a
/// window where half the height holds one card.
#[test]
fn a_short_window_keeps_a_failure_under_newer_news() {
    let mut run = toast_run(300.0, 160.0);
    run.app.toasts.push(Toast::info("an earlier export"));
    run.app.toasts.push(Toast::error(LONG_MESSAGE));
    run.app.toasts.push(Toast::caution("Two USB cables"));
    run.app.toasts.push(Toast::info("Detected the meter"));
    settle(&mut run);
    assert_eq!(
        run.app.toasts.messages(),
        [LONG_MESSAGE, "Two USB cables", "Detected the meter"]
    );
}

/// A tall window holds the whole stack, and it starts under the bar
/// rather than sliding up over it.
#[test]
fn a_full_stack_fits_a_tall_window_under_the_bar() {
    let mut run = toast_run(900.0, 600.0);
    run.app.toasts.push(Toast::error("one"));
    settle(&mut run);
    let top = toast_rect(&run).top();
    for n in 2..=MAX_TOASTS {
        run.app
            .toasts
            .push(Toast::error(format!("failure {n}: {LONG_MESSAGE}")));
    }
    settle(&mut run);
    assert_eq!(run.app.toasts.messages().len(), MAX_TOASTS);
    assert_eq!(toast_rect(&run).top(), top);
}

/// The whole point of moving the toast off the status row: its text no
/// longer counts towards the cached left-group width, which decides
/// whether the bar wraps to two rows and how narrow the window may get.
#[test]
fn a_toast_does_not_widen_the_top_bar() {
    let mut run = toast_run(900.0, 600.0);
    settle(&mut run);
    let quiet = run.app.bar.min_width();
    run.app.toasts.push(Toast::error(LONG_MESSAGE));
    settle(&mut run);
    assert_eq!(
        run.app.bar.min_width(),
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
        let mut run = toast_run(900.0, 600.0);
        run.app.big_meter_mode = mode;
        run.app.toasts.push(Toast::error("Exported 1234 samples"));
        settle(&mut run);
        assert!(
            status_landmark_holds(&run, "Exported 1234 samples"),
            "{mode:?}: no Status landmark holds the toast text"
        );
    }
}

/// The toast floats below the bar at the window's right edge, not over
/// the bar and not off the edge, and a long message stays a box rather
/// than a ribbon across a wide window.
#[test]
fn the_toast_sits_under_the_top_bar() {
    let mut run = toast_run(900.0, 600.0);
    run.app.toasts.push(Toast::error(LONG_MESSAGE));
    settle(&mut run);
    let toast = toast_rect(&run);
    assert!(
        toast.width() <= TOAST_MAX_WIDTH,
        "the toast {toast:?} is wider than the {TOAST_MAX_WIDTH} pt cap"
    );
    assert!(
        toast.right() <= run.screen().right() && toast.right() > run.screen().right() - 32.0,
        "the toast {toast:?} is not at the right edge of {:?}",
        run.screen()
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
    let mut run = toast_run(300.0, 240.0);
    run.app.toasts.push(Toast::error(LONG_MESSAGE));
    settle(&mut run);
    assert!(
        status_landmark_holds(&run, LONG_MESSAGE),
        "no Status landmark holds the toast text"
    );
    let bounds = run.text_rect(LONG_MESSAGE);
    assert!(
        run.screen().contains_rect(bounds),
        "the toast text {bounds:?} hangs out of the {:?} window",
        run.screen()
    );
    assert!(
        run.screen().contains_rect(toast_rect(&run)),
        "the toast box {:?} hangs out of the {:?} window",
        toast_rect(&run),
        run.screen()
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
    let mut run = toast_run(900.0, 600.0);
    run.app.toasts.push(Toast::error("Command failed"));
    let toast = run.app.toasts.latest().expect("the toast was set");
    assert!(!toast.expired(), "an undrawn toast expired");
    assert_eq!(toast.remaining(), TOAST_DURATION);

    let before = Instant::now();
    run.frame(vec![]);
    let shown_at = run.app.toasts.latest().and_then(|t| t.shown_at);
    assert!(
        shown_at.is_some_and(|at| at >= before),
        "drawing the toast did not start its clock"
    );
    let started = shown_at;
    run.frame(vec![]);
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
    let mut run = toast_run(900.0, 600.0);
    run.app.toasts.push(Toast::error(LONG_MESSAGE));
    settle(&mut run);
    let close = run.node_rect("Dismiss notification");
    assert!(
        toast_rect(&run).contains_rect(close),
        "the close button {close:?} is outside the toast {:?}",
        toast_rect(&run)
    );
    run.frame(click_at(close.center()));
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
