//! The application: the [`App`] state every panel reads and writes, and the
//! per-frame `ui` that lays the panels out.
//!
//! The concerns live in submodules — [`appearance`] (fonts, theme, zoom),
//! [`connection`] (the link to the meter: the acquisition thread, its channel
//! and the messages it sends), [`device`] (which meter the session is about),
//! [`session`] (what starts the readings held again),
//! [`connection_issue`] (why there is nothing to read, as text),
//! [`capture`] (the reading pipeline and the stores it fills),
//! [`held_reading`], [`plot_input`], [`top_bar`], [`toast`], [`controls`],
//! [`layout`] (the panels and their columns), [`big_meter`], [`window_size`] (the
//! smallest one), [`notices`], [`stats_panel`], [`recording_panel`], [`recording_log`],
//! [`marking`] (placing markers), [`export`], [`import`], [`transform_ui`],
//! [`shortcuts`] (the help and its editor among them), [`update_check`] and
//! [`whats_new`] — all of which add methods to the one [`App`] declared here,
//! so no panel owns state of its own.

mod alarm;
mod appearance;
mod big_meter;
mod bluetooth_device;
mod capture;
mod commands;
mod connection;
mod connection_issue;
mod controls;
mod device;
mod export;
mod floating;
mod held_reading;
mod import;
mod language;
mod layout;
mod marking;
mod notices;
mod pins;
mod plot_input;
mod recording_log;
mod recording_panel;
mod session;
mod settings_focus;
mod shortcuts;
mod stats_panel;
mod status;
mod system_fonts;
mod task;
#[cfg(test)]
pub(crate) mod test_support;
mod toast;
mod top_bar;
mod transform_ui;
pub(crate) mod update_check;
mod whats_new;
mod window_size;

use crate::settings::Panel;
use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::Setting;
use dmm_lib::transform::Transform;
use eframe::egui;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::display;
use crate::graph::Graph;
use crate::settings::{DeferredSave, SaveDue, Settings, ThemeChoice, ThemeMode};
pub(crate) use appearance::{PANEL_TEXT_SIZE, SMALL_TEXT_SIZE, Sizing};
use appearance::{UiColorKey, font_definitions, frame_panel, install_styles, on_frame};
use capture::Capture;
use connection::{Connection, ConnectionState, RemoteCommand, ThreadControl};
use device::SelectedDevice;
use export::PendingExport;
pub(crate) use layout::big_meter_toggle_width;
use recording_panel::RecordingPanel;
use toast::{Toast, Toasts};
use transform_ui::TransformEditor;
use window_size::WindowContent;

/// How often a recording redraws for its elapsed-time label when nothing else
/// does (paused, or a silent meter). Real time, not the session clock: the
/// label rounds to whole seconds, and a quarter-second tick keeps it at most
/// that late whatever the clock's scale.
const RECORDING_LABEL_TICK: std::time::Duration = std::time::Duration::from_millis(250);

/// Big meter display mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
enum BigMeterMode {
    #[default]
    Off,
    /// Value + mode line + command buttons (no graph/stats/specs).
    Full,
    /// Value + mode line only (no top bar, no buttons).
    Minimal,
}

/// Keyboard shortcut help overlay: whether it is showing, and the focus
/// bookkeeping that returns the keyboard where it came from.
#[derive(Default)]
struct ShortcutHelp {
    /// Whether the keyboard shortcut help overlay is open.
    open: bool,
    /// Widget id that opened the shortcut help window — focus is restored to
    /// this widget when the window closes so keyboard users don't lose place.
    opener: Option<egui::Id>,
    /// Pending focus target to restore after the shortcut help modal closes.
    /// The restore is deferred until `top_modal_layer` has actually cleared —
    /// otherwise egui's `create_widget` calls `surrender_focus` on widgets
    /// below the modal layer (still committed from the close frame) and
    /// wipes any focus we set in the close path.
    restore_focus: Option<egui::Id>,
    /// Set on the frame the shortcut help window is opened so the next frame
    /// can focus the first widget inside it (one-shot trigger).
    focus_pending: bool,
    /// Scroll the help's scroller is owed this frame, from a key the modal
    /// has to handle itself. Set by `handle_shortcut_help_keys` before the
    /// panels and spent when the modal draws.
    scroll: HelpScroll,
    /// The shortcut editor, while the modal shows it in place of the help.
    editor: Option<shortcuts::editor::Editor>,
    /// The key last pressed for a waiting chip of the editor, until it is
    /// let go: held on, it presses nothing.
    captured_key: Option<egui::Key>,
    /// The prompt that asks before every shortcut is reset, over the help
    /// or the editor.
    reset_prompt: shortcuts::help::ResetPrompt,
    /// Set when that prompt hands the keyboard back to the help's reset
    /// button (one-shot trigger).
    focus_reset: bool,
    /// How tall the editor's groups are. Kept between its shows, so that it
    /// opens in the layout it left.
    editor_heights: shortcuts::editor::GroupHeights,
    /// Set when the editor hands the modal back to the help, so the button
    /// that opened it gets the keyboard back (one-shot trigger).
    focus_customize: bool,
}

/// A pending keyboard scroll of the shortcut help.
///
/// `Lines` and `Page` carry a direction: `1.0` towards the end of the list,
/// `-1.0` towards its start. How far a line or a page is depends on the text
/// style and the viewport, so only the modal can turn these into pixels.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
enum HelpScroll {
    #[default]
    None,
    Lines(f32),
    Page(f32),
    Top,
    Bottom,
}

/// The "What's New" changelog viewport: whether it is showing, the focus to
/// return on close, and the state shared with the viewport callback.
#[derive(Default)]
struct WhatsNew {
    /// Whether the "What's New" changelog window is open.
    open: bool,
    /// Widget id that opened the What's New viewport — focus is restored to
    /// this widget when the viewport closes.
    opener: Option<egui::Id>,
    /// Set by the viewport callback when the user closes the changelog window.
    closed: Arc<AtomicBool>,
    /// Shared commonmark cache for the changelog viewport.
    cache: Arc<Mutex<egui_commonmark::CommonMarkCache>>,
}

