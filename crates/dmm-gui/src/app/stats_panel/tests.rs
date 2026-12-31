use super::*;
use crate::app::test_support::{headless_frame, test_app};
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use eframe::egui;
use std::time::{Duration, Instant};

/// The app after `values` volts, 100 ms apart, as the meter showed them
/// to four decimals: in the session and on the graph alike.
fn app_with(values: &[f64]) -> App {
    let mut app = test_app();
    push(&mut app, values);
    app
}

fn push(app: &mut App, values: &[f64]) {
    push_in(app, values, "DC V", "V");
}

/// As [`push`], in `mode` and `unit`.
fn push_in(app: &mut App, values: &[f64], mode: &'static str, unit: &'static str) {
    let t0 = app
        .last_measurement
        .as_ref()
        .map_or_else(Instant::now, |m| m.timestamp + Duration::from_millis(100));
    for (i, v) in values.iter().enumerate() {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(*v), unit, StatusFlags::default());
        m.mode = mode.into();
        let shown = format!("{v:.4}");
        m.display_raw = Some(shown.clone());
        m.timestamp = t0 + Duration::from_millis(100 * i as u64);
        app.capture.session.push(&m);
        app.graph.push(*v, m.timestamp, mode, unit, Some(&shown));
        app.last_measurement = Some(m);
    }
}

/// A line drawn: its text, where it sits, and each glyph's x.
#[derive(Debug)]
struct Drawn {
    text: String,
    rect: egui::Rect,
    /// Each glyph's left x and its advance.
    glyphs: Vec<(f32, f32)>,
}

impl Drawn {
    /// The x where the first occurrence of `needle` starts and ends.
    fn span_of(&self, needle: &str) -> (f32, f32) {
        let start = self.text.find(needle).expect(needle);
        let first = self.text[..start].chars().count();
        let n = needle.chars().count();
        let left = self.glyphs[first].0;
        let (x, advance) = self.glyphs[first + n - 1];
        (left, x + advance)
    }
}

/// The height the column has for the table: all it takes, or so little
/// that it takes the shape that needs the least.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Room {
    Plenty,
    Short,
}

/// Draw the section in the width `ui` has, and say in which shape.
fn show_in(app: &mut App, ui: &mut Ui, room: Room) -> Option<&'static str> {
    let node = app.stats_panel(ui);
    let mut area = ui.available_rect_before_wrap();
    area.max.y = match room {
        Room::Plenty => f32::INFINITY,
        Room::Short => area.min.y + 1.0,
    };
    crate::layout::show(app, ui, area, ui.scope_id(), &node).form("statistics")
}

/// Draw the section in a `width` wide column, `frames` times; the shape
/// and the lines of the last frame.
fn draw(app: &mut App, room: Room, width: f32, frames: usize) -> (&'static str, Vec<Drawn>) {
    let ctx = crate::app::styled_context();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0));
    let mut shape = None;
    let mut out = None;
    for _ in 0..frames {
        out = Some(headless_frame(&ctx, Some(screen), None, vec![], |ui| {
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, 1200.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                shape = show_in(app, ui, room);
            });
        }));
    }
    let out = out.expect("a frame");
    let mut drawn: Vec<Drawn> = crate::app::test_support::drawn_texts(&out)
        .into_iter()
        .map(|t| {
            let mut glyphs = Vec::new();
            for row in &t.galley.rows {
                for g in &row.glyphs {
                    glyphs.push((t.pos.x + row.pos.x + g.pos.x, g.advance_width));
                }
            }
            Drawn {
                text: t.galley.text().to_string(),
                rect: t.galley.rect.translate(t.pos.to_vec2()),
                glyphs,
            }
        })
        .collect();
    // Galleys on one line are one line, as a selection copies them:
    // Session's is split around Reset.
    // Reset's icon is a button, not the line's text.
    drawn.retain(|d| d.text != RESET_ICON);
    drawn.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    let mut clusters: Vec<Vec<Drawn>> = Vec::new();
    for d in drawn {
        match clusters.last_mut() {
            Some(c) if (c[0].rect.top() - d.rect.top()).abs() < 3.0 => c.push(d),
            _ => clusters.push(vec![d]),
        }
    }
    let lines = clusters
        .into_iter()
        .map(|mut c| {
            c.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
            let mut parts = c.into_iter();
            let mut line = parts.next().expect("a galley");
            for d in parts {
                line.text.push(' ');
                line.glyphs.push((line.rect.right(), 0.0));
                line.text.push_str(&d.text);
                line.glyphs.extend(d.glyphs);
                line.rect = line.rect.union(d.rect);
            }
            line
        })
        .collect();
    (shape.expect("drawn"), lines)
}

