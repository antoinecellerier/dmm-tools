use super::*;
use crate::app::test_support::{a11y, click_frames, headless_frame, key_tap, test_app, to_rect};

use crate::app::language::LanguageChoice;
use crate::app::update_check::{Tag, UpdateCheck};
use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{Pos2, Rect, vec2};

/// The settings rows laid out under the real bar row.
struct SettingsFrame {
    ctx: egui::Context,
    /// Where the bar row ends: the rows must start below it.
    bar_bottom: f32,
    /// The whole top panel: the bar row, the rows and the frame around them.
    panel: Rect,
    scrolled: ScrollAreaOutput<()>,
    /// The AccessKit tree, empty unless the run enabled it.
    nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
    /// The AccessKit node with keyboard focus, when the run enabled it.
    focus: Option<egui::accesskit::NodeId>,
}

/// An open settings panel in a `w` x `h` window, driven a frame at a
/// time. The bar row is the app's own, since one bug this guards against
/// is the rows being laid over it.
struct SettingsRun {
    app: App,
    ctx: egui::Context,
    /// The window, in OS logical points: egui's points at 100% zoom.
    screen: Rect,
    /// Jumps a second per frame, so egui's scroll animation — a few
    /// hundred milliseconds — has always finished by the next one.
    seconds: f64,
}

impl SettingsRun {
    fn new(w: f32, h: f32) -> Self {
        let mut app = test_app();
        app.settings_open = true;
        // As a downloaded build, which has one row more, and with its
        // notice on the bar — forced, so nothing is fetched or saved.
        app.update_check = UpdateCheck::new(Tag::parse("v9.9.9"));
        Self {
            app,
            ctx: crate::app::styled_context(),
            screen: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
            seconds: 0.0,
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> SettingsFrame {
        self.frame_after(1.0, events)
    }

    /// A frame `secs` after the previous one.
    fn frame_after(&mut self, secs: f64, events: Vec<egui::Event>) -> SettingsFrame {
        let mut bar_bottom = 0.0;
        let mut panel = Rect::NOTHING;
        let mut scrolled = None;
        let app = &mut self.app;
        self.seconds += secs;
        // In points, as egui-winit passes it: the window's size over the
        // scale, so a zoom shrinks it as on screen.
        let screen =
            Rect::from_min_size(Pos2::ZERO, self.screen.size() / self.ctx.pixels_per_point());
        let out = headless_frame(&self.ctx, Some(screen), Some(self.seconds), events, |ui| {
            // As the app does at the start of every frame.
            app.apply_zoom(ui.ctx());
            panel = egui::Panel::top("top_bar")
                .show(ui, |ui| {
                    app.show_top_bar(ui);
                    bar_bottom = ui.min_rect().bottom();
                    scrolled = app.show_settings_panel(ui);
                })
                .response
                .rect;
        });
        let (nodes, focus) = a11y(&out);
        SettingsFrame {
            ctx: self.ctx.clone(),
            bar_bottom,
            panel,
            scrolled: scrolled.expect("the settings are open"),
            nodes,
            focus,
        }
    }

    /// Click `pos` the way a mouse does — move, press, release on
    /// successive frames — and return the release frame. The release
    /// follows the press within egui's click window, not a second later.
    fn click(&mut self, pos: Pos2) -> SettingsFrame {
        let [moved, pressed, released] = click_frames(pos, egui::PointerButton::Primary);
        self.frame(moved);
        self.frame(pressed);
        self.frame_after(0.1, released)
    }
}

/// Where a widget sits, as AccessKit reports it: a button carries its
/// text as the node's label, a label as its value.
fn node_bounds(frame: &SettingsFrame, text: &str) -> egui::accesskit::Rect {
    frame
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
        .and_then(|(_, n)| n.bounds())
        .unwrap_or_else(|| panic!("no {text:?} widget in the settings"))
}

/// After three headless frames — a panel sizes itself from the previous
/// frame, so the first one alone proves nothing.
fn settings_panel(w: f32, h: f32) -> SettingsFrame {
    let mut run = SettingsRun::new(w, h);
    run.frame(vec![]);
    run.frame(vec![]);
    run.frame(vec![])
}

/// Whether the focused node is one named `label`, as its label or as its
/// value, which is how the Device box names the selected meter.
fn focused_on(frame: &SettingsFrame, label: &str) -> bool {
    frame.nodes.iter().any(|(id, n)| {
        (n.label() == Some(label) || n.value() == Some(label)) && frame.focus == Some(*id)
    })
}

/// Whether the focused node is the Device list's entry for `name`, its
/// label the name and then its support level, whatever that is.
fn focused_on_entry(frame: &SettingsFrame, name: &str) -> bool {
    let prefix = format!("{name} (");
    frame.nodes.iter().any(|(id, n)| {
        n.label().is_some_and(|l| l.starts_with(&prefix)) && frame.focus == Some(*id)
    })
}

/// Whether the open Device list is drawn: its Auto-detect entry is.
fn device_list_open(frame: &SettingsFrame) -> bool {
    frame.nodes.iter().any(|(_, n)| {
        n.label() == Some("Auto-detect") && n.role() != egui::accesskit::Role::ComboBox
    })
}

/// A settings run with the **Device** list opened from the keyboard:
/// Tab to the box, then Space, as a keyboard user opens it.
fn open_device_list(run: &mut SettingsRun) -> SettingsFrame {
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let mut reached = false;
    for _ in 0..60 {
        let frame = run.frame(key_tap(egui::Key::Tab));
        if focused_on(&frame, "Device") {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab never reached the Device box");
    run.frame(key_tap(egui::Key::Space));
    run.frame(vec![])
}

/// The **Bluetooth device** list scans as it opens, shows what the scan
/// heard under Auto, and Enter saves the focused device, by the keyboard
/// alone.
#[test]
fn the_bluetooth_device_list_scans_and_picks() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    // Two made-up devices in place of the radio's.
    run.app.bluetooth.scenario = Some(2);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let reached = (0..60).any(|_| {
        let frame = run.frame(key_tap(egui::Key::Tab));
        focused_on(&frame, "Bluetooth device")
    });
    assert!(reached, "Tab never reached the Bluetooth device box");
    run.frame(key_tap(egui::Key::Space));
    let listed = |frame: &SettingsFrame, name: &str| {
        frame.nodes.iter().any(|(_, n)| n.label() == Some(name))
    };
    let heard = (0..500).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(2));
        let frame = run.frame(vec![]);
        listed(&frame, "CM2100B")
    });
    assert!(heard, "the scan's devices never reached the list");
    // The list closed and opened again to take its new height, with
    // focus back on Auto, the live entry.
    let frame = run.frame(vec![]);
    assert!(listed(&frame, "Living Room Speaker"));
    run.frame(key_tap(egui::Key::ArrowDown));
    run.frame(key_tap(egui::Key::Enter));
    let frame = run.frame(vec![]);
    let chosen = run
        .app
        .settings
        .shared
        .bluetooth_device
        .as_ref()
        .expect("a choice");
    assert_eq!(chosen.name, "CM2100B");
    assert_eq!(chosen.selector, "12:34:56:78:9A:00");
    assert!(
        !listed(&frame, "Living Room Speaker"),
        "the list stayed open"
    );
}