/// Last-applied window chrome, kept so the per-frame paths can skip work that
/// egui and the windowing system charge for on every call.
#[derive(Default)]
struct AppliedChrome {
    /// Last applied theme (to avoid re-setting every frame).
    theme: Option<ThemeMode>,
    /// Last applied UI chrome colors, to avoid per-frame Visuals mutation.
    ui_colors: Option<UiColorKey>,
    /// Last minimum window size pushed to the windowing system, and the
    /// pixels per point it was sent at, so the viewport command is only
    /// re-sent when either changes.
    min_size: Option<(egui::Vec2, f32)>,
    /// Window size and grow target of the last request sent while the window
    /// was below its minimum.
    grow_request: Option<(egui::Vec2, egui::Vec2)>,
    /// Density and the zoom (in percent) its controls were sized at.
    density: Option<(crate::settings::Density, u32)>,
    /// How the system was last told to float the window.
    floats_as: Option<[i32; 2]>,
}

/// Settings' memory of the focus, for [`App::toggle_settings`].
#[derive(Default)]
struct SettingsFocus {
    /// What had the focus when Settings opened, the gear when clicked.
    opener: Option<egui::Id>,
    /// The gear's id, as last drawn: where the focus goes when the opener
    /// is gone.
    gear: Option<egui::Id>,
    /// Frames left to look for the focus a closed panel dropped.
    frames_to_check: u8,
    /// The focus was on something in the panel as it was last drawn.
    in_panel: bool,
    /// What had the focus as the last frame ended.
    last: Option<egui::Id>,
}

pub struct App {
    pub(super) settings: Settings,
    /// The language the window speaks. An `Arc` so a deferred viewport
    /// (What's New) can carry it to its own thread.
    pub(crate) l10n: std::sync::Arc<dmm_shared::l10n::Localizer>,
    /// The languages on offer and what follows the one spoken.
    speech: language::Speech,
    pub(super) settings_open: bool,
    bar: top_bar::Bar,
    /// Where the focus goes back to when Settings closes by its key.
    settings_focus: SettingsFocus,
    /// Reads of the user's themes folder, started when Settings opens.
    theme_scan: appearance::ThemeScan,
    /// A settings write waiting for a control to stop moving (colour edits).
    settings_save: DeferredSave,

    connection: Connection,
    pub(crate) last_measurement: Option<Measurement>,
    /// Parts of the reading on screen that came in frames of their own; see
    /// `held_reading`.
    held: held_reading::HeldReading,
    /// Which of several sub-values are folded, and the list to choose them.
    pins: pins::Pins,
    /// Software transform applied to every incoming reading. Session-only:
    /// see [`transform_ui`] for why it is never written to settings.
    transform: Transform,
    /// Draft text for the **Scale** row, separate from `transform` so a
    /// half-typed number never reaches the reading.
    transform_editor: TransformEditor,
    /// The alarm judging every reading against the **Alarm** row's limits,
    /// while any are set. Session-only, as the transform is.
    alarm: Option<dmm_lib::alarm::Alarm>,
    /// What the alarm was bound to before a new source restarted it, until
    /// its first reading binds it again.
    alarm_bound_before: Option<dmm_lib::alarm::Binding>,
    /// Draft text for the **Alarm** row.
    alarm_editor: alarm::AlarmEditor,

    graph: Graph,
    /// The session statistics, the sample buffer and its export layouts:
    /// what [`capture::Capture::ingest`] fills beside the graph.
    capture: Capture,
    /// Markers the user placed on readings, kept while the graph or the
    /// sample buffer holds their reading.
    markers: crate::markers::Markers,
    /// The `--replay` recording or the imported file the session holds
    /// instead of a meter's readings.
    source: import::SessionSource,
    marker_list: recording_log::MarkerList,
    /// Time base the session's readings are stamped with — real unless a
    /// `--mock-clock-*` flag was given. Cloned into the acquisition thread so
    /// the mock's waveform, the pacing loop and anything here that measures
    /// session age (the recording duration) agree. UI cadence — toasts,
    /// repaint, control-channel waits — stays on real time.
    clock: dmm_lib::Clock,