fn line<'a>(drawn: &'a [Drawn], starts: &str) -> &'a Drawn {
    drawn
        .iter()
        .find(|d| d.text.starts_with(starts))
        .unwrap_or_else(|| panic!("no line starts {starts:?} in {drawn:#?}"))
}

/// A sine between 2 and 8 V, as the mock's DC V draws.
fn sine(n: usize) -> Vec<f64> {
    (0..n).map(|i| 5.0 + 3.0 * (i as f64 / 9.0).sin()).collect()
}

/// Each place takes the shape its width allows, and nothing is drawn
/// past the column's edge in any of them, in English or in French.
#[test]
fn the_table_takes_the_shape_its_width_allows() {
    for (place, width, want) in [
        (Room::Plenty, 766.0, "transposed"),
        (Room::Short, 520.0, "lines"),
        (Room::Short, 300.0, "lines"),
        // Lines fold there past the table's height.
        (Room::Short, 224.0, "columns"),
        (Room::Plenty, 1000.0, "transposed"),
        (Room::Plenty, 224.0, "columns"),
        (Room::Plenty, 164.0, "stacked"),
    ] {
        for language in ["en-US", "fr"] {
            let mut app = app_with(&sine(60));
            app.l10n = std::sync::Arc::new(crate::l10n::startup(language));
            let (shape, drawn) = draw(&mut app, place, width, 2);
            if language == "en-US" {
                assert_eq!(shape, want, "{place:?} at {width}");
            }
            for d in &drawn {
                assert!(
                    d.rect.right() <= width + 0.5,
                    "{language} {place:?} at {width}: {:?} ends at {}",
                    d.text,
                    d.rect.right()
                );
            }
        }
    }
}

/// Each integral is in its own group's row: the screenshot that started
/// this had the session's after the visible window's line.
#[test]
fn each_integral_is_drawn_with_its_group() {
    let mut app = app_with(&sine(60));
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    let session = line(&drawn, "Session");
    let visible = line(&drawn, "Visible");
    assert!(session.text.contains("V\u{b7}s"), "{}", session.text);
    assert!(visible.text.contains("V\u{b7}s"), "{}", visible.text);
    assert!(session.rect.bottom() <= visible.rect.top() + 1.0);
}

/// In columns, a row copies as its caption and its figures, a space
/// apart; each group's numbers end on one edge and its units start on
/// another, the span ending on the numbers' and the count starting on
/// the units'.
#[test]
fn the_columns_line_up() {
    let mut app = app_with(&[1.0, 12.5, 3.25]);
    let (shape, drawn) = draw(&mut app, Room::Plenty, 240.0, 2);
    assert_eq!(shape, "columns");
    let min = line(&drawn, "Min");
    assert_eq!(min.text, "Min 1.0000 V 1.0000 V");
    let edge = |d: &Drawn, needle: &str| d.span_of(needle);
    let max = line(&drawn, "Max");
    let (_, min_end) = edge(min, "1.0000");
    let (_, max_end) = edge(max, "12.5000");
    assert!((min_end - max_end).abs() < 0.5, "{min_end} vs {max_end}");
    let (v_min, _) = edge(min, "V");
    let (v_max, _) = edge(max, "V");
    assert!((v_min - v_max).abs() < 0.5, "{v_min} vs {v_max}");
    let meta = drawn
        .iter()
        .find(|d| d.text.contains('#'))
        .expect("the spans and counts");
    let (_, span_end) = edge(meta, " s");
    // Within a pixel: the span and count are in the proportional font,
    // whose glyphs' advances need not add up to the width it measures.
    assert!((span_end - min_end).abs() < 1.0, "{span_end} vs {min_end}");
    let (count_start, _) = edge(meta, "#3");
    assert!(
        (count_start - v_min).abs() < 1.0,
        "{count_start} vs {v_min}"
    );
}