/// Opened from the keyboard, the list puts focus on the selected meter,
/// so Enter picks it and a screen reader names it, with no Tab first.
#[test]
fn the_device_list_opens_on_the_selected_meter() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    let frame = open_device_list(&mut run);
    assert!(device_list_open(&frame), "Space did not open the list");
    assert!(
        focused_on_entry(&frame, "UNI-T UT61E+"),
        "focus is not on the selected meter"
    );
}

/// Down follows the brand's column, Right jumps to the next column over
/// — UNI-T to Voltcraft at this width — and Left comes back.
#[test]
fn arrows_walk_the_device_list_down_and_across() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    let frame = run.frame(key_tap(egui::Key::ArrowDown));
    assert!(focused_on_entry(&frame, "UNI-T UT71A"));
    let frame = run.frame(key_tap(egui::Key::ArrowRight));
    assert!(
        focused_on_entry(&frame, "Voltcraft VC891"),
        "Right left the row"
    );
    let frame = run.frame(key_tap(egui::Key::ArrowLeft));
    assert!(focused_on_entry(&frame, "UNI-T UT71A"));
}

/// Enter picks the focused meter: saved as the device, the list closed
/// and the keyboard back on the box.
#[test]
fn enter_picks_the_focused_meter() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    run.frame(key_tap(egui::Key::ArrowDown));
    run.frame(key_tap(egui::Key::Enter));
    let frame = run.frame(vec![]);
    assert_eq!(run.app.settings.shared.device_family, "ut71a");
    assert!(!device_list_open(&frame), "the list stayed open");
    let (id, node) = frame
        .nodes
        .iter()
        .find(|(_, n)| n.role() == egui::accesskit::Role::ComboBox && n.label() == Some("Device"))
        .expect("the Device box, named for a screen reader");
    assert_eq!(node.value(), Some("UNI-T UT71A"));
    assert_eq!(frame.focus, Some(*id), "focus did not return to the box");
}

/// Esc leaves the list with nothing picked.
#[test]
fn escape_closes_the_device_list_without_a_pick() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    run.frame(key_tap(egui::Key::ArrowDown));
    run.frame(key_tap(egui::Key::Escape));
    let frame = run.frame(vec![]);
    assert_eq!(run.app.settings.shared.device_family, "ut61eplus");
    assert!(!device_list_open(&frame), "the list stayed open");
    assert!(
        focused_on(&frame, "UNI-T UT61E+"),
        "focus did not return to the box"
    );
}

/// egui measures a popup once, as it opens, and only widens it after:
/// narrowed under an open list, the list kept its four columns and ran
/// off the window. It closes and re-opens at its new size instead.
#[test]
fn an_open_device_list_follows_the_window() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    open_device_list(&mut run);
    for width in [700.0, 1600.0, 700.0] {
        run.screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 1000.0));
        // A frame closed, one measuring, and the list is back.
        run.frame(vec![]);
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        assert!(
            device_list_open(&frame),
            "the list stayed closed at {width}"
        );
        for (_, n) in &frame.nodes {
            if let Some(b) = n.bounds() {
                assert!(
                    b.x1 <= f64::from(width),
                    "{:?} runs off a {width} pt window: {b:?}",
                    n.label().or(n.value())
                );
            }
        }
    }
}

/// Esc on the frame a resize re-shapes the list closes it for good: the
/// re-measuring close used to queue a re-open behind the user's.
#[test]
fn escape_during_a_resize_keeps_the_device_list_closed() {
    let mut run = SettingsRun::new(1600.0, 1000.0);
    open_device_list(&mut run);
    run.screen = Rect::from_min_size(Pos2::ZERO, vec2(700.0, 1000.0));
    run.frame(key_tap(egui::Key::Escape));
    for _ in 0..3 {
        let frame = run.frame(vec![]);
        assert!(!device_list_open(&frame), "the list opened again");
    }
}

/// The longest name, overridden, on the narrowest window: the box cuts
/// its text short rather than running off the panel.
#[test]
fn a_long_device_name_stays_within_a_narrow_panel() {
    let width = 400.0;
    let mut run = SettingsRun::new(width, 900.0);
    run.app.settings.shared.device_family = "bm82x".to_string();
    run.app.settings.overrides.device_family = Some("auto".to_string());
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let (_, node) = frame
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Device"))
        .expect("the Device box");
    let bounds = node.bounds().expect("the box is laid out");
    let edge = frame.scrolled.inner_rect.right();
    assert!(
        bounds.x1 <= f64::from(edge),
        "the Device box runs off the {edge} pt panel: {bounds:?}"
    );
}

#[test]
fn interval_chips_name_what_they_keep() {
    let l10n = &crate::l10n::english();
    let interval_label = |ms| interval_label(l10n, ms);
    let interval_tooltip = |ms| interval_tooltip(l10n, ms);
    assert_eq!(interval_label(0), "Every reading");
    assert_eq!(interval_label(300), "300ms");
    assert_eq!(interval_label(1000), "1s");
    assert_eq!(interval_label(2000), "2s");
    assert_eq!(
        interval_tooltip(0),
        "Keep every reading the meter produces, at its own pace"
    );
    assert_eq!(
        interval_tooltip(1000),
        "At most one reading a second: the one nearest each tick"
    );
    assert_eq!(
        interval_tooltip(2000),
        "At most one reading every 2 s: the one nearest each tick"
    );
    assert_eq!(
        interval_tooltip(100),
        "At most one reading every 100 ms: the one nearest each tick"
    );
}

#[test]
fn the_scroll_cap_follows_the_window_down_to_a_floor() {
    assert_eq!(
        settings_scroll_cap(900.0, 40.0),
        900.0 - 40.0 - SETTINGS_RESERVE
    );
    // Too short for the reserve: the rows keep their few lines instead.
    assert_eq!(settings_scroll_cap(220.0, 40.0), SETTINGS_MIN_HEIGHT);
}

/// A panel clips its content and never scrolls, so without the cap the
/// top bar grew over the whole window and the central panel — and the
/// reading with it — was squeezed out from below.
#[test]
fn a_short_window_keeps_the_settings_panel_off_the_rest_of_it() {
    let frame = settings_panel(400.0, 220.0);
    // The floor wins at this height, so the panel is the bar row, the
    // rows' cap, the two separators and the frame's margin — and the
    // rest of the window is left to the central panel.
    let bottom = frame.panel.bottom();
    assert!(
        bottom <= frame.bar_bottom + SETTINGS_MIN_HEIGHT + 32.0,
        "settings panel took {bottom} pt of a 220 pt window (bar ends at {})",
        frame.bar_bottom
    );
    // And the rows do scroll: there is more than the cap can show.
    let inner = frame.scrolled.inner_rect;
    assert!(
        frame.scrolled.content_size.y > inner.height(),
        "rows {} pt tall fit a {} pt viewport, nothing to scroll",
        frame.scrolled.content_size.y,
        inner.height()
    );
}