    /// What `settings.shared.device_family` names, read through
    /// [`Self::selection`].
    selection: std::cell::RefCell<SelectedDevice>,
    recording_panel: RecordingPanel,
    first_frame: bool,
    /// A `ui` pass ran since the last `logic` call; see [`Self::logic_pass`].
    ui_ran: bool,
    /// A text field had the focus as the last frame ended: egui takes the
    /// focus from it at an Esc before the app sees the key.
    typing_last_frame: bool,
    /// Android's Back is down ([`settings_focus::back_as_escape`]).
    back_down: bool,
    /// Android's Back was pressed ahead of this frame ([`App::handle_escape`]).
    back_pressed: bool,
    /// The window is a native Wayland surface, where the compositor owns
    /// stacking: xdg-shell has no keep-above request, so winit drops
    /// `WindowLevel` commands and "Always on top" cannot work.
    on_wayland: bool,
    applied: AppliedChrome,
    /// The status toasts on screen. Raising one is `Toasts::push`, which
    /// keeps the stack in bounds: no site checks what is already up.
    toasts: Toasts,
    /// The report the library keeps of data a meter sent that no parser
    /// knows was asked for: once per process, as the library keeps one.
    told_unrecognised: bool,
    /// The Save as theme row under Customize colors.
    theme_save: controls::theme_save::ThemeSave,
    /// The export waiting on its save dialog or its write, if any.
    export: Option<PendingExport>,
    big_meter: big_meter::BigMeter,
    /// What the window's height keeps from the columns with the settings
    /// closed, which the forms of their panels are picked from.
    columns_under_window: Option<f32>,
    /// The size the reading's value was last drawn at in a column, which it
    /// keeps when the link is lost.
    reading_size_drawn: f32,
    /// Transient big meter mode (not persisted to settings).
    big_meter_mode: BigMeterMode,
    /// The window floats over other applications ([`floating`]).
    floating: bool,
    /// The mode it floats in with room for sub-values
    /// (`floats_tall_in_this_mode`).
    floats_tall_in: Option<std::borrow::Cow<'static, str>>,
    /// The radius of the screen's rounded corners in pixels, when the window
    /// fills such a screen; 0 otherwise. See [`App::safe_insets`].
    screen_corner_px: f32,
    /// The margins last given to egui ([`App::safe_insets`]), to log a
    /// change of them once.
    safe_area: Option<egui::SafeAreaInsets>,
    /// How tall the window's content was last frame, in points: a frame
    /// that finds it changed (a soft keyboard came up or went) brings the
    /// focused field back into view.
    content_height: f32,
    /// Frames left in which to do so: the panels take a few to settle at
    /// the new height, and the field's place is last frame's.
    resettle_frames: u8,
    /// When the content last changed height, in input seconds: the panels
    /// keep bringing the focused field back for [`RESETTLE_SECS`] after,
    /// while some of it is still out of view.
    resized_at: Option<f64>,
    /// The focused text field and what it last told the system's keyboard
    /// ([`App::keep_the_keyboard_as_it_is`]).
    last_ime: Option<(egui::Id, egui::output::IMEOutput)>,
    shortcut_help: ShortcutHelp,
    /// The key bindings in force: the defaults with `settings.keybindings`
    /// over them, kept in step by `sync_keymap`.
    keymap: shortcuts::Keymap,
    /// The keymap's global keys as the system holds them, kept in step by
    /// `sync_keymap` too.
    global_keys: shortcuts::global_keys::GlobalKeys,
    /// The keyboard layout in use, for the keymap's labels: `sync_keymap`
    /// reads it again when the system says another is in use.
    key_layout: Box<dyn shortcuts::key_layout::KeyLayout>,
    /// The frame `sync_keymap` last ran in, and whether the editor waited
    /// for a key then: the frame's later calls have nothing new to do
    /// unless the settings or that wait changed.
    keymap_synced: Option<(u64, bool)>,
    whats_new: WhatsNew,
    /// Whether a newer release is out; off unless [`App::new`] turns it on.
    update_check: update_check::UpdateCheck,
    /// The scan behind the Bluetooth device list in Settings.
    bluetooth: bluetooth_device::BluetoothPicker,
}