/// Dragged over, two rows copy as they read.
#[test]
fn a_selection_copies_the_rows_as_lines() {
    let mut app = app_with(&[1.0, 12.5, 3.25]);
    let ctx = crate::app::styled_context();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(240.0, 1200.0));
    let mut time = 0.0;
    let mut frame = |events| {
        time += 0.1;
        headless_frame(&ctx, Some(screen), Some(time), events, |ui| {
            show_in(&mut app, ui, Room::Plenty);
        })
    };
    frame(vec![]);
    let out = frame(vec![]);
    let texts = crate::app::test_support::drawn_texts(&out);
    let at = |words: &str| {
        let mut all = texts.iter().filter(|t| t.galley.text() == words);
        all.next_back().expect(words).visual_bounding_rect()
    };
    let (from, to) = (at("Min").left_center(), at("12.5000").right_center());
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(vec![egui::Event::PointerMoved(from)]);
    frame(vec![button(from, true)]);
    frame(vec![egui::Event::PointerMoved(to + egui::vec2(2.0, 0.0))]);
    frame(vec![button(to, false)]);
    let out = frame(vec![egui::Event::Copy]);
    let copied = out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let rows = "Min 1.0000 V 1.0000 V\nMax 12.5000 V 12.5000";
    assert_eq!(copied.as_deref(), Some(rows));
}

/// In a column at its least width the strip keeps inside it: the
/// span and count go under the group's name where they do not fit
/// after it.
#[test]
fn the_strip_holds_inside_a_narrow_column() {
    for width in [150.0, 180.0, 230.0] {
        // Five minutes of it: a count of four digits.
        let mut app = app_with(&sine(3000));
        let (_, drawn) = draw(&mut app, Room::Short, width, 2);
        for d in &drawn {
            assert!(
                d.rect.right() <= width + 0.5,
                "at {width}: {:?} ends at {}",
                d.text,
                d.rect.right()
            );
        }
    }
}

/// Figures that tick wider and back never change the shape, move a
/// column or re-wrap a line, at a width either side of where the shape
/// changes.
#[test]
fn ticking_figures_move_nothing() {
    for (place, width) in [
        (Room::Plenty, 224.0),
        (Room::Short, 520.0),
        (Room::Short, 300.0),
    ] {
        let mut app = app_with(&sine(40));
        let (first, before) = draw(&mut app, place, width, 2);
        let layout = |d: &[Drawn]| -> Vec<(f32, f32)> {
            d.iter().map(|d| (d.rect.top(), d.rect.left())).collect()
        };
        for v in [9.99, 10.0, -9.99, 0.001] {
            push(&mut app, &[v]);
            let (shape, after) = draw(&mut app, place, width, 1);
            assert_eq!(shape, first, "{place:?} at {width} after {v}");
            assert_eq!(layout(&after).len(), layout(&before).len(), "{v}");
            for (a, b) in layout(&after).iter().zip(layout(&before)) {
                assert!((a.0 - b.0).abs() < 0.5, "{place:?} {v}: a line moved");
            }
        }
    }
}

/// The columns stand further apart in a panel with room for that.
#[test]
fn a_wide_panel_sets_the_columns_further_apart() {
    let pitch = |width| {
        let mut app = app_with(&[1.0, 12.5, 3.25]);
        let (shape, drawn) = draw(&mut app, Room::Plenty, width, 2);
        assert_eq!(shape, "columns", "at {width}");
        let min = line(&drawn, "Min");
        let numbers: Vec<f32> = min
            .text
            .match_indices("1.0000")
            .map(|(i, _)| {
                let first = min.text[..i].chars().count();
                min.glyphs[first].0
            })
            .collect();
        numbers[1] - numbers[0]
    };
    let (tight, wide) = (pitch(224.0), pitch(384.0));
    let grown = wide - tight;
    assert!(grown > 10.0, "{tight} then {wide}");
    assert!(
        grown <= (WIDE_GAP - GAP) * PANEL_TEXT_SIZE + 0.5,
        "{tight} then {wide}"
    );
}

