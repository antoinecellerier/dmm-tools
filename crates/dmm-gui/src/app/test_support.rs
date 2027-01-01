//! Helpers more than one of the GUI's test modules uses: an app before any
//! frame, a message handed to it from the acquisition thread, a key tapped
//! within one frame, the app in a window a test drives ([`AppRun`]), and the
//! pieces of a headless frame — running it, reading its AccessKit tree, finding
//! a widget's rect, clicking.

mod run;

pub(in crate::app) use run::{AppRun, is_still};

use super::connection::{ConnectedMeter, DmmMessage, Worker};
use super::{App, ConnectionState};
use crate::display::ReadoutPick;
use crate::layout::{Scrolled, found, scrolled};
use crate::settings::layouts::MAX_COLUMNS;
use crate::settings::{Panel, Settings};
use dmm_lib::flags::StatusFlags;
use dmm_lib::measurement::{MeasuredValue, Measurement};
use dmm_lib::protocol::Setting;
use egui::accesskit::{Node, NodeId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What `run` gives for each of `cases`, in their order, several at once: for a
/// test that draws many windows with nothing to do with each other. A case
/// builds its own app and context; one that panics fails the test as it would
/// alone.
pub(crate) fn on_threads<C: Sync, R: Send>(cases: &[C], run: impl Fn(&C) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    // A thread takes the next case as it ends one: some cost more than others.
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(case) = cases.get(i) else {
                return done;
            };
            done.push((i, run(case)));
        }
    };
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let done = threads.into_iter().map(|thread| thread.join());
        done.flat_map(|done| done.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, result)| result).collect()
}

/// The app on the default settings and the real clock, before any frame.
pub(crate) fn test_app() -> App {
    App::from_settings(Settings::default(), dmm_lib::Clock::real())
}

/// A context wearing `settings`' theme and colours as the app's first frame
/// leaves them in `Visuals`, and those colours.
pub(crate) fn themed_context(settings: Settings) -> (egui::Context, crate::theme::ThemeColors) {
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let ctx = super::styled_context();
    app.apply_theme(&ctx);
    app.apply_color_overrides(&ctx);
    let dark = ctx.global_style().visuals.dark_mode;
    let colors = app.settings.theme_colors(dark);
    (ctx, colors)
}

/// The app connected to a meter offering `commands`, a 1.234 reading in
/// `unit` on screen. The connected state is set by hand: no acquisition
/// thread runs.
pub(crate) fn connected_app(commands: &[&'static str], unit: &'static str) -> App {
    let settings = Settings {
        auto_connect: false,
        ..Settings::default()
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    app.connection.state = ConnectionState::Connected;
    app.connection.meter = Some(ConnectedMeter {
        supported_commands: commands.to_vec(),
        ..ConnectedMeter::test_fixture(None)
    });
    app.last_measurement = Some(dmm_lib::measurement::Measurement::test_fixture(
        dmm_lib::measurement::MeasuredValue::Normal(1.234),
        unit,
        dmm_lib::flags::StatusFlags::default(),
    ));
    app
}

/// [`connected_app`] on the registry entry `id`: its commands and its keys,
/// a reading in volts on screen.
pub(crate) fn connected_to(id: &str) -> App {
    let device = dmm_lib::protocol::registry::find_device(id).expect("a registry id");
    let profile = *(device.new_protocol)().profile();
    let mut app = connected_app(profile.supported_commands, "V");
    app.connection
        .meter
        .as_mut()
        .expect("a connected meter")
        .meter_keys = profile.meter_keys;
    app
}

impl App {
    /// Have the connected meter offer `choices`.
    pub(crate) fn offer(&mut self, choices: crate::display::ReadoutChoices<'_>) {
        let lists = &mut self.connection.choices;
        lists.set(Setting::Mode, choices.mode.to_vec());
        lists.set(Setting::Range, choices.range.to_vec());
        let meter = self.connection.meter.as_mut().expect("a connected meter");
        // Leaked: a profile's keys are static.
        meter.meter_keys.functions = Vec::leak(choices.keys.to_vec());
    }

    /// Hand the app one message from the acquisition thread. The sender is
    /// never dropped, so neither this drain nor a later frame's takes the
    /// channel for one whose thread has died.
    pub(crate) fn deliver(&mut self, msg: DmmMessage) {
        let (tx, rx) = mpsc::channel();
        tx.send(msg).expect("the channel is open");
        std::mem::forget(tx);
        self.connection.worker = Some(Worker::reading(rx));
        self.drain_messages();
    }
}

/// What `app` asks of the meter from here on, as it is read off: a worker with
/// no acquisition thread takes it.
pub(crate) fn picks(app: &mut App) -> impl FnMut() -> Vec<ReadoutPick> + use<> {
    let (worker, commands) = Worker::taking_commands();
    app.connection.worker = Some(worker);
    move || {
        let picked = commands.try_iter().map(|command| match command {
            super::connection::RemoteCommand::Named(name) => ReadoutPick::Press(name),
            super::connection::RemoteCommand::Select(what, id) => ReadoutPick::Select(what, id),
        });
        picked.collect()
    }
}

/// The commands `app` sends the meter from here on, by name.
pub(crate) fn sent_commands(app: &mut App) -> impl FnMut() -> Vec<&'static str> + use<> {
    let mut picks = picks(app);
    move || {
        let sent = picks().into_iter().map(|pick| match pick {
            ReadoutPick::Press(name) => name,
            _ => "a switch",
        });
        sent.collect()
    }
}

/// Key bindings as the settings file keeps them: each shortcut's id and
/// its keys, written out.
pub(crate) fn saved_keys(
    entries: &[(&str, &[&str])],
) -> std::collections::BTreeMap<String, Vec<String>> {
    entries
        .iter()
        .map(|(id, keys)| (id.to_string(), keys.iter().map(|k| k.to_string()).collect()))
        .collect()
}

/// The keymap `entries` give, as a desktop other than macOS reads them.
pub(in crate::app) fn keymap_of(entries: &[(&str, &[&str])]) -> super::shortcuts::Keymap {
    super::shortcuts::Keymap::new(&saved_keys(entries), false)
}

/// `key` pressed and released within one frame.
pub(crate) fn key_tap(key: egui::Key) -> Vec<egui::Event> {
    key_tap_with(key, egui::Modifiers::NONE)
}

/// `key` pressed and released within one frame, with `modifiers` held.
pub(crate) fn key_tap_with(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
}

/// `button` of the mouse pressed and released within one frame at `pos`,
/// with `modifiers` held.
pub(crate) fn button_tap(
    pos: egui::Pos2,
    button: egui::PointerButton,
    modifiers: egui::Modifiers,
) -> Vec<egui::Event> {
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers,
    };
    vec![egui::Event::PointerMoved(pos), press(true), press(false)]
}