/// `set_max_height` would have put the rows here: it unions the new
/// bound with what was already placed and moves the cursor back to the
/// top of the panel, so the rows were painted over the bar row.
#[test]
fn the_rows_start_below_the_bar_row() {
    for h in [220.0, 900.0] {
        let frame = settings_panel(400.0, h);
        let top = frame.scrolled.inner_rect.top();
        assert!(
            top >= frame.bar_bottom,
            "rows start at {top} pt, over a bar row ending at {} pt, in a {h} pt window",
            frame.bar_bottom
        );
    }
}

/// And when the window is tall enough, every row is on screen and the
/// scroll area is invisible: it shrinks to the rows, so no bar appears
/// and there is nothing to scroll.
#[test]
fn a_tall_window_shows_every_row_with_nothing_scrolled() {
    // Tall enough for every row, wrapped at this width.
    let frame = settings_panel(400.0, 1200.0);
    let height = frame.panel.height();
    assert!(
        height > SETTINGS_MIN_HEIGHT + 40.0,
        "settings panel is only {height} pt tall in a 1200 pt window"
    );
    // Short of the cap, so the rows fit inside it.
    assert!(
        height < settings_scroll_cap(1200.0, 0.0),
        "settings panel is {height} pt tall, at the cap"
    );
    let inner = frame.scrolled.inner_rect;
    assert!(
        frame.scrolled.content_size.y <= inner.height() + 0.01,
        "rows {} pt tall overflow a {} pt viewport",
        frame.scrolled.content_size.y,
        inner.height()
    );
    assert_eq!(frame.scrolled.state.clamped_offset(), egui::Vec2::ZERO);
}

/// **Close settings** shows without scrolling, unless the window is so
/// short that it would take a line the rows need: there it is the last
/// row, reached with Tab. A click leaves no focus to give back, Enter
/// does.
#[test]
fn close_settings_is_pinned_where_there_is_room() {
    let mut run = SettingsRun::new(700.0, 520.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let button = node_bounds(&frame, "Close settings");
    let inner = frame.scrolled.inner_rect;
    // The view, or the rows where they are shorter than it.
    let rows = inner.height().min(frame.scrolled.content_size.y);
    assert!(
        button.y0 >= f64::from(inner.top() + rows) - 0.01,
        "{button:?} is over the rows, {rows} pt of {inner:?}"
    );
    assert!(button.y1 <= f64::from(frame.panel.bottom()));
    run.click(Pos2::new(
        ((button.x0 + button.x1) / 2.0) as f32,
        ((button.y0 + button.y1) / 2.0) as f32,
    ));
    assert!(!run.app.settings_open);
    assert_eq!(run.app.settings_focus.frames_to_check, 0);

    let mut run = SettingsRun::new(700.0, 360.0);
    run.ctx.enable_accesskit();
    let mut tabs = 0;
    let frame = loop {
        run.frame(key_tap(egui::Key::Tab));
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let focused = frame.nodes.iter().find(|(id, _)| Some(*id) == frame.focus);
        if focused.and_then(|(_, n)| n.label()) == Some("Close settings") {
            break frame;
        }
        tabs += 1;
        assert!(tabs < 120, "Tab never reached the button");
    };
    let button = node_bounds(&frame, "Close settings");
    let inner = frame.scrolled.inner_rect;
    assert!(frame.scrolled.state.clamped_offset().y > 0.0);
    assert!(
        button.y1 <= f64::from(inner.bottom()) + 1.0,
        "{button:?} is not in the rows, {inner:?}"
    );
    run.frame(key_tap(egui::Key::Enter));
    assert!(!run.app.settings_open);
    assert_eq!(run.app.settings_focus.frames_to_check, 2);
}

/// egui scrolls to a focused widget only when assistive tech asks, so
/// Tab walked below the fold with nothing on screen to show for it.
#[test]
fn tab_brings_the_focused_row_into_view() {
    let mut run = SettingsRun::new(400.0, 220.0);
    for _ in 0..3 {
        run.frame(vec![]);
    }
    let mut rows_focused = 0;
    let mut scrolled_down = false;
    for _ in 0..60 {
        run.frame(key_tap(egui::Key::Tab));
        // Focus moves within the Tab frame and the scroller is asked at
        // once, but egui animates the move and places the content a frame
        // behind the offset — a person sees it settle within two frames.
        run.frame(vec![]);
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let Some(id) = run.ctx.memory(|m| m.focused()) else {
            continue;
        };
        let Some(response) = run.ctx.read_response(id) else {
            continue;
        };
        let inner = frame.scrolled.inner_rect;
        let content = Rect::from_min_size(
            inner.min - frame.scrolled.state.unclamped_offset(),
            frame.scrolled.content_size,
        );
        // Only the rows are the scroller's business; the bar row's
        // buttons are outside it, though the scrolled content's rect
        // reaches up over them once the rows are scrolled far enough.
        if !content.contains_rect(response.rect) || response.rect.bottom() <= frame.bar_bottom {
            continue;
        }
        rows_focused += 1;
        scrolled_down |= frame.scrolled.state.clamped_offset().y > 0.0;
        assert!(
            response.rect.top() >= inner.top() - 1.0
                && response.rect.bottom() <= inner.bottom() + 1.0,
            "focused control at {:?} is outside the {:?} viewport",
            response.rect,
            inner
        );
    }
    assert!(
        rows_focused > 5,
        "Tab reached only {rows_focused} settings controls"
    );
    assert!(scrolled_down, "Tab never had to scroll the rows");
}

/// The scroller takes the panel's width, so its bar sits at the panel's
/// edge — not at the widest row's, part-way across the window.
/// Expanding **Customize colors** used to run the Graph swatches off the
/// right edge of a narrow panel, and that overflow held every wrapped row
/// at the overflowed width: the chip rows stopped reflowing with the
/// window. Reported with the section opened in a wide window that was
/// then narrowed, so the run does the same.
#[test]
fn the_expanded_colours_wrap_and_the_other_rows_keep_reflowing() {
    // Narrower than the Graph swatch row and than the Zoom row.
    let width = 600.0;
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let header = node_bounds(&frame, "Customize colors");
    let centre = Pos2::new(
        ((header.x0 + header.x1) / 2.0) as f32,
        ((header.y0 + header.y1) / 2.0) as f32,
    );
    run.click(centre);
    // The body animates open; a second per frame has it fully open.
    run.frame(vec![]);
    run.frame(vec![]);
    run.screen = Rect::from_min_size(Pos2::ZERO, vec2(width, 900.0));
    run.frame(vec![]);
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    // The section is open: its first swatch fits whatever the width.
    node_bounds(&frame, "Background");

    // A widget cut off at the edge leaves the AccessKit tree.
    let crosshair = frame
        .nodes
        .iter()
        .find_map(|(_, n)| {
            n.label()
                .is_some_and(|l| l.starts_with("Crosshair"))
                .then(|| n.bounds())
        })
        .flatten()
        .expect("the last Graph swatch is cut off by the panel edge");
    assert!(
        crosshair.x1 <= f64::from(width),
        "the last Graph swatch runs off the panel: {crosshair:?}"
    );
    let scrolled = &frame.scrolled;
    assert!(
        scrolled.content_size.x <= scrolled.inner_rect.width(),
        "the rows overflow the panel: content {} wide in {}",
        scrolled.content_size.x,
        scrolled.inner_rect.width()
    );
    for (_, node) in &frame.nodes {
        if let Some(b) = node.bounds() {
            assert!(
                b.x1 <= f64::from(width),
                "{:?} runs off the panel: {b:?}",
                node.label().or(node.value())
            );
        }
    }
    // The Zoom row folded at the window, not at the swatch row.
    let first = node_bounds(&frame, "30%");
    let last = node_bounds(&frame, "300%");
    assert!(
        last.y0 >= first.y1,
        "the Zoom row did not reflow: 30% at {first:?}, 300% at {last:?}"
    );
}

/// The Specifications fields follow their caption on a row of their
/// own, and fold within a window too narrow for the row.
#[test]
fn the_specifications_fields_follow_their_caption() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let wide = run.frame(vec![]);
    let caption = node_bounds(&wide, "Specifications:");
    let notes = node_bounds(&wide, "Notes");
    assert!(caption.x1 < node_bounds(&wide, "Resolution").x0);
    assert!(notes.y0 < caption.y1, "the fields left their caption's row");

    run.screen = Rect::from_min_size(Pos2::ZERO, vec2(340.0, 900.0));
    run.frame(vec![]);
    let narrow = run.frame(vec![]);
    let caption = node_bounds(&narrow, "Specifications:");
    let notes = node_bounds(&narrow, "Notes");
    assert!(notes.y0 >= caption.y1, "the row did not fold: {notes:?}");
    assert!(notes.x1 <= 340.0, "{notes:?}");
}