/// A transposed table's captions are centred over their numbers and
/// units, so a caption wider than them (a translation) has room either
/// side.
#[test]
fn captions_are_centred_over_their_figures() {
    let mut app = app_with(&sine(40));
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    let captions = line(&drawn, "Statistics");
    let session = line(&drawn, "Session");
    let (min_l, min_r) = captions.span_of("Min");
    let figure = app.capture.session.stats().min.expect("a minimum");
    let figure = format!("{figure:.4} V");
    let (fig_l, fig_r) = session.span_of(&figure);
    let (a, b) = ((min_l + min_r) / 2.0, (fig_l + fig_r) / 2.0);
    assert!((a - b).abs() < 1.5, "Min at {a}, its figure at {b}");
}

/// The wrapped lines open with the group's name, span and count, then
/// the figures, each its caption and value.
#[test]
fn a_narrow_strip_writes_each_group_as_a_line() {
    let mut app = app_with(&sine(40));
    let (shape, drawn) = draw(&mut app, Room::Short, 520.0, 2);
    assert_eq!(shape, "lines");
    let session = line(&drawn, "Session");
    assert!(
        session.text.contains(" s \u{b7} #40 \u{b7} Min "),
        "{}",
        session.text
    );
}

/// The session's span and count lead its row in a transposed table.
#[test]
fn a_transposed_row_opens_with_its_span_and_count() {
    let mut app = app_with(&sine(40));
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    let session = line(&drawn, "Session");
    assert!(
        session.text.starts_with("Session 3 s #40 "),
        "{}",
        session.text
    );
}

/// A count running past its unit slot moves the next column clear, so
/// that column's span still ends on its numbers' edge rather than being
/// pushed off it. Ohms, with no integral, keep the unit column narrow; a
/// window over the whole session and cursors far apart give the visible
/// and cursors' groups long spans, and the cursors' column follows the
/// visible one with no Reset between them to hold it off.
#[test]
fn a_long_count_keeps_clear_of_the_next_column() {
    let mut app = test_app();
    app.graph.time_window_secs = 3600.0;
    push_in(&mut app, &sine(20_000), "\u{3a9}", "\u{3a9}");
    app.graph.cursors.place_both(10.0, 1990.0);
    // The narrowest the columns take, where nothing is spread.
    let width = (150..400)
        .map(|w| w as f32)
        .find(|w| draw(&mut app, Room::Plenty, *w, 2).0 == "columns")
        .expect("columns at some width");
    let (_, drawn) = draw(&mut app, Room::Plenty, width, 2);
    let meta = drawn
        .iter()
        .find(|d| d.text.contains("#20000"))
        .expect("the spans and counts");
    let max = line(&drawn, "Max");
    // The cursors' span, the third: "33m 19s #20000 33m 19s #20000 33m 00s #19801".
    let parts: Vec<&str> = meta.text.split(" #").collect();
    let span = parts[2]
        .split_once(' ')
        .map(|(_, span)| span)
        .expect("three spans");
    let (_, span_end) = meta.span_of(span);
    let number = max.text.rsplit(' ').nth(1).expect("a last figure");
    let start = max.text.rfind(number).expect("its number");
    let first = max.text[..start].chars().count();
    let (x, advance) = max.glyphs[first + number.chars().count() - 1];
    let number_end = x + advance;
    assert!(
        (span_end - number_end).abs() < 1.0,
        "{span:?} ends at {span_end}, its numbers at {number_end}: {:?}",
        meta.text
    );
}

/// At the narrowest panel, with wide figures and a six-digit count, the
/// stacked shape gives each span and count a line of their own rather
/// than running past the panel's edge.
#[test]
fn the_stacked_shape_stays_inside_a_narrow_panel() {
    let mut app = test_app();
    app.l10n = std::sync::Arc::new(crate::l10n::startup("fr"));
    let values: Vec<f64> = (0..120_000)
        .map(|i| 399.0 * (f64::from(i) / 9.0).sin())
        .collect();
    push_in(&mut app, &values, "DC mV", "mV");
    let (shape, drawn) = draw(&mut app, Room::Plenty, 164.0, 2);
    assert_eq!(shape, "stacked");
    assert!(drawn.iter().any(|d| d.text.contains("#120000")));
    for d in &drawn {
        assert!(
            d.rect.right() <= 164.5,
            "{:?} ends at {}",
            d.text,
            d.rect.right()
        );
    }
}