impl App {
    /// `settings` are loaded by `main`, which sizes the window from them
    /// before this runs, and so is `l10n`, the language they choose, which
    /// `main` prints `--help` in.
    pub(crate) fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        cli: crate::CliOverrides,
        l10n: Arc<dmm_shared::l10n::Localizer>,
    ) -> Self {
        install_styles(&cc.egui_ctx, crate::settings::Density::Compact, 1.0);
        cc.egui_ctx.set_fonts(font_definitions());
        // Asked once, here: the display handle says which backend the window
        // actually got, where `WAYLAND_DISPLAY` only says which one is on
        // offer.
        let display = cc.display_handle().ok().map(|handle| handle.as_raw());
        let on_wayland = matches!(display, Some(RawDisplayHandle::Wayland(_)));
        let update_notice = cli.update_notice.clone();
        let mut app = Self::from_cli(settings, cli);
        app.on_wayland = on_wayland;
        app.global_keys = shortcuts::global_keys::GlobalKeys::for_window();
        app.key_layout = shortcuts::key_layout::of_this_system(display);
        // Here and not in `from_settings`, so tests speak English whatever
        // the desktop does, and install no system fonts.
        app.start_speaking(&cc.egui_ctx, l10n);
        // Here and not in `from_settings`, so a test build can never reach
        // the network or the cache file.
        app.update_check = update_check::UpdateCheck::new(update_notice);
        app
    }

    /// The session `settings` and the flags that override them describe.
    /// Separate from [`App::new`] so tests can build one without an eframe
    /// context.
    ///
    /// Every overridden field is recorded in `settings.overrides`, which is
    /// what [`Settings::save`] puts back before writing: a flag changes this
    /// session, never the file.
    fn from_cli(mut settings: Settings, cli: crate::CliOverrides) -> Self {
        // An id in the file no entry answers to is detected over, which the
        // first Connect explains; not when `--device` or a replay names the
        // meter. An import's session reaches the saved device at its first
        // Connect, which says so then.
        if cli.device.is_none() {
            settings.unknown_saved_device =
                dmm_shared::session::resolve_device(None, Some(&settings.shared))
                    .ok()
                    .and_then(|pick| pick.unknown_saved);
        }
        if let Some(device) = cli.device {
            settings.overrides.device_family = Some(settings.shared.device_family.clone());
            settings.shared.device_family = device;
        }
        if let Some(mock_mode) = cli.mock_mode {
            settings.overrides.mock_mode = Some(settings.shared.mock_mode.clone());
            // The label, not what was typed: the Settings row matches on
            // labels, so an alias (`--mock-mode temp_dual`) would leave the
            // row showing no selection at all.
            settings.shared.mock_mode = mock_mode.label().to_string();
        }
        if let Some(theme) = cli.theme {
            settings.overrides.theme = Some((settings.theme, settings.named_theme.clone()));
            match theme {
                ThemeChoice::Mode(mode) => {
                    settings.theme = mode;
                    // A named theme wins over the mode, so asking for a mode
                    // has to set it aside for the session.
                    settings.named_theme = None;
                }
                ThemeChoice::Named(name) => settings.named_theme = Some(name),
            }
        }
        // Only the off switch is a flag: there is nothing to force on, the
        // setting already is.
        if cli.no_bluetooth {
            settings.overrides.bluetooth = Some(settings.shared.bluetooth);
            settings.shared.bluetooth = false;
        }
        settings.overrides.adapter = cli.adapter;
        let mut app = Self::from_settings(settings, cli.clock);
        app.source.replay = cli.replay;
        app.source.cli_import = cli.import;
        app.screen_corner_px = cli.screen_corner_px;
        app.bluetooth.scenario = cli.bluetooth_scenario;
        app
    }

    /// The margins, in points, that keep the window's content where it can
    /// be seen and touched; `None` for a window that is all the
    /// application's, as on a desktop.
    ///
    /// Out of the screen's rounded corners: the same on every side, so it
    /// holds whichever way the screen is turned. A corner of radius r hides
    /// nothing further than r·(1 − 1/√2) in from both of its edges. And
    /// inside `content`, the part of a `window` (both in pixels, from the
    /// window's corner) that the system's bars and the soft keyboard leave
    /// free: each side takes the larger of the two.
    fn safe_insets(
        &self,
        pixels_per_point: f32,
        window: egui::Vec2,
        content: Option<egui::Rect>,
    ) -> Option<egui::SafeAreaInsets> {
        if self.floating {
            // The system's bars and the screen's corners are not its own.
            return Some(egui::SafeAreaInsets(floating::MARGIN.into()));
        }
        if pixels_per_point <= 0.0 || (content.is_none() && self.screen_corner_px <= 0.0) {
            return None;
        }
        let corner = self.screen_corner_px.max(0.0) * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, window);
        // Until the system has laid the window out the rectangle is empty,
        // and one that reaches outside the window is not this window's.
        let content = content
            .filter(|c| c.is_positive() && whole.expand(0.5).contains_rect(*c))
            .unwrap_or(whole);
        let side = |bar: f32| bar.max(corner) / pixels_per_point;
        Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left: side(content.left()),
            right: side(window.x - content.right()),
            top: side(content.top()),
            bottom: side(window.y - content.bottom()),
        }))
    }

    /// The app state for `settings` on `clock`, before any frame. Separate
    /// from [`App::new`] so tests can build one without an eframe context.
    fn from_settings(settings: Settings, clock: dmm_lib::Clock) -> Self {
        let mut graph = Graph::new();
        // One setting bounds both stores of the sample stream.
        graph.set_max_points(settings.max_samples);
        graph.histogram_sizes = (settings.histogram_width, settings.histogram_height);
        let capture = Capture::new(settings.max_samples);
        let selection = SelectedDevice::for_family(&settings.shared.device_family);
        let settings_save = DeferredSave::new(&settings);
        // For the machine this was built for, until a frame's context says
        // which it runs on (`sync_keymap`).
        let keymap = shortcuts::Keymap::new(
            &settings.keybindings,
            egui::os::OperatingSystem::default().is_mac(),
        );
        Self {
            settings,
            l10n: crate::l10n::english(),
            speech: language::Speech::default(),
            settings_open: false,
            bar: top_bar::Bar::default(),
            settings_focus: SettingsFocus::default(),
            theme_scan: appearance::ThemeScan::default(),
            settings_save,
            connection: Connection::default(),
            last_measurement: None,
            held: held_reading::HeldReading::default(),
            pins: pins::Pins::default(),
            transform: Transform::default(),
            transform_editor: TransformEditor::default(),
            alarm: None,
            alarm_bound_before: None,
            alarm_editor: alarm::AlarmEditor::default(),
            graph,
            capture,
            markers: crate::markers::Markers::default(),
            source: import::SessionSource::default(),
            marker_list: recording_log::MarkerList::default(),
            clock,
            selection: std::cell::RefCell::new(selection),
            recording_panel: RecordingPanel::default(),
            first_frame: true,
            ui_ran: false,
            typing_last_frame: false,
            back_down: false,
            back_pressed: false,
            // Only `App::new` has a window to ask; tests build without one.
            on_wayland: false,
            applied: AppliedChrome::default(),
            toasts: Toasts::default(),
            told_unrecognised: false,
            theme_save: Default::default(),
            export: None,
            big_meter: big_meter::BigMeter::default(),
            columns_under_window: None,
            reading_size_drawn: crate::display::BASE_READING_FONT_SIZE,
            big_meter_mode: BigMeterMode::Off,
            floating: false,
            floats_tall_in: None,
            screen_corner_px: 0.0,
            safe_area: None,
            content_height: 0.0,
            resettle_frames: 0,
            resized_at: None,
            last_ime: None,
            shortcut_help: ShortcutHelp::default(),
            keymap,
            global_keys: shortcuts::global_keys::GlobalKeys::default(),
            key_layout: Box::new(shortcuts::key_layout::Unknown),
            keymap_synced: None,
            whats_new: WhatsNew::default(),
            update_check: update_check::UpdateCheck::default(),
            bluetooth: bluetooth_device::BluetoothPicker::default(),
        }
    }

    /// Set the pause state and tell the acquisition thread about it.
    ///
    /// Pause halts acquisition — the meter stops being polled entirely. The
    /// live-view toggle is the separate scroll-lock that freezes the view
    /// while data keeps arriving.
    pub(super) fn set_paused(&mut self, paused: bool) {
        self.connection.paused = paused;
        if paused {
            // Acquisition stops, so the samples that would have covered this
            // stretch never exist — a data gap the graph should show even if
            // the pause is shorter than its elapsed-time threshold.
            self.mark_data_loss();
            self.held.clear_values();
        }
        if let Some(worker) = &self.connection.worker {
            worker.control(ThreadControl::SetPaused(paused));
        }
    }

    /// Whether the session draws the meter's buttons and dropdowns. A recording
    /// refuses every press, so it draws none, unless a contributor asked to see
    /// them (`--replay-draws-keys`), when a press is refused all the same.
    pub(super) fn draws_meter_controls(&self) -> bool {
        self.source.replay.as_ref().is_none_or(|r| r.draws_keys)
    }

    /// The readouts' lists: what the meter offers, shown as plain labels where
    /// the session draws no controls, and unless the link is up (Connected)
    /// to take a pick: one made while reconnecting would reach whatever
    /// answers next, with its dial wherever it is by then.
    pub(crate) fn readouts(&self) -> display::ReadoutChoices<'_> {
        display::ReadoutChoices {
            plain: self.floating
                || !self.draws_meter_controls()
                || self.connection.state != ConnectionState::Connected,
            ..self.connection.readouts()
        }
    }

    pub(super) fn send_command(&self, cmd: &'static str) {
        if let Some(worker) = &self.connection.worker {
            worker.command(RemoteCommand::Named(cmd));
        }
    }

    /// Act on a readout dropdown's pick: a switch, or a key press. Either
    /// one's refusal comes back as a toast; the stream shows the outcome.
    pub(crate) fn apply_pick(&mut self, ctx: &egui::Context, pick: display::ReadoutPick) {
        match pick {
            display::ReadoutPick::Unfold(show) => self.unfold(show),
            display::ReadoutPick::ChoosePins => self.toggle_pin_list(ctx),
            display::ReadoutPick::Select(setting, id) => self.select(setting, id),
            display::ReadoutPick::Press(command) => self.send_command(command),
        }
    }

    /// Draw with the layout the window's width takes. At the top of the
    /// frame: the keys and the readings handled before the window is drawn
    /// ask which panels are shown.
    pub(super) fn pick_layout(&mut self, ctx: &egui::Context) {
        self.settings
            .layouts
            .use_for_width(ctx.content_rect().width());
    }

    /// Whether the window shows the meter alone, sized to fill it: the big
    /// meter, or the graph and recording both hidden in Settings.
    pub(super) fn meter_only(&self) -> bool {
        self.big_meter_shown() != BigMeterMode::Off
            || self.settings.layouts.current().is_big_meter()
    }

    /// Where a Scale or Alarm chip greyed out in a meter-only view can be
    /// set up: the layout with a row for its fields.
    pub(super) fn chip_setup_hint(&self, ctx: &egui::Context) -> String {
        if self.settings.layouts.current().is_big_meter() {
            dmm_shared::tr!(self.l10n, "alarm-scale-setup-in-settings").into_owned()
        } else {
            let keys = self
                .keymap
                .keys(shortcuts::Shortcut::CycleBigMeter, ctx, &self.l10n);
            dmm_shared::tr_keys!(self.l10n, "alarm-scale-setup-in-normal-layout", keys = keys)
                .into_owned()
        }
    }

    /// Ask the meter to switch `setting` to one of the values
    /// `connection.choices` listed. A refusal comes back as a toast.
    pub(super) fn select(&mut self, setting: Setting, id: u16) {
        if let Some(worker) = &self.connection.worker {
            worker.command(RemoteCommand::Select(setting, id));
        }
        // Only the mode pin: `settings.shared.mock_mode` names a scenario, and a
        // range pick leaves the mock in the scenario it is already pinned to.
        if setting == Setting::Mode {
            self.repin_mock(id);
        }
    }

    /// Status text while the acquisition thread is retrying.
    ///
    /// One copy: the disabled connect button and the status indicator both
    /// show this, and they were two independent formattings of the same
    /// user-facing string.
    fn reconnecting_label(&self) -> String {
        let l10n = &self.l10n;
        match self.connection.reconnect_attempt {
            0 => dmm_shared::tr!(l10n, "top-bar-reconnecting"),
            attempt => dmm_shared::tr!(l10n, "top-bar-reconnecting-attempt", attempt = attempt),
        }
        .into_owned()
    }

    /// The hover on the disabled button while reconnecting: what the last
    /// attempt found, in this frame's language.
    fn reconnecting_hover(&self) -> String {
        let l10n = &self.l10n;
        if self.connection.waiting_for_own_cable {
            return l10n.help().sentences(
                &l10n.help().waiting_for_own_cable(),
                &dmm_shared::tr!(l10n, "top-bar-own-cable-action"),
            );
        }
        match &self.connection.reconnect_last_error {
            Some(err) => dmm_shared::tr!(
                l10n,
                "top-bar-reconnecting-hover-error",
                error = l10n.error(err)
            ),
            None => dmm_shared::tr!(l10n, "top-bar-reconnecting-hover"),
        }
        .into_owned()
    }

    /// Whether `notice` is the waiting one for a meter that was reading and
    /// has missed a single read.
    ///
    /// The meter alone draws its notice under the buttons, and the big meter
    /// its title under the reading, which has the height that is left: a
    /// notice that comes or goes resizes it. A read timeout is a couple of
    /// seconds, and a slow range or a mode change can take that long: drawn
    /// from the first, the notice would shrink the reading and everything
    /// under it, and the next reading grow them back. It is not drawn until a
    /// second read is missed, which keeps the reading still and the statistics
    /// in the window. A meter that has yet to answer has no reading to keep
    /// still, and is waited for from the first; so is one whose reading was
    /// cleared off the screen, where the placeholder would say "No reading"
    /// of a meter that is being waited for.
    fn is_one_missed_read(&self, notice: &connection_issue::ConnectionNotice) -> bool {
        notice.kind == connection_issue::NoticeKind::Waiting
            && self.connection.has_read
            && self.last_measurement.is_some()
            && self.connection.waiting_timeouts < 2
    }

    /// The first frame's one-off work: the window's always-on-top and
    /// maximized state, the import `--import` named or the auto-connect,
    /// What's New after an upgrade, and the toast for a settings file that
    /// could not be loaded.
    fn on_first_frame(&mut self, ctx: &egui::Context) {
        self.global_keys.start(ctx, self.on_wayland);
        if self.settings.always_on_top && !self.on_wayland {
            self.apply_always_on_top(ctx);
        }
        // `main` builds the window without its title bar and maximized.
        // Maximize again all the same: eframe creates the window hidden,
        // and X11 window managers ignore a maximize request made before
        // the window is shown.
        if self.settings.window_maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if let Some(path) = self.source.cli_import.take() {
            // The file is the session: no meter is opened beside it.
            self.import_file(ctx, path);
        } else if self.settings.auto_connect {
            self.connect(ctx);
        }
        // Show "What's New" on first launch after a release upgrade.
        // Dev builds (-dev suffix) never auto-open to avoid annoyance.
        let current_version = env!("CARGO_PKG_VERSION");
        if !current_version.contains("-dev")
            && self.settings.last_seen_version.as_deref() != Some(current_version)
            && crate::changelog::has_version_section(current_version)
        {
            self.open_whats_new();
        }
        // Last, so it is the newest card, over what the lines above raised.
        self.settings_load_toast();
    }

    /// Tell the user, at the first Connect, that the settings file names a
    /// device no entry answers to, so the meter is detected instead:
    /// detection then saves the meter it finds over that id, and says so.
    /// Not once another device has been picked.
    pub(super) fn saved_device_toast(&mut self) {
        let Some(device) = self.settings.unknown_saved_device.take() else {
            return;
        };
        if self.settings.shared.device_family != device {
            return;
        }
        log::warn!("the settings file names device {device:?}, which no entry answers to");
        let message = self.l10n.help().saved_device_unknown(&device).into_owned();
        self.toasts.push(Toast::caution(message));
    }

    /// Tell the user, once, that their settings file could not be loaded and
    /// the defaults are in use — the log alone would go unseen until the
    /// first save had written over it.
    fn settings_load_toast(&mut self) {
        let Some(problem) = self.settings.load_problem.take() else {
            return;
        };
        let message = match problem.kept {
            Some(copy) => {
                let path = copy.display().to_string();
                dmm_shared::tr!(self.l10n, "settings-load-failed-kept", path = path)
            }
            None => {
                let path = problem.path.display().to_string();
                dmm_shared::tr!(self.l10n, "settings-load-failed", path = path)
            }
        };
        self.toasts.push(Toast::error(message));
    }

    /// Draw the window under the overlays: the top bar, unless the big meter
    /// is `Minimal`, then the one layout this frame shows — the meter alone,
    /// the reading panel beside the graph column in a wide window, or a
    /// single column in a narrow one. The window's minimum size follows what
    /// was drawn.
    ///
    /// Returns where the toast hangs from.
    fn show_window(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> f32 {
        // Only the user changes these, or the window as it starts or stops
        // floating: the words of another language, the unit of another scale
        // or an update notice switched off do not come back by themselves.
        let room_is_for = (
            self.l10n.language().id,
            self.applied.density,
            self.transform.clone(),
            self.alarm.is_some(),
            self.settings.spec_fields,
            self.settings.check_for_updates,
        );
        crate::layout::room_is_for(ctx, room_is_for);
        let minimal = self.big_meter_shown() == BigMeterMode::Minimal;
        // Where the toast hangs from: under the bar (and under the settings
        // rows it opens), at the window's top edge when there is no bar.
        let mut toast_top = ctx.content_rect().top();
        // The top bar and the wide layout's reading panel sit on the
        // palette's Frame surface, around the graph column.
        let frame_fill = self.settings.theme_colors(ui.visuals().dark_mode).frame();
        if !minimal {
            let top = egui::Panel::top("top_bar")
                .frame(frame_panel(ui.style(), frame_fill))
                .show(ui, |ui| {
                    on_frame(ui, frame_fill);
                    self.show_top_bar(ui);
                    self.show_settings_panel(ui);
                });
            toast_top = top.response.rect.bottom();
            if self.bar.grew_to(top.response.rect.height()) {
                // egui cuts a panel off at the height it had in the last
                // frame, which leaves the new row unpainted.
                ctx.request_discard("the top bar grew");
            }
        }
        let bar_h = toast_top - ctx.content_rect().top();

        // Again here, for a caller that draws the window without the frame
        // around it.
        self.pick_layout(ctx);
        // After the bar: its settings rows are where the panels are hidden.
        let content = if minimal {
            WindowContent::ReadingOnly
        } else if self.meter_only() {
            WindowContent::Meter
        } else {
            WindowContent::Panels
        };
        match content {
            WindowContent::ReadingOnly | WindowContent::Meter => {
                self.show_meter_only(ui, ctx, minimal);
            }
            WindowContent::Panels => self.show_layout(ui, frame_fill),
        }
        self.update_min_window_size(ctx, content, bar_h);
        // After the reading, whose pin opens it.
        self.show_pin_list(ctx);
        toast_top
    }

    /// Draw what goes over the window: the toast, which hangs from
    /// `toast_top`, and whatever dialog is open. In a floating window they
    /// would cover the reading and take no answer: they wait.
    fn show_over_window(&mut self, ui: &egui::Ui, toast_top: f32) {
        if self.floating {
            return;
        }
        let ctx = ui.ctx();
        self.show_toast(ctx, toast_top);
        self.show_shortcut_help(ui);
        self.show_discard_confirmation(ctx);
        self.show_whats_new(ctx);
    }

    /// Draw the layout in use: its columns that show a panel, left to
    /// right. The one holding the graph, or the recording where no graph is
    /// shown, takes the width the others leave; a column with nothing
    /// shown takes none.
    fn show_layout(&mut self, ui: &mut egui::Ui, frame_fill: egui::Color32) {
        let layout = self.settings.layouts.current().clone();
        let columns: Vec<(usize, Vec<Panel>)> = (0..layout.columns())
            .map(|c| {
                let shown = layout.column(c).filter(|p| p.shown).map(|p| p.panel);
                (c, shown.collect())
            })
            // One that draws: the specifications alone, with nothing to
            // say of the mode, are no column.
            .filter(|(_, panels): &(usize, Vec<Panel>)| panels.iter().any(|p| self.draws(*p)))
            .collect();
        let holds = |panel| {
            columns
                .iter()
                .position(|(_, panels)| panels.contains(&panel))
        };
        let Some(flexible) = holds(Panel::Graph).or_else(|| holds(Panel::Recording)) else {
            return;
        };
        let mut wishes: Vec<f32> = columns
            .iter()
            .map(|(c, _)| layout.column_widths[*c])
            .collect();
        let kept = wishes.clone();
        let ids: Vec<usize> = columns.iter().map(|(c, _)| *c).collect();
        self.show_columns(ui, frame_fill, columns, flexible, &mut wishes);
        if wishes != kept {
            let widths = &mut self.settings.layouts.current_mut().column_widths;
            for (c, wish) in ids.into_iter().zip(wishes) {
                widths[c] = wish;
            }
        }
    }

    /// Keep the window's minimum size, and its size, fitting what this frame
    /// shows.
    fn update_min_window_size(
        &mut self,
        ctx: &egui::Context,
        window_content: WindowContent,
        bar_h: f32,
    ) {
        let bar_min_w = self.bar.min_width();

        let bar = egui::vec2(bar_min_w, bar_h);
        let margin = ctx.global_style().spacing.window_margin.sum();
        let min_size =
            window_size::min_window_size(window_content, self.big_meter.least, bar, margin);
        // Only when it changes. Its inputs — the top bar's widths, the least
        // place of the big meter, its mode — are stable across the vast majority of
        // frames, and a viewport command sent every repaint is the same class
        // of mistake .claude/rules/gui.md calls out for set_visuals() and
        // set_zoom_factor().
        if let Some(min) = window_size::min_size_request(
            min_size,
            ctx.pixels_per_point(),
            &mut self.applied.min_size,
        ) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min));
        }
        // If the window is smaller than the new minimum (e.g. after exiting
        // minimal mode), grow it to fit. Once per change: a tiling window
        // manager may refuse, and every viewport command asks for another
        // frame, so an unguarded request redraws at the refresh rate.
        if let Some(grown) = window_size::grow_request(
            ctx.content_rect().size(),
            min_size,
            &mut self.applied.grow_request,
        ) {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(grown));
        }
    }
}