/// A click of the primary mouse button at `pos` within one frame.
pub(crate) fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    button_tap(pos, egui::PointerButton::Primary, egui::Modifiers::NONE)
}

/// One frame on `ctx` from `raw`, as `Context::run_ui` runs it, with the
/// frame's texture changes dropped: nothing here paints, and a
/// `TexturesDelta` dropped without being applied fails a debug assertion.
pub(crate) fn headless_run(
    ctx: &egui::Context,
    raw: egui::RawInput,
    draw: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut out = ctx.run_ui(raw, draw);
    out.textures_delta.clear();
    out
}

/// [`headless_run`] of a window `screen` covers, at input time `time`, with
/// `events` delivered to it; `None` leaves the screen or time to egui.
pub(crate) fn headless_frame(
    ctx: &egui::Context,
    screen: Option<egui::Rect>,
    time: Option<f64>,
    events: Vec<egui::Event>,
    draw: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let raw = egui::RawInput {
        screen_rect: screen,
        time,
        events,
        ..Default::default()
    };
    headless_run(ctx, raw, draw)
}

/// Assert that every character of each of `glyphs` has a glyph in the app's
/// bundled fonts in `font`. One that has none draws as a box. Every such
/// glyph is named before the panic.
#[track_caller]
pub(crate) fn assert_glyphs_drawn(font: impl Into<egui::FontSelection>, glyphs: &[&str]) {
    let ctx = super::styled_context();
    ctx.set_fonts(super::appearance::font_definitions());
    let font = font.into();
    let mut boxed = Vec::new();
    headless_frame(&ctx, None, None, vec![], |ui| {
        let font = font.clone().resolve(ui.style());
        boxed = glyphs
            .iter()
            .filter(|glyph| {
                glyph
                    .chars()
                    .any(|c| !ui.ctx().fonts_mut(|fonts| fonts.has_glyph(&font, c)))
            })
            .map(|glyph| format!("{glyph:?}"))
            .collect();
    });
    assert!(
        boxed.is_empty(),
        "no glyph in the bundled fonts for {font:?}: {}",
        boxed.join(", ")
    );
}

/// Every shape a frame drew, in paint order, with each `Shape::Vec` opened
/// into the shapes it holds.
pub(crate) fn drawn_shapes(out: &egui::FullOutput) -> Vec<&egui::Shape> {
    fn open<'a>(shape: &'a egui::Shape, shapes: &mut Vec<&'a egui::Shape>) {
        match shape {
            egui::Shape::Vec(inner) => inner.iter().for_each(|s| open(s, shapes)),
            shape => shapes.push(shape),
        }
    }
    let mut shapes = Vec::new();
    for clipped in &out.shapes {
        open(&clipped.shape, &mut shapes);
    }
    shapes
}