/// Spans as the graph's time axis writes them, whole seconds.
#[test]
fn spans_read_like_the_time_axis() {
    assert_eq!(span_text(None), crate::NO_DATA);
    assert_eq!(span_text(Some(2.37)), "2 s");
    assert_eq!(span_text(Some(59.9)), "59 s");
    assert_eq!(span_text(Some(109.0)), "1m 49s");
    assert_eq!(span_text(Some(7500.0)), "2h 05m");
}

/// NCV levels in view: Min and Max as the whole numbers they are, the
/// average to one decimal, and no integral for a level.
#[test]
fn visible_levels_read_as_whole_numbers() {
    let mut levels = RunningStats::new();
    for l in [0.0, 2.0, 3.0] {
        levels.push(l);
    }
    let vis = GroupFigures::new(Group::Visible, &levels, "", FigureStyle::Level, None, None);
    let figures = [&vis.min, &vis.max, &vis.avg, &vis.sd].map(|f| f.number.clone());
    assert_eq!(figures, ["0", "3", "1.7", "1.5"]);
    // A level has no unit, so the panel finds no integral to show.
    assert_eq!(stats::integral_display(6.0, ""), None);
}

/// A session carried from MΩ down to Ω writes each figure in a range
/// the meter showed, to that range's decimals, and the integral to five
/// significant digits, as the CLI summary writes them.
#[test]
fn session_figures_keep_the_meters_ranges() {
    let mut session = dmm_lib::stats::SeriesStats::new(false);
    for (display, value, unit) in [
        (" 1.2341", 1.2341, "M\u{3a9}"),
        (" 0.2201", 0.2201, "k\u{3a9}"),
        ("219.82", 219.82, "\u{3a9}"),
    ] {
        let mut m =
            Measurement::test_fixture(MeasuredValue::Normal(value), unit, StatusFlags::default());
        m.display_raw = Some(display.to_string());
        session.push(&m);
    }
    let as_shown = FigureStyle::AsShown(session.shown());
    let whole = GroupFigures::new(
        Group::Session,
        &session.stats(),
        "\u{3a9}",
        as_shown,
        Some((0.000_012_34, "mAh")),
        None,
    );
    let text = |f: &Figure| f.text();
    assert_eq!(text(&whole.min), "219.82 \u{3a9}");
    assert_eq!(text(&whole.max), "1.2341 M\u{3a9}");
    assert_eq!(text(&whole.avg), "411.5133 k\u{3a9}");
    assert_eq!(text(&whole.sd), "712.3810 k\u{3a9}");
    assert_eq!(
        whole.integral.as_ref().map(text).as_deref(),
        Some("12.340 nAh")
    );

    // A plotted sub-value in the same base unit isn't what the meter
    // showed in those ranges: five significant digits in its own prefix.
    let sub_value = GroupFigures::new(
        Group::Visible,
        &session.stats(),
        "\u{3a9}",
        FigureStyle::Significant,
        None,
        None,
    );
    assert_eq!(text(&sub_value.avg), "411.51 k\u{3a9}");
}

/// Reset, beside Session's name in every shape, says what it does on
/// hover, and a click starts the session's figures over.
#[test]
fn reset_explains_itself_and_resets() {
    for (place, width) in [
        (Room::Plenty, 224.0),
        (Room::Plenty, 164.0),
        (Room::Plenty, 766.0),
        (Room::Short, 520.0),
    ] {
        let mut app = app_with(&sine(40));
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0));
        let frame = |app: &mut App, time: f64, events: Vec<egui::Event>| {
            headless_frame(&ctx, Some(screen), Some(time), events, |ui| {
                let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1200.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    show_in(app, ui, place);
                });
            })
        };
        let out = frame(&mut app, 0.0, vec![]);
        let (nodes, _) = crate::app::test_support::a11y(&out);
        let reset = crate::app::test_support::node_rect(&nodes, |n| n.label() == Some("Reset"))
            .unwrap_or_else(|| panic!("{place:?} at {width}: no Reset"));
        assert!(
            reset.right() <= width,
            "{place:?} at {width}: Reset at {reset:?}"
        );
        let mut tip = false;
        for t in 1..6 {
            let events = if t == 1 {
                vec![egui::Event::PointerMoved(reset.center())]
            } else {
                vec![]
            };
            let out = frame(&mut app, f64::from(t), events);
            tip |= crate::app::test_support::drawn_texts(&out)
                .iter()
                .any(|t| t.galley.text().starts_with("Reset Min / Max"));
        }
        assert!(tip, "{place:?} at {width}: no hover text on Reset");
        assert!(app.capture.session.stats().count > 0);
        for (t, events) in
            crate::app::test_support::click_frames(reset.center(), egui::PointerButton::Primary)
                .into_iter()
                .enumerate()
        {
            frame(&mut app, 10.0 + 0.05 * t as f64, events);
        }
        assert_eq!(
            app.capture.session.stats().count,
            0,
            "{place:?} at {width}: not reset"
        );
    }
}