impl App {
    /// What `App::logic` does. eframe calls `logic` before every `ui`, and
    /// alone while the window is minimized or covered, when it skips `ui`.
    /// Two `logic` calls in a row mean no frame is drawing, so this one takes
    /// the readings in: the channel stays short and the recording bounded.
    /// After a `ui` pass it leaves them to the next frame's, which drains
    /// after the shortcuts so `N` marks the reading on screen.
    ///
    /// An export goes on in every pass: a global key opens its save dialog
    /// with the window hidden, and a window can be minimized while the dialog
    /// is up. The dialog's answer asks for one repaint, so the pass that
    /// follows it may be the only one.
    fn logic_pass(&mut self, ctx: &egui::Context) {
        if !std::mem::replace(&mut self.ui_ran, false) {
            self.drain_messages();
            self.trim_markers();
        }
        self.poll_export(ctx);
    }
}

impl App {
    /// Whether the panels should bring the focused field back into view this
    /// frame, the window's content having changed height under it: for a
    /// few frames, and while some of the field is still out of view, for
    /// up to [`RESETTLE_SECS`] or until the user presses or scrolls. The panels can take more than a few frames
    /// to settle — a recording panel keeping its log's rows grows the
    /// column over a frame or two after the keyboard comes up.
    pub(super) fn settle_after_resize(&mut self, ctx: &egui::Context) -> bool {
        let height = ctx.content_rect().height();
        let now = ctx.input(|i| i.time);
        if (height - self.content_height).abs() > 0.5 {
            self.resettle_frames = 4;
            self.resized_at = Some(now);
        }
        self.content_height = height;
        if ctx.input(|i| i.pointer.any_pressed() || i.is_scrolling()) {
            // The view is the user's from their first press or scroll: a
            // panel scrolling back to the focus would fight them.
            self.resized_at = None;
        }
        let recent = self
            .resized_at
            .is_some_and(|at| (0.0..RESETTLE_SECS).contains(&(now - at)));
        self.resettle_frames > 0 || recent && crate::a11y::focus_cut_off(ctx)
    }