/// The settings with the Layout section opened, in a window wide
/// enough for three columns: that layout is the one in use and open.
fn layout_editor_run() -> SettingsRun {
    layout_editor_run_at(1400.0)
}

/// The same in a window `width` points wide.
fn layout_editor_run_at(width: f32) -> SettingsRun {
    let mut run = SettingsRun::new(width, 900.0);
    run.ctx.enable_accesskit();
    run.app.pick_layout(&run.ctx);
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    run.click(to_rect(node_bounds(&frame, "Layout")).center());
    run.frame(vec![]);
    run
}

/// Click the widget labelled `label` in the settings.
fn click_label(run: &mut SettingsRun, label: &str) {
    let frame = run.frame(vec![]);
    run.click(to_rect(node_bounds(&frame, label)).center());
    run.frame(vec![]);
}

/// Tab to the widget labelled `label`, then tap `key` on it.
/// The bounds of the grip whose name starts with `name`.
fn grip_bounds(frame: &SettingsFrame, name: &str) -> egui::accesskit::Rect {
    frame
        .nodes
        .iter()
        .find(|(_, n)| n.label().is_some_and(|l| l.starts_with(name)))
        .and_then(|(_, n)| n.bounds())
        .unwrap_or_else(|| panic!("no {name:?} grip in the settings"))
}

fn key_on(run: &mut SettingsRun, label: &str, key: egui::Key) {
    let focused = |frame: &SettingsFrame| {
        let id = frame.focus?;
        let (_, node) = frame.nodes.iter().find(|(n, _)| *n == id)?;
        node.label().map(str::to_owned)
    };
    // A grip's name goes on to say where its panel is.
    let at = |focused: Option<String>| focused.is_some_and(|l| l.starts_with(label));
    let mut reached = at(focused(&run.frame(vec![])));
    for _ in 0..200 {
        if reached {
            break;
        }
        reached = at(focused(&run.frame(key_tap(egui::Key::Tab))));
    }
    assert!(reached, "Tab never reached {label:?}");
    run.frame(key_tap(key));
    run.frame(vec![]);
}

/// The cards take the window's proportions: with the graph hidden the
/// recording's column is the one that takes the spare width, so its
/// card is the wide one, not the hidden graph's.
#[test]
fn a_hidden_graph_leaves_the_wide_card_to_the_recording() {
    let mut run = layout_editor_run();
    run.app.settings.layouts.all_mut()[2].set_shown(crate::settings::Panel::Graph, false);
    for _ in 0..4 {
        run.frame(vec![]);
    }
    let frame = run.frame(vec![]);
    // A grip sits at its card's right end.
    let end = |name: &str| to_rect(grip_bounds(&frame, name)).right();
    let (reading, graph, recording) = (
        end("Move Reading"),
        end("Move Graph"),
        end("Move Recording"),
    );
    assert!(
        recording - graph > graph - reading,
        "the hidden graph's card is the wide one: {reading} {graph} {recording}"
    );
}

/// The section is closed until asked for; opened, it shows the layout
/// in use, its tab marked, with the other two a tab away.
#[test]
fn the_layout_in_use_is_the_tab_shown() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let closed = run.frame(vec![]);
    let has = |frame: &SettingsFrame, text: &str| {
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
    };
    assert!(!has(&closed, "Reset layouts"));

    let mut run = layout_editor_run();
    let open = run.frame(vec![]);
    for text in [
        "This window is 1400 pt wide: 2 columns from 700 pt, 3 from 1300 pt.",
        "1 column",
        "2 columns",
        "3 columns, in use",
        "Column 3",
        "Move Statistics using arrow keys: column 1, row 3 of 3",
        "Columns at this width:",
        "Reset layouts",
    ] {
        assert!(has(&open, text), "no {text:?}");
    }
    assert!(!has(&open, "Column 4"));
    // The other two are behind their tabs: one grip for the graph,
    // not three.
    let arrows = open
        .nodes
        .iter()
        .filter(|(_, n)| {
            n.label()
                .is_some_and(|l| l.starts_with("Move Graph using arrow keys"))
        })
        .count();
    assert_eq!(arrows, 1);
}

/// The Reading row's sizes set the reading's size in the layout shown
/// and in no other.
#[test]
fn the_reading_row_sets_the_readings_size() {
    let mut run = layout_editor_run();
    let sizes = |run: &SettingsRun| {
        run.app
            .settings
            .layouts
            .all()
            .clone()
            .map(|l| l.reading_zoom_pct)
    };
    assert_eq!(sizes(&run), [100, 100, 100]);
    click_label(&mut run, "Reading size 200%");
    assert_eq!(sizes(&run), [100, 100, 200]);
}