/// Nothing the app draws nests a `Shape::Vec` today, so this is what holds
/// [`drawn_shapes`] to opening them.
#[test]
fn drawn_shapes_opens_nested_vecs() {
    let dot = |x| egui::Shape::circle_filled(egui::pos2(x, 0.0), 1.0, egui::Color32::RED);
    let out = egui::FullOutput {
        shapes: vec![egui::epaint::ClippedShape::new(
            egui::Rect::EVERYTHING,
            egui::Shape::Vec(vec![dot(1.0), egui::Shape::Vec(vec![dot(2.0), dot(3.0)])]),
        )],
        ..Default::default()
    };
    let xs: Vec<f32> = drawn_shapes(&out)
        .iter()
        .map(|shape| shape.visual_bounding_rect().center().x)
        .collect();
    assert_eq!(xs, [1.0, 2.0, 3.0]);
}

/// Every text a frame drew, in paint order: [`drawn_shapes`]' text shapes.
pub(crate) fn drawn_texts(out: &egui::FullOutput) -> Vec<&egui::epaint::TextShape> {
    drawn_shapes(out)
        .into_iter()
        .filter_map(|shape| match shape {
            egui::Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect()
}

/// A frame's AccessKit tree and the node it names as focused: empty and
/// `None` unless the context enabled AccessKit. With nothing focused the
/// focus is the root, which carries no bounds.
pub(crate) fn a11y(out: &egui::FullOutput) -> (Vec<(NodeId, Node)>, Option<NodeId>) {
    out.platform_output
        .accesskit_update
        .as_ref()
        .map(|update| (update.nodes.clone(), Some(update.focus)))
        .unwrap_or_default()
}

/// Where the first node `pred` accepts was drawn, if it has bounds.
pub(crate) fn node_rect(
    nodes: &[(NodeId, Node)],
    pred: impl Fn(&Node) -> bool,
) -> Option<egui::Rect> {
    nodes
        .iter()
        .find(|(_, n)| pred(n))
        .and_then(|(_, n)| n.bounds())
        .map(to_rect)
}

/// An AccessKit rect in egui's points.
pub(crate) fn to_rect(b: egui::accesskit::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(b.x0 as f32, b.y0 as f32),
        egui::pos2(b.x1 as f32, b.y1 as f32),
    )
}

/// A finger put down at `pos`, as egui-winit reports it: the touch beside
/// the pointer events it is translated into.
pub(crate) fn finger_down(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        finger(pos, egui::TouchPhase::Start),
        egui::Event::PointerMoved(pos),
        primary_button(pos, true),
    ]
}

/// The finger [`finger_down`] put down at `pos`, lifted there.
pub(crate) fn finger_up(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        finger(pos, egui::TouchPhase::End),
        primary_button(pos, false),
        egui::Event::PointerGone,
    ]
}

fn finger(pos: egui::Pos2, phase: egui::TouchPhase) -> egui::Event {
    egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(0),
        phase,
        pos,
        force: None,
    }
}

/// The primary mouse button going down (`pressed`) or up at `pos`, no
/// modifier held: half a click, or a drag's start or end.
pub(crate) fn primary_button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// A click of `button` at `pos` as a mouse sends it, a frame each: the
/// pointer moves there, the button goes down, it comes up.
pub(crate) fn click_frames(pos: egui::Pos2, button: egui::PointerButton) -> [Vec<egui::Event>; 3] {
    let press = |pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let moved = egui::Event::PointerMoved(pos);
    [
        vec![moved.clone()],
        vec![moved.clone(), press(true)],
        vec![moved, press(false)],
    ]
}

/// The light check mark is in none of the bundled fonts: the helper has to
/// say so, or every test built on it passes whatever it is given.
#[test]
#[should_panic(expected = "no glyph in the bundled fonts")]
fn assert_glyphs_drawn_names_a_missing_glyph() {
    assert_glyphs_drawn(egui::TextStyle::Button, &["\u{2713}"]);
}

/// The column beside the graph in the default two-column layout, for tests
/// that draw a column on its own.
pub(in crate::app) const SIDE_COLUMN: &[Panel] =
    &[Panel::Reading, Panel::Specifications, Panel::Statistics];

/// The default one-column layout's column, for the same tests.
pub(in crate::app) const ONE_COLUMN: &[Panel] = &Panel::ALL;