    /// Write a change to the settings still waiting out its delay, ahead of
    /// a moment after which no frame may come.
    pub(super) fn save_settings_now(&mut self) {
        self.settings_save
            .check(&self.settings, std::time::Instant::now());
        if self.settings_save.take_pending() {
            self.settings.save();
        }
    }

    /// Keep telling the system what the focused text field last told it
    /// while that field is out of view.
    ///
    /// egui speaks for a text field only while it is drawn, and egui-winit
    /// reads its silence, then its return, as the keyboard no longer wanted,
    /// then wanted again. A field that a change of height pushed out of
    /// view and that is scrolling back would bring a soft keyboard the user
    /// has just put away straight back up, and take down one that has just
    /// come up. The field holds the keyboard for as long as it holds the
    /// focus, as a phone's own text fields do.
    fn keep_the_keyboard_as_it_is(&mut self, ctx: &egui::Context) {
        if self.resettle_frames > 0 {
            self.resettle_frames -= 1;
            ctx.request_repaint();
        }
        let focused = ctx.memory(|m| m.focused());
        match (ctx.output(|o| o.ime), self.last_ime) {
            (Some(ime), _) => {
                let ime = egui::output::IMEOutput {
                    should_interrupt_composition: false,
                    ..ime
                };
                self.last_ime = focused.map(|id| (id, ime));
            }
            (None, Some((id, ime))) if focused == Some(id) => {
                ctx.output_mut(|o| o.ime = Some(ime));
            }
            (None, _) => self.last_ime = None,
        }
    }
}