/// An arrow moves its panel in the layout in use and in no other, a
/// tick hides it there, and Reset layouts puts everything back.
#[test]
fn the_layout_rows_arrange_the_layout_in_use() {
    use crate::settings::Panel;
    use crate::settings::layouts::Layouts;
    let mut run = layout_editor_run();
    let column_of = |run: &SettingsRun, layout: usize, panel| {
        let layout = &run.app.settings.layouts.all()[layout];
        layout
            .panels
            .iter()
            .find(|p| p.panel == panel)
            .map(|p| p.column)
    };
    assert_eq!(column_of(&run, 2, Panel::Recording), Some(2));
    key_on(
        &mut run,
        "Move Recording using arrow keys",
        egui::Key::ArrowLeft,
    );
    assert_eq!(column_of(&run, 2, Panel::Recording), Some(1));
    // The emptied column keeps its heading: an arrow's way back.
    let frame = run.frame(vec![]);
    node_bounds(&frame, "Column 3");
    assert!(
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some("Empty") || n.label() == Some("Empty")),
        "the empty column is not named"
    );
    // Side by side, right is to the foot of the next column.
    key_on(
        &mut run,
        "Move Statistics using arrow keys",
        egui::Key::ArrowRight,
    );
    let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
        .column(1)
        .map(|p| p.panel)
        .collect();
    assert_eq!(middle, [Panel::Graph, Panel::Recording, Panel::Statistics]);
    assert_eq!(
        column_of(&run, 1, Panel::Statistics),
        Some(0),
        "another layout"
    );

    click_label(&mut run, "Statistics");
    let [_, two, three] = run.app.settings.layouts.all();
    assert!(!three.shows(Panel::Statistics));
    assert!(two.shows(Panel::Statistics), "another layout");

    // The reading's tick is not one to change.
    click_label(&mut run, "Reading");
    assert!(run.app.settings.shows(Panel::Reading));

    click_label(&mut run, "Reset layouts");
    assert_eq!(run.app.settings.layouts, Layouts::default());
}

/// An arrow keeps the keyboard's focus as its row moves, so a second
/// press moves the panel again. And the closed section says which
/// layout the window has.
#[test]
fn an_arrow_keeps_focus_as_its_row_moves() {
    use crate::settings::Panel;
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.app.pick_layout(&run.ctx);
    run.frame(vec![]);
    let closed = run.frame(vec![]);
    let caption = "3 columns at this width: Reading \u{00B7} Specifications \u{00B7} \
                   Statistics  |  Graph  |  Recording";
    assert!(
        closed
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some(caption) || n.label() == Some(caption)),
        "the closed section does not say what it holds"
    );

    let mut run = layout_editor_run();
    key_on(
        &mut run,
        "Move Reading using arrow keys",
        egui::Key::ArrowDown,
    );
    key_on(
        &mut run,
        "Move Reading using arrow keys",
        egui::Key::ArrowDown,
    );
    // At the column's foot, down goes no further: not into the next.
    key_on(
        &mut run,
        "Move Reading using arrow keys",
        egui::Key::ArrowDown,
    );
    // Its grip says where it is now, for a screen reader to say.
    let frame = run.frame(vec![]);
    let place = frame
        .nodes
        .iter()
        .find_map(|(_, n)| n.label().filter(|l| l.starts_with("Move Reading")))
        .map(str::to_owned);
    assert_eq!(
        place.as_deref(),
        Some("Move Reading using arrow keys: column 1, row 3 of 3")
    );
    // And the move itself was said, in a live region.
    assert!(
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some("Reading: column 1, row 3 of 3")
                && n.live() == Some(egui::accesskit::Live::Polite)),
        "the move is not announced"
    );
    let first: Vec<Panel> = run.app.settings.layouts.all()[2]
        .column(0)
        .map(|p| p.panel)
        .collect();
    assert_eq!(
        first,
        [Panel::Specifications, Panel::Statistics, Panel::Reading],
        "the second press did not reach the grip"
    );

    // Dragged by its grip onto the graph's card, above the graph.
    let frame = run.frame(vec![]);
    let from = to_rect(grip_bounds(&frame, "Move Reading using arrow keys")).center();
    let graph = to_rect(grip_bounds(&frame, "Move Graph using arrow keys"));
    let to = egui::pos2(graph.center().x - 40.0, graph.top());
    let [moved, pressed, _] = click_frames(from, egui::PointerButton::Primary);
    let [over, _, released] = click_frames(to, egui::PointerButton::Primary);
    run.frame(moved);
    run.frame(pressed);
    run.frame(vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
    run.frame(over);
    run.frame_after(0.1, released);
    run.frame(vec![]);
    let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
        .column(1)
        .map(|p| p.panel)
        .collect();
    assert_eq!(middle, [Panel::Reading, Panel::Graph]);
}

/// Too narrow for the columns side by side, the editor lists them one
/// under another with the same grips, and down at a column's foot
/// moves a panel to the top of the next: one row, not two.
#[test]
fn a_listed_column_hands_a_panel_to_the_next_ones_top() {
    use crate::settings::Panel;
    let mut run = layout_editor_run_at(420.0);
    // The harness picks the layout before its first frame has a size:
    // the three-column one, whose tab is then the one shown.
    assert_eq!(run.app.settings.layouts.columns_in_use(), 3);
    // One under another: the graph's row is under the statistics',
    // not beside it.
    for _ in 0..3 {
        run.frame(vec![]);
    }
    let frame = run.frame(vec![]);
    let row = |label: &str| to_rect(grip_bounds(&frame, label));
    let (statistics, graph) = (
        row("Move Statistics using arrow keys"),
        row("Move Graph using arrow keys"),
    );
    assert!(graph.top() > statistics.bottom() && graph.left() < statistics.right());
    key_on(
        &mut run,
        "Move Statistics using arrow keys",
        egui::Key::ArrowDown,
    );
    let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
        .column(1)
        .map(|p| p.panel)
        .collect();
    assert_eq!(middle, [Panel::Statistics, Panel::Graph]);

    // Two columns, as cards or as a list: whichever it is, nothing
    // runs past the window's edge.
    click_label(&mut run, "2 columns");
    for _ in 0..3 {
        run.frame(vec![]);
    }
    let frame = run.frame(vec![]);
    let wide = frame
        .nodes
        .iter()
        .filter_map(|(_, n)| n.bounds())
        .map(to_rect)
        .filter(|rect| rect.right() > 420.5)
        .count();
    assert_eq!(wide, 0, "widgets run past the window's edge");
}

/// Picking a number of columns for this width moves the switch widths
/// just far enough, the window takes that layout at once, and the tab
/// shown follows it.
#[test]
fn the_columns_at_this_width_are_the_ones_picked() {
    let mut run = layout_editor_run();
    let switches = |run: &SettingsRun| {
        let layouts = &run.app.settings.layouts;
        (
            layouts.two_from,
            layouts.three_from,
            layouts.columns_in_use(),
        )
    };
    assert_eq!(switches(&run), (700.0, 1300.0, 3));
    click_label(&mut run, "2 columns in a window this wide");
    assert_eq!(switches(&run), (700.0, 1410.0, 2));
    // The tab shown follows: the two-column layout, whose changes show.
    let frame = run.frame(vec![]);
    let labelled = |text: &str| {
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
    };
    assert!(labelled("Column 2") && !labelled("Column 3"));

    click_label(&mut run, "1 column in a window this wide");
    assert_eq!(switches(&run), (1410.0, 1420.0, 1));
    click_label(&mut run, "3 columns in a window this wide");
    assert_eq!(switches(&run), (1390.0, 1400.0, 3));
}

