use super::*;
use crate::app::test_support::{AppRun, click_frames, key_tap, node_rect, test_app, to_rect};

use crate::app::language::LanguageChoice;
use crate::app::update_check::{Tag, UpdateCheck};
use eframe::egui::scroll_area::ScrollAreaOutput;
use eframe::egui::{Key, Rect, vec2};

/// Where a frame put the settings.
struct Laid {
    /// Where the bar row ends: the rows must start below it.
    bar_bottom: f32,
    /// The whole top panel: the bar row, the rows and the frame around them.
    panel: Rect,
    /// `None` once the settings are closed.
    rows: Option<ScrollAreaOutput<()>>,
}

impl Laid {
    fn scrolled(&self) -> &ScrollAreaOutput<()> {
        self.rows.as_ref().expect("the settings are open")
    }
}

type SettingsRun = AppRun<Laid>;

/// An open settings panel in a `w` x `h` window. The bar row is the app's
/// own, since one bug this guards against is the rows being laid over it.
fn settings_run(w: f32, h: f32) -> SettingsRun {
    let mut app = test_app();
    app.settings_open = true;
    // As a downloaded build, which has one row more, and with its
    // notice on the bar — forced, so nothing is fetched or saved.
    app.update_check = UpdateCheck::new(Tag::parse("v9.9.9"));
    AppRun::new(app, vec2(w, h), |app, ui| {
        let top = egui::Panel::top("top_bar").show(ui, |ui| {
            app.show_top_bar(ui);
            (ui.min_rect().bottom(), app.show_settings_panel(ui))
        });
        let (bar_bottom, rows) = top.inner;
        Laid {
            bar_bottom,
            panel: top.response.rect,
            rows,
        }
    })
}

/// Whether `text` is on screen: a button carries its text as the node's
/// label, a label as its value.
fn shows(run: &SettingsRun, text: &str) -> bool {
    run.has(text) || run.says(text)
}

/// Where what [`shows`] finds sits.
#[track_caller]
fn bounds(run: &SettingsRun, text: &str) -> Rect {
    node_rect(&run.nodes, |n| {
        n.label() == Some(text) || n.value() == Some(text)
    })
    .unwrap_or_else(|| panic!("no {text:?} widget in the settings"))
}

/// The panel after three headless frames — it sizes itself from the previous
/// frame, so the first one alone proves nothing.
fn settings_panel(w: f32, h: f32) -> SettingsRun {
    let mut run = settings_run(w, h);
    run.frames(3);
    run
}

/// Whether the focused node is the Device list's entry for `name`, its
/// label the name and then its support level, whatever that is.
fn focused_on_entry(run: &SettingsRun, name: &str) -> bool {
    let prefix = format!("{name} (");
    run.focused().is_some_and(|l| l.starts_with(&prefix))
}

/// Whether the open Device list is drawn: its Auto-detect entry is.
fn device_list_open(run: &SettingsRun) -> bool {
    run.nodes.iter().any(|(_, n)| {
        n.label() == Some("Auto-detect") && n.role() != egui::accesskit::Role::ComboBox
    })
}

/// A settings run with the **Device** list opened from the keyboard:
/// Tab to the box, then Space, as a keyboard user opens it.
fn open_device_list(run: &mut SettingsRun) {
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    run.tab_to("Device", 60);
    run.key(Key::Space);
}

/// The **Bluetooth device** list scans as it opens, shows what the scan
/// heard under Auto, and Enter saves the focused device, by the keyboard
/// alone.
#[test]
fn the_bluetooth_device_list_scans_and_picks() {
    let mut run = settings_run(1600.0, 1000.0);
    // Two made-up devices in place of the radio's.
    run.app.bluetooth.scenario = Some(2);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    run.tab_to("Bluetooth device", 60);
    run.frame(key_tap(Key::Space));
    let heard = (0..500).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(2));
        run.frame(vec![]);
        run.has("CM2100B")
    });
    assert!(heard, "the scan's devices never reached the list");
    // The list closed and opened again to take its new height, with
    // focus back on Auto, the live entry.
    run.frame(vec![]);
    assert!(run.has("Living Room Speaker"));
    run.frame(key_tap(Key::ArrowDown));
    run.key(Key::Enter);
    let chosen = run
        .app
        .settings
        .shared
        .bluetooth_device
        .as_ref()
        .expect("a choice");
    assert_eq!(chosen.name, "CM2100B");
    assert_eq!(chosen.selector, "12:34:56:78:9A:00");
    assert!(!run.has("Living Room Speaker"), "the list stayed open");
}