/// How long after the window's content changes height the panels keep
/// bringing a focused field that is still partly out of view back.
const RESETTLE_SECS: f64 = 1.0;

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.floating = self.settings.always_on_top && crate::is_floating();
        // Every frame: egui keeps the insets it was last given, the zoom
        // changes how many points a margin takes, and nothing says when
        // the soft keyboard comes or goes.
        let ppp = ctx.pixels_per_point();
        let window = raw_input.screen_rect.unwrap_or_else(|| ctx.viewport_rect());
        let content = crate::content_rect_px();
        if let Some(insets) = self.safe_insets(ppp, window.size() * ppp, content) {
            if self.safe_area.replace(insets) != Some(insets) {
                log::debug!(
                    "window {:?} px, content {content:?} px: insets {insets:?} pt",
                    window.size() * ppp
                );
            }
            raw_input.safe_area_insets = Some(insets);
        }
        if cfg!(target_os = "android") {
            self.back_pressed |=
                settings_focus::back_as_escape(&mut raw_input.events, &mut self.back_down);
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.hold_close(ctx);
        #[cfg(target_os = "android")]
        self.connect_to_offered_cable(ctx);
        // Ahead of the readings, as the window's keys are: a marker is put
        // on the reading on screen.
        self.handle_global_keys(ctx);
        self.logic_pass(ctx);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ui_ran = true;
        let ctx = root.ctx().clone();
        // egui's root ui spans the whole window, safe-area insets or not,
        // and the panels fill the ui they are shown in: with insets
        // (`raw_input_hook`) they go in a child laid over what is left.
        let content = ctx.content_rect();
        let settling = self.settle_after_resize(&ctx);
        // A phone's window changes height under the user only for the soft
        // keyboard or the system's bars; on a desktop the user is dragging
        // its edge, and a panel scrolling back to the focus would fight
        // them.
        let resettling = cfg!(target_os = "android") && settling;
        if resettling {
            // A frame each until the panels settle: nothing else may ask.
            ctx.request_repaint();
        }
        crate::a11y::window_height_changed(&ctx, resettling);
        let mut inset;
        let ui = if content == root.max_rect() {
            root
        } else {
            // The margin in the panels' own colour, not the window's.
            let fill = root.visuals().panel_fill;
            root.painter().rect_filled(root.max_rect(), 0.0, fill);
            inset = root.new_child(egui::UiBuilder::new().max_rect(content));
            &mut inset
        };
        // Deferred focus restoration after the shortcut help modal closes.
        // We only run this once `top_modal_layer` has actually cleared —
        // otherwise egui's `create_widget` would `surrender_focus` the
        // target widget while rendering the top bar, because it's below
        // the still-committed modal layer.
        if let Some(target) = self.shortcut_help.restore_focus
            && ctx.memory(|m| m.top_modal_layer()).is_none()
        {
            ctx.memory_mut(|m| m.request_focus(target));
            self.shortcut_help.restore_focus = None;
        }
        self.return_settings_focus(&ctx);
        self.tell_screen_reader_language(&ctx);
        self.poll_font_check();
        self.poll_theme_scan();
        self.poll_theme_save();
        self.apply_theme(&ctx);
        self.apply_color_overrides(&ctx);
        self.apply_zoom(&ctx);
        self.apply_density(&ctx);
        self.pick_layout(&ctx);
        self.handle_keys(&ctx);
        // Shortcuts first: `N` marks the reading the user saw, not one that
        // arrives with this frame.
        self.drain_messages();
        self.poll_import_dialog(&ctx);
        self.step_import(&ctx);
        self.trim_markers();
        // From a frame, not from `App::new`: the wgpu-to-glow fallback builds
        // the App twice, and only the one that draws should ask.
        self.update_check
            .poll(&ctx, self.settings.check_for_updates);

        // Auto-reconnect after device selection change
        // Not over an imported session: a device picked in Settings
        // applies at the next Connect, which asks about unsaved markers.
        if self.connection.needs_reconnect {
            self.connection.needs_reconnect = false;
            if !self.source.is_import() {
                self.reconnect_keeping_pause(&ctx);
            }
        }

        self.toasts.expire();

        if self.first_frame {
            self.first_frame = false;
            self.on_first_frame(&ctx);
        }

        let toast_top = self.show_window(ui, &ctx);

        self.show_over_window(ui, toast_top);

        // The recording's elapsed time is the only thing on screen that moves
        // with time alone. Readings, connection notices and export results
        // each ask for their frame; toasts schedule their own.
        if self.capture.recording.is_active() {
            ctx.request_repaint_after(RECORDING_LABEL_TICK);
        }
        self.track_layout(ui);
        self.sync_floating();
        // Last, so a change made this frame is seen this frame. A paused or
        // disconnected app draws nothing by itself, so a pending save asks
        // for the frame it is due in.
        self.keep_the_keyboard_as_it_is(&ctx);
        self.typing_last_frame = ctx.text_edit_focused();
        self.settings_focus.last = ctx.memory(|m| m.focused());
        let now = std::time::Instant::now();
        self.settings_save.check(&self.settings, now);
        match self.settings_save.poll(now) {
            SaveDue::Idle => {}
            SaveDue::Wait(delay) => ctx.request_repaint_after(delay),
            SaveDue::Now => self.settings.save(),
        }
    }

    /// Quitting inside a deferred save's delay still saves. Not `Drop`: tests
    /// build and drop `App`s, and must never write the real settings file.
    /// The save goes first, so a slow disconnect never loses it.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_settings_now();
        // `main` returns, and the process exits, as soon as this does.
        self.disconnect_and_wait();
    }
}