/// With neither the graph nor the recording ticked, the layout says it
/// is the big meter.
#[test]
fn a_layout_without_graph_or_recording_says_it_is_the_big_meter() {
    let note = "Without the graph and the recording, the reading fills the window, \
                with the specifications and the statistics under it.";
    let mut run = layout_editor_run();
    let has = |frame: &SettingsFrame| {
        frame
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(note) || n.value() == Some(note))
    };
    click_label(&mut run, "Graph");
    assert!(!has(&run.frame(vec![])));
    click_label(&mut run, "Recording");
    assert!(has(&run.frame(vec![])));
}

/// A replay's frames come from the file whatever this row names — Connect
/// re-opens the recording — so the row is pinned the way the clock flags
/// pin it. Picking a meter used to save the choice and reconnect, and the
/// session went on playing the file under the name of another meter.
#[test]
fn a_replay_pins_the_device_row() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.app.source.replay = Some(crate::ReplaySource::fixture());
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);

    let disabled = frame
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Device"))
        .map(|(_, n)| n.is_disabled())
        .expect("the Device row is drawn");
    assert!(disabled, "the list is still pickable during a replay");
    // And the row says how to get the choice back.
    node_bounds(&frame, "(restart without --replay to pick a meter)");
}

/// A pick while the meter opens would start a second open on it, so
/// the Device row and the mock's chips wait until it is done.
#[test]
fn the_device_rows_wait_for_a_connect() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.app.settings.shared.device_family = dmm_lib::mock::MOCK.id.to_string();
    run.app.connection.state = crate::app::ConnectionState::Connecting;
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let disabled = |label: &str| {
        frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(_, n)| n.is_disabled())
            .unwrap_or_else(|| panic!("no {label:?} widget"))
    };
    assert!(disabled("Device"), "the list is pickable while connecting");
    let auto = tr!(crate::l10n::english(), "settings-mock-auto", pinned = "no").into_owned();
    assert!(
        disabled(&auto),
        "the mock chips are pickable while connecting"
    );
}

/// The groups in the panel's order: the meter, what is kept, the
/// panels, the window, how a screen reader hears the reading, then how
/// it looks.
#[test]
fn the_settings_groups_run_meter_first_appearance_last() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let rows = [
        "Device",
        "Bluetooth device",
        "Auto-connect on start",
        // Not "Every reading", which Screen reader updates offers too.
        "100ms",
        "100K",
        "Layout",
        "Specifications:",
        "30%",
        "Always on top",
        "Check for new versions",
        "Never",
        "Dark",
        "Default",
        "Customize colors",
        "Patterned",
    ];
    let tops = rows.map(|label| node_bounds(&frame, label).y0);
    for (pair, tops) in rows.windows(2).zip(tops.windows(2)) {
        assert!(tops[0] < tops[1], "{} is not above {}", pair[0], pair[1]);
    }
}

/// **Screen reader updates** picks the pace, Never included, and its checkbox
/// focus only; the reading takes both.
#[test]
fn an_announce_chip_sets_the_pace() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    assert_eq!(run.app.settings.announce_interval_secs, Some(5));
    for (chip, want) in [("Never", None), ("30s", Some(30))] {
        let frame = run.frame(vec![]);
        let b = node_bounds(&frame, chip);
        run.click(to_rect(b).center());
        assert_eq!(run.app.settings.announce_interval_secs, want, "{chip}");
        assert_eq!(
            run.app.reading_state().announce,
            crate::a11y::AnnouncePolicy::new(want, false),
            "{chip}"
        );
    }
    let frame = run.frame(vec![]);
    let b = node_bounds(&frame, "Only while the reading has focus");
    run.click(to_rect(b).center());
    assert!(run.app.settings.announce_only_focused);
    assert!(run.app.reading_state().announce.focus_only);
}

/// Clicking the preset in use keeps its customizations in both modes;
/// picking another clears them, as the caption under the chips says.
#[test]
fn the_preset_in_use_clicked_again_keeps_its_colours() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    let custom = Some(crate::settings::HexColor(egui::Color32::from_rgb(
        0x12, 0x34, 0x56,
    )));
    run.app.settings.color_overrides.dark.background = custom;
    run.app.settings.color_overrides.light.background = custom;
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let b = node_bounds(&frame, "Default (customized)");
    run.click(to_rect(b).center());
    assert_eq!(run.app.settings.color_overrides.dark.background, custom);
    assert_eq!(run.app.settings.color_overrides.light.background, custom);

    let frame = run.frame(vec![]);
    let b = node_bounds(&frame, "High Contrast");
    run.click(to_rect(b).center());
    assert_eq!(
        run.app.settings.color_preset,
        crate::settings::ColorPreset::HighContrast
    );
    assert_eq!(run.app.settings.color_overrides.dark.background, None);
    assert_eq!(run.app.settings.color_overrides.light.background, None);
}

/// With English alone there is nothing to pick: no Language row.
#[test]
fn the_language_row_hides_with_one_language() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    assert!(
        !frame
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Language")),
        "the Language row is drawn"
    );
}

/// The languages a test offers: one reviewed, two machine-translated,
/// the second without a translation of its mark.
static LANGUAGES: [dmm_shared::l10n::Language; 4] = [
    dmm_shared::l10n::EN_US,
    dmm_shared::l10n::Language {
        id: "fr-CA",
        native_name: "Français",
        reviewed: true,
    },
    dmm_shared::l10n::Language {
        id: "pt-PT",
        native_name: "Português (Brasil)",
        reviewed: false,
    },
    dmm_shared::l10n::Language {
        id: "de",
        native_name: "Deutsch",
        reviewed: false,
    },
];

/// A settings run offering [`LANGUAGES`], whose few translations come
/// from an override folder, as a translator's would. Their locales are
/// ones the app doesn't ship, so no built-in file answers for them.
fn multilingual_run(dir: &std::path::Path) -> SettingsRun {
    let files = [
        (
            "fr-CA",
            "settings-language = Langue (Language):\n    .a11y = Langue\nsettings-zoom = Zoom :\n",
        ),
        (
            "pt-PT",
            "settings-language = Idioma (Language):\n    .a11y = Idioma\nsettings-language-unreviewed = Tradução automática, ainda não revisada.\n\
             settings-language-machine-translated = tradução automática\n\
             settings-language-machine-translated-entry = { $language }, tradução automática\n",
        ),
    ];
    for (locale, text) in files {
        std::fs::create_dir_all(dir.join(locale).join("gui")).unwrap();
        std::fs::write(dir.join(locale).join("gui/settings.ftl"), text).unwrap();
    }
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.app.speech.languages = &LANGUAGES;
    run.app.speech.options.override_dir = Some(dir.to_path_buf());
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    run
}