/// The cursors' group, while their tool is on, follows Visible with a
/// Δ row in the cursors' colour; until both are placed its figures are
/// dashes and the toolbar says how to place them.
#[test]
fn the_cursors_join_the_table_while_their_tool_is_on() {
    let mut app = app_with(&sine(60));
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    assert!(drawn.iter().all(|d| !d.text.starts_with("A\u{2013}B")));
    app.graph.cursors.active = true;
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    let ab = line(&drawn, "A\u{2013}B");
    assert!(ab.text.contains(crate::NO_DATA), "{}", ab.text);
    assert!(line(&drawn, "Visible").rect.top() < ab.rect.top());
    app.update_cursor_readout();
    assert!(app.graph.cursor_readout.is_empty(), "the hint until placed");

    app.graph.cursors.place_both(1.0, 3.0);
    let (_, drawn) = draw(&mut app, Room::Plenty, 766.0, 2);
    let captions = line(&drawn, "Statistics");
    assert!(captions.text.contains("\u{394}"), "{}", captions.text);
    assert!(
        line(&drawn, "A\u{2013}B")
            .text
            .starts_with("A\u{2013}B 2.00 s #21 ")
    );
}

/// With Statistics shown, the toolbar keeps ΔT and Δ; hidden, it writes
/// every figure, as the table would, a separator after each but the last.
#[test]
fn the_cursor_readout_is_short_beside_the_table() {
    let mut app = app_with(&sine(60));
    app.graph.cursors.active = true;
    app.graph.cursors.place_both(1.0, 3.0);
    app.update_cursor_readout();
    let short = app.graph.cursor_readout.clone();
    assert_eq!(short.len(), 2, "{short:?}");
    assert_eq!(short[0], "\u{394}T 2.00 s \u{b7}");
    assert!(short[1].starts_with("\u{394} "), "{short:?}");
    app.settings.set_shown(Panel::Statistics, false);
    app.update_cursor_readout();
    let full = &app.graph.cursor_readout;
    assert_eq!(full[0], short[0]);
    assert_eq!(
        full[1],
        format!("{} \u{b7}", short[1]),
        "Δ, a separator after it now"
    );
    assert!(full.iter().any(|f| f.starts_with("\u{222b} ")), "{full:?}");
    assert!(full.iter().any(|f| f.starts_with("Mean ")), "{full:?}");
    assert_eq!(full.last().map(String::as_str), Some("#21"));
}

/// The readout writes its integral as the panel does: a second at 1 µA
/// is well under what four decimals of a mAh could show.
#[test]
fn the_cursor_readout_writes_the_integral_in_a_readable_prefix() {
    let mut app = test_app();
    push_in(&mut app, &[0.001, 0.001], "DC A", "mA");
    app.graph.cursors.active = true;
    app.graph.cursors.place_both(0.0, 0.1);
    app.settings.set_shown(Panel::Statistics, false);
    app.update_cursor_readout();
    let readout = &app.graph.cursor_readout;
    assert!(
        readout.iter().any(|f| f.starts_with("\u{222b} 27.778 pAh")),
        "{readout:?}"
    );
}

/// One skipped gap is one gap.
#[test]
fn the_gap_warning_counts_in_the_singular() {
    let l10n = crate::l10n::english();
    assert_eq!(
        tr!(l10n, "stats-gaps", count = 1u64, limit = "2"),
        "\u{26a0} 1 gap >2s skipped"
    );
    assert_eq!(
        tr!(l10n, "stats-gaps", count = 3u64, limit = "2"),
        "\u{26a0} 3 gaps >2s skipped"
    );
}