/// A context with the app's own styles, for headless tests: laid out on
/// egui's defaults instead, a test measures spacing and text sizes the
/// window never shows.
///
/// It writes shortcuts as Linux does, whatever the host: on a Mac, egui
/// asks the fonts whether they draw `⌘`, and outside a pass there are no
/// fonts yet. A test about macOS sets the OS itself and runs in a pass, as
/// `mac_rows_use_cmd` does.
#[cfg(test)]
pub(crate) fn styled_context() -> egui::Context {
    let ctx = egui::Context::default();
    ctx.set_os(egui::os::OperatingSystem::Nix);
    appearance::install_styles(&ctx, crate::settings::Density::Compact, 1.0);
    // A good part of a test's time went to the shapes of its letters, which
    // are as wide without. A test that looks at those turns it on again.
    ctx.all_styles_mut(|style| style.visuals.text_options.font_hinting = false);
    ctx
}

/// [`styled_context`] under Touch, at 100% zoom.
#[cfg(test)]
pub(crate) fn styled_context_touch() -> egui::Context {
    let ctx = styled_context();
    appearance::install_styles(&ctx, crate::settings::Density::Touch, 1.0);
    ctx
}

#[cfg(test)]
impl App {
    /// Whether the settings changed since the last check, as the end of a
    /// frame would find, and so a save is owed; taken.
    fn settings_save_owed(&mut self) -> bool {
        self.settings_save
            .check(&self.settings, std::time::Instant::now());
        self.settings_save.take_pending()
    }
}

#[cfg(test)]
mod tests;