/// A setting written loosely, as a hand edit might, shows as the
/// language it resolves to; one naming no language on offer as System.
#[test]
fn a_loose_setting_shows_as_its_language() {
    let mut run = SettingsRun::new(1200.0, 900.0);
    run.app.speech.languages = &LANGUAGES;
    for (setting, picked) in [
        ("fr-FR", Some("fr-CA")),
        ("fr_FR.UTF-8", Some("fr-CA")),
        ("pt", Some("pt-PT")),
        ("xx", None),
        ("", None),
    ] {
        run.app.settings.shared.language = setting.to_string();
        let shown = match run.app.language_choice() {
            LanguageChoice::Language(l) => Some(l.id),
            LanguageChoice::System => None,
        };
        assert_eq!(shown, picked, "{setting:?}");
    }
}

/// A second language brings the row, first of the window group, with
/// System naming what the system speaks.
#[test]
fn a_second_language_shows_the_row_above_zoom() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = multilingual_run(dir.path());
    let frame = run.frame(vec![]);
    let (_, node) = frame
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Language"))
        .expect("the Language box");
    assert_eq!(node.value(), Some("System (English)"));
    let row = node_bounds(&frame, "Language:").y0;
    assert!(
        node_bounds(&frame, "Layout").y0 < row,
        "not in the window group"
    );
    assert!(row < node_bounds(&frame, "30%").y0, "not above Zoom");
    assert!(
        !frame
            .nodes
            .iter()
            .any(|(_, n)| n.value() == Some("Machine-translated, not yet reviewed.")),
        "the notice shows for English"
    );
}

/// Picking a language from the keyboard saves it and speaks it from the
/// next frame on, the fonts swapped once for it; a machine-translated
/// one is marked in the list in its own words, and adds its notice.
#[test]
fn picking_a_language_switches_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = multilingual_run(dir.path());
    let mut reached = false;
    for _ in 0..120 {
        let frame = run.frame(key_tap(egui::Key::Tab));
        if focused_on(&frame, "Language") {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab never reached the Language box");
    run.frame(key_tap(egui::Key::Space));
    let frame = run.frame(vec![]);
    assert!(
        focused_on(&frame, "System (English)"),
        "focus is not on the live entry"
    );
    // A machine-translated language is marked in its own words, else in
    // English, whatever the window speaks.
    for spoken in [
        "Português (Brasil), tradução automática",
        "Deutsch, machine-translated",
    ] {
        assert!(
            frame.nodes.iter().any(|(_, n)| n.label() == Some(spoken)),
            "no entry named {spoken}"
        );
    }
    // System, English, then Français.
    run.frame(key_tap(egui::Key::ArrowDown));
    run.frame(key_tap(egui::Key::ArrowDown));
    run.frame(key_tap(egui::Key::Enter));
    let mut frame = run.frame(vec![]);
    for _ in 0..3 {
        frame = run.frame(vec![]);
    }
    assert_eq!(run.app.settings.shared.language, "fr-CA");
    assert_eq!(run.app.l10n.language().id, "fr-CA");
    node_bounds(&frame, "Langue (Language):");
    node_bounds(&frame, "Zoom :");
    // What the file lacks stays English.
    node_bounds(&frame, "Always on top");
    assert_eq!(run.app.speech.font_installs, 1, "fonts swapped per frame");

    run.app
        .choose_language(&run.ctx.clone(), LanguageChoice::Language(&LANGUAGES[2]));
    let frame = run.frame(vec![]);
    node_bounds(&frame, "Idioma (Language):");
    node_bounds(&frame, "Tradução automática, ainda não revisada.");
    assert_eq!(run.app.speech.font_installs, 2);

    // Back to System: English again, the setting empty.
    run.app
        .choose_language(&run.ctx.clone(), LanguageChoice::System);
    let frame = run.frame(vec![]);
    assert_eq!(run.app.settings.shared.language, "");
    node_bounds(&frame, "Language:");
    assert_eq!(run.app.speech.font_installs, 3);
}

/// Customize colors opens near the foot of the panel, below the fold of a
/// short window: once open, the rows scroll to show it, header first.
#[test]
fn opening_customize_colors_scrolls_it_into_view() {
    let mut run = SettingsRun::new(1200.0, 590.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    assert_eq!(frame.scrolled.state.clamped_offset(), egui::Vec2::ZERO);
    let header = node_bounds(&frame, "Customize colors");
    run.click(Pos2::new(
        ((header.x0 + header.x1) / 2.0) as f32,
        ((header.y0 + header.y1) / 2.0) as f32,
    ));
    // Open, then the scroll's animation, a second a frame.
    for _ in 0..3 {
        run.frame(vec![]);
    }
    let frame = run.frame(vec![]);
    let inner = frame.scrolled.inner_rect;
    assert!(
        frame.scrolled.state.clamped_offset().y > 0.0,
        "nothing scrolled: content {:?} in {inner:?}",
        frame.scrolled.content_size
    );
    let header = node_bounds(&frame, "Customize colors");
    assert!(
        header.y0 >= f64::from(inner.top()) - 1.0,
        "the header is scrolled off the top: {header:?} in {inner:?}"
    );
    // And the swatches are on screen below it.
    let background = node_bounds(&frame, "Background");
    assert!(
        background.y1 <= f64::from(inner.bottom()) + 1.0,
        "the first swatch is below the fold: {background:?} in {inner:?}"
    );
}

/// The connection checkboxes share a row, and so do the window's two.
/// On a narrow window each moves down whole rather than folding its
/// label a word to a line, with the longest labels they can carry.
#[test]
fn the_merged_checkbox_rows_wrap_a_checkbox_at_a_time() {
    let bluetooth = format!(
        "{} (--no-bluetooth)",
        crate::l10n::english().help().bluetooth_setting()
    );
    let meter = [
        "Auto-connect on start",
        "Show device name on connect (beeps)",
        bluetooth.as_str(),
    ];
    let window = ["Always on top", "Hide window decorations"];
    for width in [1200.0, 400.0] {
        let mut run = SettingsRun::new(width, 1600.0);
        run.app.settings.overrides.bluetooth = Some(true);
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let line = f64::from(frame.ctx.global_style().spacing.interact_size.y);
        for label in meter.iter().chain(&window) {
            let b = node_bounds(&frame, label);
            assert!(
                b.y1 - b.y0 <= line + 0.5,
                "{label:?} folds at {width}: {b:?}"
            );
            assert!(b.x1 <= f64::from(width), "{label:?} runs off: {b:?}");
        }
        if width == 1200.0 {
            for row in [&meter[..], &window[..]] {
                let first = node_bounds(&frame, row[0]).y0;
                for label in &row[1..] {
                    assert_eq!(node_bounds(&frame, label).y0, first, "{label:?}");
                }
            }
        }
    }
}

/// On Wayland the note on the greyed Always on top follows it on its
/// line, and ends the row: Hide window decorations comes before them.
#[test]
fn the_wayland_note_follows_always_on_top() {
    let note = tr!(crate::l10n::english(), "settings-always-on-top-wayland").into_owned();
    for width in [1200.0, 700.0, 400.0] {
        let mut run = SettingsRun::new(width, 1600.0);
        run.app.on_wayland = true;
        run.ctx.enable_accesskit();
        run.frame(vec![]);
        let frame = run.frame(vec![]);
        let [hide, on_top, note] = ["Hide window decorations", "Always on top", note.as_str()]
            .map(|label| node_bounds(&frame, label));
        for b in [hide, on_top, note] {
            assert!(b.x1 <= f64::from(width), "runs off at {width}: {b:?}");
        }
        assert_eq!(hide.y0, on_top.y0, "the checkboxes split at {width}");
        assert!(hide.x1 <= on_top.x0, "out of order at {width}");
        // A note that wraps spans the row from its left edge, so it is
        // placed by where it starts: on the checkbox's line.
        assert_eq!(note.y0, on_top.y0, "the note left the line at {width}");
    }
}

/// Open Customize colors in `run`, and return the frame it is open in.
fn open_customize_colors(run: &mut SettingsRun) -> SettingsFrame {
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let header = node_bounds(&frame, "Customize colors");
    run.click(Pos2::new(
        ((header.x0 + header.x1) / 2.0) as f32,
        ((header.y0 + header.y1) / 2.0) as f32,
    ));
    run.frame(vec![]);
    run.frame(vec![])
}

fn has_node(frame: &SettingsFrame, text: &str) -> bool {
    frame
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
}

/// Reset colors and Save as theme show once a colour is changed, and
/// not before: with nothing changed there is nothing to reset or save.
#[test]
fn the_colour_buttons_wait_for_a_change() {
    let mut run = SettingsRun::new(1200.0, 1200.0);
    let frame = open_customize_colors(&mut run);
    node_bounds(&frame, "Background");
    assert!(!has_node(&frame, "Reset colors"));
    assert!(!has_node(&frame, "Save as theme\u{2026}"));

    *crate::theme::PaletteField::Background
        .override_slot(&mut run.app.settings.color_overrides.dark) =
        Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
    let frame = run.frame(vec![]);
    assert!(has_node(&frame, "Reset colors"));
    assert!(has_node(&frame, "Save as theme\u{2026}"));
}

/// The AccessKit nodes in reading order: depth first from the roots,
/// children in the order they were added — the order a screen reader
/// walks them.
fn reading_order(frame: &SettingsFrame) -> Vec<egui::accesskit::NodeId> {
    let children: std::collections::HashSet<_> = frame
        .nodes
        .iter()
        .flat_map(|(_, n)| n.children().iter().copied())
        .collect();
    let mut todo: Vec<_> = frame
        .nodes
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !children.contains(id))
        .collect();
    todo.reverse();
    let mut order = Vec::new();
    while let Some(id) = todo.pop() {
        order.push(id);
        if let Some((_, n)) = frame.nodes.iter().find(|(nid, _)| *nid == id) {
            todo.extend(n.children().iter().rev().copied());
        }
    }
    order
}

/// A screen reader meets the caption with the header it sits beside,
/// before the swatches — not after every one of them, where a child
/// drawn once the section was done had put it.
#[test]
fn the_editing_caption_is_read_before_the_swatches() {
    let mut run = SettingsRun::new(1200.0, 1200.0);
    let frame = open_customize_colors(&mut run);
    let order = reading_order(&frame);
    let at = |text: &str| {
        let (id, _) = frame
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some(text) || n.value() == Some(text))
            .unwrap_or_else(|| panic!("no {text:?} node"));
        order
            .iter()
            .position(|o| o == id)
            .expect("every node is in the tree")
    };
    let header = at("Customize colors");
    let caption = at("(editing dark theme colors)");
    let background = at("Background");
    assert!(
        header < caption && caption < background,
        "read as header {header}, caption {caption}, first swatch {background}"
    );
}