/// The forms a column's panels were last drawn in, and how high those that
/// take what is left are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct ColumnSeen {
    pub(in crate::app) reading: Option<&'static str>,
    pub(in crate::app) sub_values: Option<&'static str>,
    pub(in crate::app) statistics: Option<&'static str>,
    pub(in crate::app) specifications: Option<&'static str>,
    pub(in crate::app) graph: Option<f32>,
    pub(in crate::app) recording: Option<f32>,
}

impl ColumnSeen {
    /// Column `column` as it was last drawn in `ctx`.
    pub(in crate::app) fn drawn(ctx: &egui::Context, column: usize) -> Option<Self> {
        let found = found(ctx, ("column", column))?;
        let height = |panel: Panel| found.place(panel.key()).map(|place| place.h);
        Some(Self {
            reading: found.form("reading"),
            sub_values: found.form("sub-values"),
            statistics: found.form("statistics"),
            specifications: found.form("specifications"),
            graph: height(Panel::Graph),
            recording: height(Panel::Recording),
        })
    }

    pub(in crate::app) fn forms(&self) -> [Option<&'static str>; 3] {
        [self.reading, self.statistics, self.specifications]
    }
}

/// How the pages of a window's columns were last drawn.
pub(in crate::app) struct Columns {
    /// The one holding the reading.
    pub(in crate::app) reading: Scrolled,
    /// The one that takes the spare width, when it is another.
    pub(in crate::app) graph: Option<Scrolled>,
    pub(in crate::app) rest: Vec<Scrolled>,
    /// Each by its place in the layout.
    pub(in crate::app) seen: [Option<ColumnSeen>; MAX_COLUMNS],
}

impl Columns {
    /// Those of `app`'s window, last drawn in `ctx`.
    pub(in crate::app) fn drawn(app: &App, ctx: &egui::Context) -> Self {
        let layout = app.settings.layouts.current();
        let (mut reading, mut graph, mut recording, mut rest) = (None, None, None, vec![]);
        for c in 0..layout.columns() {
            let shown = layout.column(c).filter(|p| p.shown).map(|p| p.panel);
            let panels: Vec<Panel> = shown.filter(|p| app.draws(*p)).collect();
            let Some(page) = scrolled(ctx, ("column", c)).filter(|_| !panels.is_empty()) else {
                continue;
            };
            if panels.contains(&Panel::Reading) {
                reading = Some(page);
            } else if panels.contains(&Panel::Graph) {
                graph = Some(page);
            } else if panels.contains(&Panel::Recording) {
                recording = Some(page);
            } else {
                rest.push(page);
            }
        }
        if app.settings.shows(Panel::Graph) {
            rest.extend(recording);
        } else {
            graph = recording;
        }
        Self {
            reading: reading.expect("the reading's column"),
            graph,
            rest,
            seen: std::array::from_fn(|column| ColumnSeen::drawn(ctx, column)),
        }
    }
}

/// Hand `app` a 1.234 reading in `mode` taken at `at`, then run the
/// per-frame trim, as a frame does after draining.
pub(in crate::app) fn send(app: &mut App, mode: &'static str, at: Instant) {
    let mut m =
        Measurement::test_fixture(MeasuredValue::Normal(1.234), "V", StatusFlags::default());
    m.mode = mode.into();
    m.timestamp = at;
    app.deliver(DmmMessage::Measurement(m));
    app.trim_markers();
}

pub(in crate::app) fn numbers(app: &App) -> Vec<u32> {
    app.markers.iter().map(|m| m.number).collect()
}

pub(in crate::app) fn secs(t0: Instant, s: u64) -> Instant {
    t0 + Duration::from_secs(s)
}

/// What `at` says of each window of `sweep`: the same on the way there and
/// back, and nothing left is come to again.
pub(crate) fn sweep_forms<T: PartialEq + std::fmt::Debug>(
    sweep: &[egui::Vec2],
    mut at: impl FnMut(egui::Vec2) -> T,
) -> Vec<T> {
    let mut forms: Vec<_> = sweep.iter().map(|size| at(*size)).collect();
    let mut back: Vec<_> = sweep.iter().rev().map(|size| at(*size)).collect();
    back.reverse();
    assert_eq!(forms, back, "along {:?}..{:?}", sweep[0], sweep.last());
    forms.dedup();
    for (i, form) in forms.iter().enumerate() {
        assert!(!forms[..i].contains(form), "to and fro: {forms:?}");
    }
    forms
}

/// The windows from 12 points below each `middle` to 12 above, by a point.
pub(crate) fn a_point_apart(
    middles: impl IntoIterator<Item = f32>,
    window: impl Fn(f32) -> egui::Vec2,
) -> Vec<egui::Vec2> {
    let near = |at: f32| (-12..=12).map(move |by| at + by as f32);
    middles.into_iter().flat_map(near).map(window).collect()
}