/// Opened from the keyboard, the list puts focus on the selected meter,
/// so Enter picks it and a screen reader names it, with no Tab first.
#[test]
fn the_device_list_opens_on_the_selected_meter() {
    let mut run = settings_run(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    assert!(device_list_open(&run), "Space did not open the list");
    assert!(
        focused_on_entry(&run, "UNI-T UT61E+"),
        "focus is not on the selected meter"
    );
}

/// Down follows the brand's column, Right jumps to the next column over
/// — UNI-T to Voltcraft at this width — and Left comes back.
#[test]
fn arrows_walk_the_device_list_down_and_across() {
    let mut run = settings_run(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    run.frame(key_tap(Key::ArrowDown));
    assert!(focused_on_entry(&run, "UNI-T UT71A"));
    run.frame(key_tap(Key::ArrowRight));
    assert!(
        focused_on_entry(&run, "Voltcraft VC891"),
        "Right left the row"
    );
    run.frame(key_tap(Key::ArrowLeft));
    assert!(focused_on_entry(&run, "UNI-T UT71A"));
}

/// Enter picks the focused meter: saved as the device, the list closed
/// and the keyboard back on the box.
#[test]
fn enter_picks_the_focused_meter() {
    let mut run = settings_run(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    run.frame(key_tap(Key::ArrowDown));
    run.key(Key::Enter);
    assert_eq!(run.app.settings.shared.device_family, "ut71a");
    assert!(!device_list_open(&run), "the list stayed open");
    let node = run.focused_node().expect("the focus is somewhere");
    assert!(
        node.role() == egui::accesskit::Role::ComboBox && node.label() == Some("Device"),
        "focus did not return to the box, named for a screen reader: {node:?}"
    );
    assert_eq!(node.value(), Some("UNI-T UT71A"));
}

/// Esc leaves the list with nothing picked.
#[test]
fn escape_closes_the_device_list_without_a_pick() {
    let mut run = settings_run(1600.0, 1000.0);
    run.app.settings.shared.device_family = "ut61eplus".to_string();
    open_device_list(&mut run);
    run.frame(key_tap(Key::ArrowDown));
    run.key(Key::Escape);
    assert_eq!(run.app.settings.shared.device_family, "ut61eplus");
    assert!(!device_list_open(&run), "the list stayed open");
    assert!(
        run.focused_node().and_then(|n| n.value()) == Some("UNI-T UT61E+"),
        "focus did not return to the box, which names the selected meter"
    );
}

/// egui measures a popup once, as it opens, and only widens it after:
/// narrowed under an open list, the list kept its four columns and ran
/// off the window. It closes and re-opens at its new size instead.
#[test]
fn an_open_device_list_follows_the_window() {
    let mut run = settings_run(1600.0, 1000.0);
    open_device_list(&mut run);
    for width in [700.0, 1600.0, 700.0] {
        run.size.x = width;
        // A frame closed, one measuring, and the list is back.
        run.frames(3);
        assert!(device_list_open(&run), "the list stayed closed at {width}");
        for (_, n) in &run.nodes {
            if let Some(b) = n.bounds().map(to_rect) {
                assert!(
                    b.right() <= width,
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
    let mut run = settings_run(1600.0, 1000.0);
    open_device_list(&mut run);
    run.size.x = 700.0;
    run.frame(key_tap(Key::Escape));
    for _ in 0..3 {
        run.frame(vec![]);
        assert!(!device_list_open(&run), "the list opened again");
    }
}

/// The longest name, overridden, on the narrowest window: the box cuts
/// its text short rather than running off the panel.
#[test]
fn a_long_device_name_stays_within_a_narrow_panel() {
    let width = 400.0;
    let mut run = settings_run(width, 900.0);
    run.app.settings.shared.device_family = "bm82x".to_string();
    run.app.settings.overrides.device_family = Some("auto".to_string());
    run.ctx.enable_accesskit();
    run.frames(2);
    let device = run.node_rect("Device");
    let edge = run.drawn().scrolled().inner_rect.right();
    assert!(
        device.right() <= edge,
        "the Device box runs off the {edge} pt panel: {device:?}"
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
    let run = settings_panel(400.0, 220.0);
    // The floor wins at this height, so the panel is the bar row, the
    // rows' cap, the two separators and the frame's margin — and the
    // rest of the window is left to the central panel.
    let laid = run.drawn();
    let bottom = laid.panel.bottom();
    assert!(
        bottom <= laid.bar_bottom + SETTINGS_MIN_HEIGHT + 32.0,
        "settings panel took {bottom} pt of a 220 pt window (bar ends at {})",
        laid.bar_bottom
    );
    // And the rows do scroll: there is more than the cap can show.
    let inner = laid.scrolled().inner_rect;
    assert!(
        laid.scrolled().content_size.y > inner.height(),
        "rows {} pt tall fit a {} pt viewport, nothing to scroll",
        laid.scrolled().content_size.y,
        inner.height()
    );
}

/// `set_max_height` would have put the rows here: it unions the new
/// bound with what was already placed and moves the cursor back to the
/// top of the panel, so the rows were painted over the bar row.
#[test]
fn the_rows_start_below_the_bar_row() {
    for h in [220.0, 900.0] {
        let run = settings_panel(400.0, h);
        let laid = run.drawn();
        let top = laid.scrolled().inner_rect.top();
        assert!(
            top >= laid.bar_bottom,
            "rows start at {top} pt, over a bar row ending at {} pt, in a {h} pt window",
            laid.bar_bottom
        );
    }
}

/// And when the window is tall enough, every row is on screen and the
/// scroll area is invisible: it shrinks to the rows, so no bar appears
/// and there is nothing to scroll.
#[test]
fn a_tall_window_shows_every_row_with_nothing_scrolled() {
    // Tall enough for every row, wrapped at this width.
    let run = settings_panel(400.0, 1200.0);
    let scrolled = run.drawn().scrolled();
    let height = run.drawn().panel.height();
    assert!(
        height > SETTINGS_MIN_HEIGHT + 40.0,
        "settings panel is only {height} pt tall in a 1200 pt window"
    );
    // Short of the cap, so the rows fit inside it.
    assert!(
        height < settings_scroll_cap(1200.0, 0.0),
        "settings panel is {height} pt tall, at the cap"
    );
    let inner = scrolled.inner_rect;
    assert!(
        scrolled.content_size.y <= inner.height() + 0.01,
        "rows {} pt tall overflow a {} pt viewport",
        scrolled.content_size.y,
        inner.height()
    );
    assert_eq!(scrolled.state.clamped_offset(), egui::Vec2::ZERO);
}

/// **Close settings** shows without scrolling, unless the window is so
/// short that it would take a line the rows need: there it is the last
/// row, reached with Tab. A click leaves no focus to give back, Enter
/// does.
#[test]
fn close_settings_is_pinned_where_there_is_room() {
    let mut run = settings_run(700.0, 520.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    let button = bounds(&run, "Close settings");
    let laid = run.drawn();
    let inner = laid.scrolled().inner_rect;
    // The view, or the rows where they are shorter than it.
    let rows = inner.height().min(laid.scrolled().content_size.y);
    assert!(
        button.top() >= inner.top() + rows - 0.01,
        "{button:?} is over the rows, {rows} pt of {inner:?}"
    );
    assert!(button.bottom() <= laid.panel.bottom());
    run.click(button.center());
    assert!(!run.app.settings_open);
    assert_eq!(run.app.settings_focus.frames_to_check, 0);

    let mut run = settings_run(700.0, 360.0);
    run.ctx.enable_accesskit();
    run.tab_to("Close settings", 120);
    run.frame(vec![]);
    let button = bounds(&run, "Close settings");
    let scrolled = run.drawn().scrolled();
    let inner = scrolled.inner_rect;
    assert!(scrolled.state.clamped_offset().y > 0.0);
    assert!(
        button.bottom() <= inner.bottom() + 1.0,
        "{button:?} is not in the rows, {inner:?}"
    );
    run.frame(key_tap(Key::Enter));
    assert!(!run.app.settings_open);
    assert_eq!(run.app.settings_focus.frames_to_check, 2);
}

/// egui scrolls to a focused widget only when assistive tech asks, so
/// Tab walked below the fold with nothing on screen to show for it.
#[test]
fn tab_brings_the_focused_row_into_view() {
    let mut run = settings_run(400.0, 220.0);
    run.frames(3);
    let mut rows_focused = 0;
    let mut scrolled_down = false;
    for _ in 0..60 {
        run.frame(key_tap(Key::Tab));
        // Focus moves within the Tab frame and the scroller is asked at
        // once, but egui animates the move and places the content a frame
        // behind the offset — a person sees it settle within two frames.
        run.frames(3);
        let Some(id) = run.ctx.memory(|m| m.focused()) else {
            continue;
        };
        let Some(response) = run.ctx.read_response(id) else {
            continue;
        };
        let laid = run.drawn();
        let scrolled = laid.scrolled();
        let inner = scrolled.inner_rect;
        let content = Rect::from_min_size(
            inner.min - scrolled.state.unclamped_offset(),
            scrolled.content_size,
        );
        // Only the rows are the scroller's business; the bar row's
        // buttons are outside it, though the scrolled content's rect
        // reaches up over them once the rows are scrolled far enough.
        if !content.contains_rect(response.rect) || response.rect.bottom() <= laid.bar_bottom {
            continue;
        }
        rows_focused += 1;
        scrolled_down |= scrolled.state.clamped_offset().y > 0.0;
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
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    // The body animates open; a second per frame has it fully open.
    run.click(run.node_rect("Customize colors").center());
    run.frame(vec![]);
    run.size.x = width;
    run.frames(3);
    // The section is open: its first swatch fits whatever the width.
    bounds(&run, "Background");

    // A widget cut off at the edge leaves the AccessKit tree.
    let crosshair = run
        .nodes
        .iter()
        .find_map(|(_, n)| {
            n.label()
                .is_some_and(|l| l.starts_with("Crosshair"))
                .then(|| n.bounds().map(to_rect))
        })
        .flatten()
        .expect("the last Graph swatch is cut off by the panel edge");
    assert!(
        crosshair.right() <= width,
        "the last Graph swatch runs off the panel: {crosshair:?}"
    );
    let scrolled = run.drawn().scrolled();
    assert!(
        scrolled.content_size.x <= scrolled.inner_rect.width(),
        "the rows overflow the panel: content {} wide in {}",
        scrolled.content_size.x,
        scrolled.inner_rect.width()
    );
    for (_, node) in &run.nodes {
        if let Some(b) = node.bounds().map(to_rect) {
            assert!(
                b.right() <= width,
                "{:?} runs off the panel: {b:?}",
                node.label().or(node.value())
            );
        }
    }
    // The Zoom row folded at the window, not at the swatch row.
    let first = bounds(&run, "30%");
    let last = bounds(&run, "300%");
    assert!(
        last.top() >= first.bottom(),
        "the Zoom row did not reflow: 30% at {first:?}, 300% at {last:?}"
    );
}

/// The Specifications fields follow their caption on a row of their
/// own, and fold within a window too narrow for the row.
#[test]
fn the_specifications_fields_follow_their_caption() {
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    let caption = bounds(&run, "Specifications:");
    let notes = bounds(&run, "Notes");
    assert!(caption.right() < bounds(&run, "Resolution").left());
    assert!(
        notes.top() < caption.bottom(),
        "the fields left their caption's row"
    );

    run.size.x = 340.0;
    run.frames(2);
    let caption = bounds(&run, "Specifications:");
    let notes = bounds(&run, "Notes");
    assert!(
        notes.top() >= caption.bottom(),
        "the row did not fold: {notes:?}"
    );
    assert!(notes.right() <= 340.0, "{notes:?}");
}

/// The settings with the Layout section opened, in a window wide
/// enough for three columns: that layout is the one in use and open.
fn layout_editor_run() -> SettingsRun {
    layout_editor_run_at(1400.0)
}

/// The same in a window `width` points wide.
fn layout_editor_run_at(width: f32) -> SettingsRun {
    let mut run = settings_run(width, 900.0);
    run.ctx.enable_accesskit();
    run.app.pick_layout(&run.ctx);
    run.frames(2);
    run.click(bounds(&run, "Layout").center());
    run
}

/// Click the widget labelled `label` in the settings.
fn click_label(run: &mut SettingsRun, label: &str) {
    run.frame(vec![]);
    run.click(bounds(run, label).center());
}

/// The bounds of the grip whose name starts with `name`.
fn grip_bounds(run: &SettingsRun, name: &str) -> Rect {
    node_rect(&run.nodes, |n| {
        n.label().is_some_and(|l| l.starts_with(name))
    })
    .unwrap_or_else(|| panic!("no {name:?} grip in the settings"))
}

/// Tab to the widget labelled `label`, then tap `key` on it.
fn key_on(run: &mut SettingsRun, label: &str, key: Key) {
    run.frame(vec![]);
    // A grip's name goes on to say where its panel is.
    let at = |run: &SettingsRun| run.focused().is_some_and(|l| l.starts_with(label));
    for _ in 0..200 {
        if at(run) {
            break;
        }
        run.frame(key_tap(Key::Tab));
    }
    assert!(at(run), "Tab never reached {label:?}");
    run.key(key);
}

/// The cards take the window's proportions: with the graph hidden the
/// recording's column is the one that takes the spare width, so its
/// card is the wide one, not the hidden graph's.
#[test]
fn a_hidden_graph_leaves_the_wide_card_to_the_recording() {
    let mut run = layout_editor_run();
    run.app.settings.layouts.all_mut()[2].set_shown(crate::settings::Panel::Graph, false);
    run.frames(5);
    // A grip sits at its card's right end.
    let end = |name: &str| grip_bounds(&run, name).right();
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
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    assert!(!shows(&run, "Reset layouts"));

    let mut run = layout_editor_run();
    run.frame(vec![]);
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
        assert!(shows(&run, text), "no {text:?}");
    }
    assert!(!shows(&run, "Column 4"));
    // The other two are behind their tabs: one grip for the graph,
    // not three.
    let labels = run.labels().into_iter();
    let grips = labels.filter(|l| l.starts_with("Move Graph using arrow keys"));
    assert_eq!(grips.count(), 1);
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
    key_on(&mut run, "Move Recording using arrow keys", Key::ArrowLeft);
    assert_eq!(column_of(&run, 2, Panel::Recording), Some(1));
    // The emptied column keeps its heading: an arrow's way back.
    run.frame(vec![]);
    bounds(&run, "Column 3");
    assert!(shows(&run, "Empty"), "the empty column is not named");
    // Side by side, right is to the foot of the next column.
    key_on(
        &mut run,
        "Move Statistics using arrow keys",
        Key::ArrowRight,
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
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.app.pick_layout(&run.ctx);
    run.frames(2);
    let caption = "3 columns at this width: Reading \u{00B7} Specifications \u{00B7} \
                   Statistics  |  Graph  |  Recording";
    assert!(
        shows(&run, caption),
        "the closed section does not say what it holds"
    );

    let mut run = layout_editor_run();
    key_on(&mut run, "Move Reading using arrow keys", Key::ArrowDown);
    key_on(&mut run, "Move Reading using arrow keys", Key::ArrowDown);
    // At the column's foot, down goes no further: not into the next.
    key_on(&mut run, "Move Reading using arrow keys", Key::ArrowDown);
    // Its grip says where it is now, for a screen reader to say.
    run.frame(vec![]);
    let mut labels = run.labels().into_iter();
    assert_eq!(
        labels.find(|l| l.starts_with("Move Reading")),
        Some("Move Reading using arrow keys: column 1, row 3 of 3")
    );
    // And the move itself was said, in a live region.
    assert!(
        run.nodes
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
    run.frame(vec![]);
    let from = grip_bounds(&run, "Move Reading using arrow keys").center();
    let graph = grip_bounds(&run, "Move Graph using arrow keys");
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
    run.frames(4);
    let row = |label: &str| grip_bounds(&run, label);
    let (statistics, graph) = (
        row("Move Statistics using arrow keys"),
        row("Move Graph using arrow keys"),
    );
    assert!(graph.top() > statistics.bottom() && graph.left() < statistics.right());
    key_on(&mut run, "Move Statistics using arrow keys", Key::ArrowDown);
    let middle: Vec<Panel> = run.app.settings.layouts.all()[2]
        .column(1)
        .map(|p| p.panel)
        .collect();
    assert_eq!(middle, [Panel::Statistics, Panel::Graph]);

    // Two columns, as cards or as a list: whichever it is, nothing
    // runs past the window's edge.
    click_label(&mut run, "2 columns");
    run.frames(4);
    let wide = run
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
    run.frame(vec![]);
    assert!(shows(&run, "Column 2") && !shows(&run, "Column 3"));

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
    click_label(&mut run, "Graph");
    run.frame(vec![]);
    assert!(!shows(&run, note));
    click_label(&mut run, "Recording");
    run.frame(vec![]);
    assert!(shows(&run, note));
}

/// A replay's frames come from the file whatever this row names — Connect
/// re-opens the recording — so the row is pinned the way the clock flags
/// pin it. Picking a meter used to save the choice and reconnect, and the
/// session went on playing the file under the name of another meter.
#[test]
fn a_replay_pins_the_device_row() {
    let mut run = settings_run(1200.0, 900.0);
    run.app.source.replay = Some(crate::ReplaySource::fixture());
    run.ctx.enable_accesskit();
    run.frames(2);

    let disabled = run.node("Device").is_disabled();
    assert!(disabled, "the list is still pickable during a replay");
    // And the row says how to get the choice back.
    bounds(&run, "(restart without --replay to pick a meter)");
}

/// A pick while the meter opens would start a second open on it, so
/// the Device row and the mock's chips wait until it is done.
#[test]
fn the_device_rows_wait_for_a_connect() {
    let mut run = settings_run(1200.0, 900.0);
    run.app.settings.shared.device_family = dmm_lib::mock::MOCK.id.to_string();
    run.app.connection.state = crate::app::ConnectionState::Connecting;
    run.ctx.enable_accesskit();
    run.frames(2);
    let disabled = |label: &str| run.node(label).is_disabled();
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
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frames(2);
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
    let tops = rows.map(|label| bounds(&run, label).top());
    for (pair, tops) in rows.windows(2).zip(tops.windows(2)) {
        assert!(tops[0] < tops[1], "{} is not above {}", pair[0], pair[1]);
    }
}

/// **Screen reader updates** picks the pace, Never included, and its checkbox
/// focus only; the reading takes both.
#[test]
fn an_announce_chip_sets_the_pace() {
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frame(vec![]);
    assert_eq!(run.app.settings.announce_interval_secs, Some(5));
    for (chip, want) in [("Never", None), ("30s", Some(30))] {
        run.frame(vec![]);
        run.click(bounds(&run, chip).center());
        assert_eq!(run.app.settings.announce_interval_secs, want, "{chip}");
        assert_eq!(
            run.app.reading_state().announce,
            crate::a11y::AnnouncePolicy::new(want, false),
            "{chip}"
        );
    }
    run.frame(vec![]);
    run.click(bounds(&run, "Only while the reading has focus").center());
    assert!(run.app.settings.announce_only_focused);
    assert!(run.app.reading_state().announce.focus_only);
}

/// Clicking the preset in use keeps its customizations in both modes;
/// picking another clears them, as the caption under the chips says.
#[test]
fn the_preset_in_use_clicked_again_keeps_its_colours() {
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    let custom = Some(crate::settings::HexColor(egui::Color32::from_rgb(
        0x12, 0x34, 0x56,
    )));
    run.app.settings.color_overrides.dark.background = custom;
    run.app.settings.color_overrides.light.background = custom;
    run.frames(2);
    run.click(bounds(&run, "Default (customized)").center());
    assert_eq!(run.app.settings.color_overrides.dark.background, custom);
    assert_eq!(run.app.settings.color_overrides.light.background, custom);

    run.frame(vec![]);
    run.click(bounds(&run, "High Contrast").center());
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
    let mut run = settings_run(1200.0, 900.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    assert!(!run.has("Language"), "the Language row is drawn");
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
    let mut run = settings_run(1200.0, 900.0);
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
    let mut run = settings_run(1200.0, 900.0);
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
    run.frame(vec![]);
    assert_eq!(run.node("Language").value(), Some("System (English)"));
    let row = bounds(&run, "Language:").top();
    assert!(
        bounds(&run, "Layout").top() < row,
        "not in the window group"
    );
    assert!(row < bounds(&run, "30%").top(), "not above Zoom");
    assert!(
        !run.says("Machine-translated, not yet reviewed."),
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
    run.tab_to("Language", 120);
    run.key(Key::Space);
    assert_eq!(
        run.focused(),
        Some("System (English)"),
        "focus is not on the live entry"
    );
    // A machine-translated language is marked in its own words, else in
    // English, whatever the window speaks.
    for spoken in [
        "Português (Brasil), tradução automática",
        "Deutsch, machine-translated",
    ] {
        assert!(run.has(spoken), "no entry named {spoken}");
    }
    // System, English, then Français.
    run.frame(key_tap(Key::ArrowDown));
    run.frame(key_tap(Key::ArrowDown));
    run.key(Key::Enter);
    run.frames(3);
    assert_eq!(run.app.settings.shared.language, "fr-CA");
    assert_eq!(run.app.l10n.language().id, "fr-CA");
    bounds(&run, "Langue (Language):");
    bounds(&run, "Zoom :");
    // What the file lacks stays English.
    bounds(&run, "Always on top");
    assert_eq!(run.app.speech.font_installs, 1, "fonts swapped per frame");

    run.app
        .choose_language(&run.ctx.clone(), LanguageChoice::Language(&LANGUAGES[2]));
    run.frame(vec![]);
    bounds(&run, "Idioma (Language):");
    bounds(&run, "Tradução automática, ainda não revisada.");
    assert_eq!(run.app.speech.font_installs, 2);

    // Back to System: English again, the setting empty.
    run.app
        .choose_language(&run.ctx.clone(), LanguageChoice::System);
    run.frame(vec![]);
    assert_eq!(run.app.settings.shared.language, "");
    bounds(&run, "Language:");
    assert_eq!(run.app.speech.font_installs, 3);
}

/// Customize colors opens near the foot of the panel, below the fold of a
/// short window: once open, the rows scroll to show it, header first.
#[test]
fn opening_customize_colors_scrolls_it_into_view() {
    let mut run = settings_run(1200.0, 590.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    assert_eq!(
        run.drawn().scrolled().state.clamped_offset(),
        egui::Vec2::ZERO
    );
    run.click(bounds(&run, "Customize colors").center());
    // Open, then the scroll's animation, a second a frame.
    run.frames(3);
    let scrolled = run.drawn().scrolled();
    let inner = scrolled.inner_rect;
    assert!(
        scrolled.state.clamped_offset().y > 0.0,
        "nothing scrolled: content {:?} in {inner:?}",
        scrolled.content_size
    );
    let header = bounds(&run, "Customize colors");
    assert!(
        header.top() >= inner.top() - 1.0,
        "the header is scrolled off the top: {header:?} in {inner:?}"
    );
    // And the swatches are on screen below it.
    let background = bounds(&run, "Background");
    assert!(
        background.bottom() <= inner.bottom() + 1.0,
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
        let mut run = settings_run(width, 1600.0);
        run.app.settings.overrides.bluetooth = Some(true);
        run.ctx.enable_accesskit();
        run.frames(2);
        let line = run.ctx.global_style().spacing.interact_size.y;
        for label in meter.iter().chain(&window) {
            let b = bounds(&run, label);
            assert!(
                b.bottom() - b.top() <= line + 0.5,
                "{label:?} folds at {width}: {b:?}"
            );
            assert!(b.right() <= width, "{label:?} runs off: {b:?}");
        }
        if width == 1200.0 {
            for row in [&meter[..], &window[..]] {
                let first = bounds(&run, row[0]).top();
                for label in &row[1..] {
                    assert_eq!(bounds(&run, label).top(), first, "{label:?}");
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
        let mut run = settings_run(width, 1600.0);
        run.app.on_wayland = true;
        run.ctx.enable_accesskit();
        run.frames(2);
        let [hide, on_top, note] = ["Hide window decorations", "Always on top", note.as_str()]
            .map(|label| bounds(&run, label));
        for b in [hide, on_top, note] {
            assert!(b.right() <= width, "runs off at {width}: {b:?}");
        }
        assert_eq!(hide.top(), on_top.top(), "the checkboxes split at {width}");
        assert!(hide.right() <= on_top.left(), "out of order at {width}");
        // A note that wraps spans the row from its left edge, so it is
        // placed by where it starts: on the checkbox's line.
        assert_eq!(
            note.top(),
            on_top.top(),
            "the note left the line at {width}"
        );
    }
}

fn open_customize_colors(run: &mut SettingsRun) {
    run.ctx.enable_accesskit();
    run.frames(2);
    run.click(run.node_rect("Customize colors").center());
    run.frame(vec![]);
}

/// Reset colors and Save as theme show once a colour is changed, and
/// not before: with nothing changed there is nothing to reset or save.
#[test]
fn the_colour_buttons_wait_for_a_change() {
    let mut run = settings_run(1200.0, 1200.0);
    open_customize_colors(&mut run);
    bounds(&run, "Background");
    assert!(!shows(&run, "Reset colors"));
    assert!(!shows(&run, "Save as theme\u{2026}"));

    *crate::theme::PaletteField::Background
        .override_slot(&mut run.app.settings.color_overrides.dark) =
        Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
    run.frame(vec![]);
    assert!(shows(&run, "Reset colors"));
    assert!(shows(&run, "Save as theme\u{2026}"));
}

/// The AccessKit nodes in reading order: depth first from the roots,
/// children in the order they were added — the order a screen reader
/// walks them.
fn reading_order(run: &SettingsRun) -> Vec<egui::accesskit::NodeId> {
    let children: std::collections::HashSet<_> = run
        .nodes
        .iter()
        .flat_map(|(_, n)| n.children().iter().copied())
        .collect();
    let mut todo: Vec<_> = run
        .nodes
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !children.contains(id))
        .collect();
    todo.reverse();
    let mut order = Vec::new();
    while let Some(id) = todo.pop() {
        order.push(id);
        if let Some((_, n)) = run.nodes.iter().find(|(nid, _)| *nid == id) {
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
    let mut run = settings_run(1200.0, 1200.0);
    open_customize_colors(&mut run);
    let order = reading_order(&run);
    let at = |text: &str| {
        let (id, _) = run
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
    let mut run = settings_run(1200.0, 1200.0);
    *crate::theme::PaletteField::Background
        .override_slot(&mut run.app.settings.color_overrides.dark) =
        Some(crate::settings::HexColor(egui::Color32::from_rgb(1, 2, 3)));
    open_customize_colors(&mut run);
    run.tab_to("Reset colors", 120);
    run.key(Key::Enter);
    assert!(!shows(&run, "Reset colors"), "the reset did not happen");
    assert_eq!(
        run.focused(),
        Some("Customize colors"),
        "the focus did not land on the section's header"
    );
}

/// The open section names the palette it edits beside its header, not
/// on a line of its own under it.
#[test]
fn the_editing_caption_sits_beside_the_header() {
    let mut run = settings_run(1200.0, 1200.0);
    open_customize_colors(&mut run);
    let header = bounds(&run, "Customize colors");
    let caption = bounds(&run, "(editing dark theme colors)");
    assert!(
        caption.top() >= header.top() && caption.bottom() <= header.bottom(),
        "the caption left the header's line: {caption:?} by {header:?}"
    );
    assert!(
        caption.left() >= header.right(),
        "{caption:?} overlaps {header:?}"
    );
    // And the swatches start under the header, not a caption line lower.
    let background = bounds(&run, "Background");
    let line = run.ctx.global_style().spacing.interact_size.y;
    assert!(
        background.top() < header.bottom() + line,
        "a line is left between the header and the swatches: {background:?}"
    );
}

/// A zoom picked on a short window reflows every row at the new scale
/// under the same scroll offset: the Zoom row is followed back into view,
/// whether a chip was clicked or the zoom came from a shortcut.
#[test]
fn the_zoom_row_stays_in_view_after_a_zoom_change() {
    let zoom_row_in_view = |run: &mut SettingsRun, label: &str| {
        run.frames(4);
        let chip = bounds(run, label);
        let inner = run.drawn().scrolled().inner_rect;
        assert!(
            chip.top() >= inner.top() - 1.0 && chip.bottom() <= inner.bottom() + 1.0,
            "{label} at {chip:?} is outside the {inner:?} viewport"
        );
    };
    let mut run = settings_run(1200.0, 520.0);
    run.ctx.enable_accesskit();
    run.frames(2);
    run.click(bounds(&run, "200%").center());
    assert_eq!(run.app.settings.zoom_pct, 200);
    zoom_row_in_view(&mut run, "200%");

    // Ctrl+Plus, as the shortcut sets it.
    run.app.settings.zoom_pct = 240;
    zoom_row_in_view(&mut run, "240%");
}

#[test]
fn the_scroller_spans_the_panel() {
    let run = settings_panel(400.0, 220.0);
    let right = run.drawn().scrolled().inner_rect.right();
    assert!(right >= 400.0 - 24.0, "scroller ends at {right} pt of 400");
}

/// The note on a window Android won't float wraps in a phone's width, and
/// its button, whole under it, is the way to the setting that forbids it.
#[test]
fn a_refused_floating_window_leads_to_the_setting() {
    let mut run = AppRun::new(test_app(), vec2(200.0, 200.0), |app, ui| {
        let color = ui.visuals().text_color();
        floating_refused_note(ui, &app.l10n, color)
    });
    run.ctx.enable_accesskit();
    run.frames(2);
    let screen = run.screen();
    let why = run.text_rect("Android's settings don't allow picture-in-picture for dmm-tools");
    let button = run.node_rect("Allow in Android settings");
    assert!(screen.contains_rect(why) && screen.contains_rect(button));
    assert!(button.top() >= why.bottom());

    // Soon enough to be a click and not a long press.
    run.step = 0.1;
    let pressed = click_frames(button.center(), egui::PointerButton::Primary).map(|events| {
        run.frame(events);
        *run.drawn()
    });
    assert_eq!(pressed, [false, false, true]);
}