/// Reset colors goes once there is nothing left to reset. Pressed from
/// the keyboard, it hands focus to the section's header, so the next Tab
/// carries on from there rather than from the top of the window.
#[test]
fn reset_colors_leaves_the_focus_on_the_section() {
    let mut run = SettingsRun::new(1200.0, 1200.0);
    *crate::theme::PaletteField::Background
        .override_slot(&mut run.app.settings.color_overrides.dark) =
        Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
    open_customize_colors(&mut run);
    let mut on_reset = false;
    for _ in 0..120 {
        let frame = run.frame(key_tap(egui::Key::Tab));
        if focused_on(&frame, "Reset colors") {
            on_reset = true;
            break;
        }
    }
    assert!(on_reset, "Tab never reached Reset colors");
    run.frame(key_tap(egui::Key::Enter));
    let frame = run.frame(vec![]);
    assert!(
        !has_node(&frame, "Reset colors"),
        "the reset did not happen"
    );
    assert!(
        focused_on(&frame, "Customize colors"),
        "the focus did not land on the section's header"
    );
}

/// The open section names the palette it edits beside its header, not
/// on a line of its own under it.
#[test]
fn the_editing_caption_sits_beside_the_header() {
    let mut run = SettingsRun::new(1200.0, 1200.0);
    let frame = open_customize_colors(&mut run);
    let header = node_bounds(&frame, "Customize colors");
    let caption = node_bounds(&frame, "(editing dark theme colors)");
    assert!(
        caption.y0 >= header.y0 && caption.y1 <= header.y1,
        "the caption left the header's line: {caption:?} by {header:?}"
    );
    assert!(caption.x0 >= header.x1, "{caption:?} overlaps {header:?}");
    // And the swatches start under the header, not a caption line lower.
    let background = node_bounds(&frame, "Background");
    let line = f64::from(frame.ctx.global_style().spacing.interact_size.y);
    assert!(
        background.y0 < header.y1 + line,
        "a line is left between the header and the swatches: {background:?}"
    );
}

/// A zoom picked on a short window reflows every row at the new scale
/// under the same scroll offset: the Zoom row is followed back into view,
/// whether a chip was clicked or the zoom came from a shortcut.
#[test]
fn the_zoom_row_stays_in_view_after_a_zoom_change() {
    let zoom_row_in_view = |run: &mut SettingsRun, label: &str| {
        for _ in 0..4 {
            run.frame(vec![]);
        }
        let frame = run.frame(vec![]);
        let chip = node_bounds(&frame, label);
        let inner = frame.scrolled.inner_rect;
        assert!(
            chip.y0 >= f64::from(inner.top()) - 1.0 && chip.y1 <= f64::from(inner.bottom()) + 1.0,
            "{label} at {chip:?} is outside the {inner:?} viewport"
        );
    };
    let mut run = SettingsRun::new(1200.0, 520.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    let frame = run.frame(vec![]);
    let chip = node_bounds(&frame, "200%");
    run.click(Pos2::new(
        ((chip.x0 + chip.x1) / 2.0) as f32,
        ((chip.y0 + chip.y1) / 2.0) as f32,
    ));
    assert_eq!(run.app.settings.zoom_pct, 200);
    zoom_row_in_view(&mut run, "200%");

    // Ctrl+Plus, as the shortcut sets it.
    run.app.settings.zoom_pct = 240;
    zoom_row_in_view(&mut run, "240%");
}

#[test]
fn the_scroller_spans_the_panel() {
    let frame = settings_panel(400.0, 220.0);
    let right = frame.scrolled.inner_rect.right();
    assert!(right >= 400.0 - 24.0, "scroller ends at {right} pt of 400");
}
