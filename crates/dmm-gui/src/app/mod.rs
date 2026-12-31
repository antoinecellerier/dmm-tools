//! The application: the [`App`] state every panel reads and writes, and the
//! per-frame `ui` that lays the panels out.
//!
//! The concerns live in submodules — [`appearance`] (fonts, theme, zoom),
//! [`connection`] and [`messages`] (the acquisition thread and its channel),
//! [`connection_issue`] (why there is nothing to read, as text),
//! [`capture`] (the reading pipeline and the stores it fills),
//! [`held_reading`], [`plot_input`], [`top_bar`], [`toast`], [`controls`],
//! [`layout`] (the panels and their columns), [`meter_fit`] (the big meter's sizing
//! arithmetic), [`stats_panel`], [`recording_panel`], [`marker_list`],
//! [`export`], [`import`], [`transform_ui`], [`shortcuts`] (the help and
//! its editor among them), [`update_check`] and [`whats_new`] — all of
//! which add methods to the one [`App`] declared here, so no panel owns
//! state of its own.

mod alarm;
mod appearance;
mod bluetooth_device;
mod capture;
mod connection;
mod connection_issue;
mod controls;
mod export;
mod held_reading;
mod import;
mod language;
mod layout;
mod marker_list;
mod messages;
mod meter_fit;
mod pins;
mod plot_input;
mod recording_panel;
mod shortcuts;
mod stats_panel;
mod system_fonts;
mod task;
#[cfg(test)]
pub(crate) mod test_support;
mod toast;
mod top_bar;
mod transform_ui;
pub(crate) mod update_check;
mod whats_new;

use crate::settings::Panel;
use dmm_lib::measurement::Measurement;
use dmm_lib::mock::MockMode;
use dmm_lib::protocol::{Choice, MeterKeys, Setting, registry};
use dmm_lib::transform::Transform;
use eframe::egui;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::a11y::ResponseA11yExt;
use crate::display;
use crate::graph::Graph;
use crate::settings::{DeferredSave, SaveDue, Settings, ThemeChoice, ThemeMode};
pub(crate) use appearance::Sizing;
use appearance::{UiColorKey, font_definitions, frame_panel, install_styles, on_frame};
use capture::Capture;
use connection::RemoteCommand;
use connection_issue::ConnectionIssue;
use export::PendingExport;
pub(crate) use layout::big_meter_toggle_width;
use meter_fit::{FitInputs, MeterFit, WindowContent};
use recording_panel::RecordingPanel;
use toast::{Toast, Toasts};
use transform_ui::TransformEditor;

/// How often a recording redraws for its elapsed-time label when nothing else
/// does (paused, or a silent meter). Real time, not the session clock: the
/// label rounds to whole seconds, and a quarter-second tick keeps it at most
/// that late whatever the clock's scale.
const RECORDING_LABEL_TICK: std::time::Duration = std::time::Duration::from_millis(250);

/// How far in from the panel's right and bottom edges the big meter's own
/// button stands.
const BIG_METER_BUTTON_INSET: f32 = 4.0;

use connection::{ConnectedMeter, DmmMessage, ThreadControl};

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

/// Connection state.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum ConnectionState {
    #[default]
    Disconnected,
    /// The acquisition thread is opening the meter: detecting it under
    /// Auto-detect, or connecting to the one picked. Not connected: nothing
    /// is identified yet, and a failure drops back to `Disconnected`.
    Connecting,
    Connected,
    Reconnecting,
}

impl ConnectionState {
    /// Whether a meter has answered on this connection: connected, or
    /// retrying a link that was up. Not while the first open runs.
    pub(super) fn is_linked(&self) -> bool {
        matches!(self, Self::Connected | Self::Reconnecting)
    }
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
    /// What last frame measured of the help, for this one to pick its
    /// columns from.
    layout: shortcuts::help::HelpLayout,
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
    /// What the editor last measured of itself at rest, for its columns.
    /// Kept between its shows, so that it opens in the layout it left.
    editor_layout: shortcuts::editor::EditorLayout,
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
}

/// The choice lists the readout dropdowns draw, one per setting the
/// acquisition thread lists. Adding a setting is a field and two match arms.
#[derive(Default)]
pub(super) struct SettingChoices {
    mode: Vec<Choice>,
    range: Vec<Choice>,
}

impl SettingChoices {
    /// Store the list the acquisition thread sent for `setting`. Settings the
    /// readout does not draw are dropped rather than kept unused.
    pub(super) fn set(&mut self, setting: Setting, choices: Vec<Choice>) {
        match setting {
            Setting::Mode => self.mode = choices,
            Setting::Range => self.range = choices,
            _ => {}
        }
    }

    /// Forget every list — the dial may be anywhere by the time the meter is
    /// back, so nothing here survives a connect or a disconnect.
    pub(super) fn clear(&mut self) {
        self.mode.clear();
        self.range.clear();
    }

    /// Whether the range readout is drawn as a dropdown, which is taller than
    /// the label it replaces and so changes the big meter's fitted font.
    pub(super) fn range_offered(&self) -> bool {
        display::mode_switch_offered(&self.range)
    }
}

/// The meter a saved `device_family` names, or `None` when it names none.
///
/// `None` covers both [`registry::AUTO_DEVICE_ID`] and a value no registry
/// entry answers to — a hand-edited settings file, or a model removed since
/// it was written. Both mean "we were not told which meter this is", and
/// detection is a better answer to that than quietly opening the meter whose
/// tables happen to be the library's fallback.
fn named_device(family: &str) -> Option<&'static registry::SelectableDevice> {
    // `auto` names no row, so Auto-detect resolves to none.
    registry::resolve_listing(family).map(|l| l.device)
}

/// The selected device as `device_family` names it, resolved once per value
/// of that field.
///
/// Keyed on the value itself, so any write to the field, wherever it
/// happens, is picked up by the next read: nothing has to remember to
/// refresh it, and it cannot go stale. A read costs comparing that short
/// string; the registry and the protocol factory run only when it changed.
#[derive(Default)]
struct SelectedDevice {
    family: String,
    listing: Option<registry::Listing>,
    /// Two render paths need it every frame, and building a protocol to read
    /// it allocates — the UT61E+ factory boxes a device table and reserves an
    /// rx buffer.
    profile: Option<dmm_lib::protocol::DeviceProfile>,
}

impl SelectedDevice {
    fn for_family(family: &str) -> Self {
        // `auto` names no row, so Auto-detect resolves to none.
        let listing = registry::resolve_listing(family);
        Self {
            family: family.to_string(),
            listing,
            profile: listing.map(|l| *(l.device.new_protocol)().profile()),
        }
    }
}

/// The live link to a meter: its state, what the connected protocol told us
/// about itself, and the channels and flags shared with the acquisition
/// thread.
#[derive(Default)]
pub(super) struct Connection {
    pub(super) state: ConnectionState,
    /// What the connected meter told us about itself. Kept through a lost
    /// link until the reconnect reports afresh; `None` once the user
    /// disconnects, so under Auto-detect the next connect asks the cable
    /// again.
    pub(super) meter: Option<ConnectedMeter>,
    /// Values the meter can be switched to for each setting the readout
    /// draws, as last listed by the acquisition thread.
    pub(super) choices: SettingChoices,
    /// Acquisition is halted: the thread stops reading the meter, though
    /// device commands still reach it ([`App::set_paused`]). Not the
    /// live-view scroll-lock.
    pub(super) paused: bool,
    pub(super) last_error: Option<ConnectionIssue>,
    /// Consecutive timeout count (0 = not waiting).
    pub(super) waiting_timeouts: u32,
    /// A reading came in since the link came up: frames that won't read
    /// are then a noisy moment, not a wrong meter picked.
    pub(super) has_read: bool,
    /// Reconnect attempt count (0 = not reconnecting). Populated from the
    /// background thread while the state is `Reconnecting`.
    pub(super) reconnect_attempt: u32,
    /// The last reconnect attempt's failure, if any, worded where it is
    /// shown.
    pub(super) reconnect_last_error: Option<dmm_lib::error::Error>,
    /// The last reconnect attempt found another cable, not this session's.
    pub(super) waiting_for_own_cable: bool,
    /// The acquisition thread's channels; `None` while none runs.
    worker: Option<Worker>,
    /// The message channel of the last thread stopped, which may still be
    /// finishing an open: the next thread waits for it to close before
    /// opening, and quitting waits for it too.
    stopping: Option<mpsc::Receiver<DmmMessage>>,
    /// [`ConnectedMeter::read_wait`] of the last thread stopped; `None` when
    /// it had identified no meter.
    stopping_read_wait: Option<Duration>,
    /// Reconnect on next frame (device selection changed while connected).
    pub(super) needs_reconnect: bool,
    /// The replay handed out its last frame; nothing more will come until
    /// the next connect.
    pub(super) ended: bool,
    /// The acquisition thread was told no meter, so every open, reconnects
    /// included, identifies whichever meter answers.
    pub(super) detecting: bool,
    /// What to tell the user about readings arriving two at a time, until
    /// dismissed or the link goes ([`App::show_late_readings`]).
    pub(super) late_readings: Option<dmm_lib::transport::LateReadings>,
    /// The experimental meter on this link whose capture is asked for, by
    /// the row it goes by, until dismissed or the link goes
    /// ([`App::show_capture_ask`]). Decided at the link's first reading.
    pub(super) capture_ask: Option<registry::Listing>,
}

/// The app's ends of a running acquisition thread's channels, set up
/// together on Connect and dropped together on Disconnect.
struct Worker {
    rx: mpsc::Receiver<DmmMessage>,
    ctrl_tx: mpsc::Sender<ThreadControl>,
    /// Stop request, readable without consuming a channel message so the
    /// acquisition thread's pacing sleep can bail out on it mid-tick.
    stop_flag: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<RemoteCommand>,
    /// Raised after every control message and command, so the thread's wait
    /// for the next reading ends and it acts on them at once. Send through
    /// [`Self::control`] and [`Self::command`], which raise it.
    wake: Arc<AtomicBool>,
    /// Raised by the thread when it asks for a frame to draw a reading, and
    /// cleared here before the readings are taken ([`Self::take_frame`]).
    frame_asked: Arc<AtomicBool>,
}

impl Worker {
    /// Raise the stop flag, then hang up: the thread may be mid-sleep, and the
    /// flag is what cuts that short; dropping the control sender ends any
    /// wait on the channel and the loop itself. The message receiver comes
    /// back, for a caller that waits for the thread to end.
    fn stop(self) -> mpsc::Receiver<DmmMessage> {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.rx
    }

    /// Hand the thread a control message, and wake it to apply it.
    fn control(&self, msg: ThreadControl) {
        let _ = self.ctrl_tx.send(msg);
        self.raise_wake();
    }

    /// Hand the thread a command for the meter, and wake it to send it.
    fn command(&self, cmd: RemoteCommand) {
        let _ = self.cmd_tx.send(cmd);
        self.raise_wake();
    }

    /// After the send, and `SeqCst`, as the thread's `swap` that clears it:
    /// the thread clears, then drains, so a message sent before this raise
    /// is either drained or still waking it.
    fn raise_wake(&self) {
        self.wake.store(true, Ordering::SeqCst);
    }

    /// Tell the thread this frame is taking the readings sent so far, so the
    /// next one asks for a frame of its own. Before the channel is read, and
    /// `SeqCst`, as the thread's `swap` after its send: a reading sent after
    /// this either is read by this frame or asks for the next.
    fn take_frame(&self) {
        self.frame_asked.store(false, Ordering::SeqCst);
    }

    /// A worker with no thread behind it, and where the commands handed to
    /// it for the meter come out.
    #[cfg(test)]
    fn taking_commands() -> (Self, mpsc::Receiver<RemoteCommand>) {
        let (cmd_tx, commands) = mpsc::channel();
        let worker = Self {
            cmd_tx,
            ..Self::reading(mpsc::channel().1)
        };
        (worker, commands)
    }

    /// A worker that only hands over messages: its control and command
    /// channels lead nowhere.
    #[cfg(test)]
    fn reading(rx: mpsc::Receiver<DmmMessage>) -> Self {
        Self {
            rx,
            ctrl_tx: mpsc::channel().0,
            stop_flag: Arc::default(),
            cmd_tx: mpsc::channel().0,
            wake: Arc::default(),
            frame_asked: Arc::default(),
        }
    }
}

impl Connection {
    /// Stop the acquisition thread and forget everything about the link.
    /// Nothing is connected, so nothing is identified: under Auto-detect the
    /// next connect asks the cable again. The waiting count goes too: only a
    /// reading or a link transition clears it otherwise, and there won't be
    /// one.
    /// Only the error that ended the link, a pending reconnect and the
    /// stopped thread's channel survive.
    fn hang_up(&mut self) {
        let (stopping, stopping_read_wait) = match self.worker.take() {
            Some(worker) => (
                Some(worker.stop()),
                // One still opening may be waiting for the thread before it.
                self.meter
                    .as_ref()
                    .map(|m| m.read_wait)
                    .or(self.stopping_read_wait),
            ),
            None => (self.stopping.take(), self.stopping_read_wait),
        };
        *self = Self {
            last_error: self.last_error.take(),
            needs_reconnect: self.needs_reconnect,
            stopping,
            stopping_read_wait,
            ..Self::default()
        };
    }

    /// The link went down and the acquisition thread is retrying it. What
    /// described that link goes with it: its waiting count, the notice it
    /// raised (a frame it couldn't read, a meter gone quiet) and its late
    /// readings notice. The choice lists stay, drawn as labels until the
    /// link is back ([`App::readouts`]), so the readout keeps its place.
    pub(super) fn link_lost(&mut self) {
        self.state = ConnectionState::Reconnecting;
        self.waiting_timeouts = 0;
        self.last_error = None;
        self.late_readings = None;
        self.capture_ask = None;
    }

    /// A link is up, first or again: nothing of the one before it stands.
    /// The dial may be anywhere, so the choices go until the thread lists
    /// them with its first reading; the link says again if its readings
    /// come in pairs; and the error and the reconnect progress are over.
    pub(super) fn link_up(&mut self) {
        self.state = ConnectionState::Connected;
        self.choices.clear();
        self.waiting_timeouts = 0;
        self.has_read = false;
        self.late_readings = None;
        self.capture_ask = None;
        self.last_error = None;
        self.reconnect_attempt = 0;
        self.reconnect_last_error = None;
        self.waiting_for_own_cable = false;
    }

    /// What the readout dropdowns offer: the listed choices, and the
    /// meter's function keys.
    pub(super) fn readouts(&self) -> display::ReadoutChoices<'_> {
        display::ReadoutChoices {
            mode: &self.choices.mode,
            range: &self.choices.range,
            keys: self.meter_keys().functions,
            plain: false,
        }
    }

    /// The registry entry actually connected — the one the user named, or
    /// the one detection settled on. `None` while nothing is connected.
    pub(super) fn detected(&self) -> Option<&'static registry::SelectableDevice> {
        self.meter.as_ref().and_then(|m| m.device)
    }

    /// The row the connected meter goes by ([`ConnectedMeter::listing`]).
    pub(super) fn listing(&self) -> Option<registry::Listing> {
        self.meter.as_ref().and_then(|m| m.listing)
    }

    /// How far the connected protocol is verified; `Verified` while nothing
    /// is connected, so no badge shows.
    pub(super) fn stability(&self) -> dmm_lib::protocol::Stability {
        self.meter
            .as_ref()
            .map_or(dmm_lib::protocol::Stability::Verified, |m| m.stability)
    }

    /// What the meter is answering over. `None` while disconnected, and for
    /// the mock.
    pub(super) fn link(&self) -> Option<dmm_lib::transport::Link> {
        self.meter.as_ref().and_then(|m| m.link)
    }

    /// Commands the connected protocol supports; none while disconnected.
    pub(super) fn supported_commands(&self) -> &[&'static str] {
        self.meter
            .as_ref()
            .map_or(&[], |m| m.supported_commands.as_slice())
    }

    /// The connected protocol's function and context keys; none while
    /// disconnected.
    pub(super) fn meter_keys(&self) -> MeterKeys {
        self.meter
            .as_ref()
            .map_or(MeterKeys::NONE, |m| m.meter_keys)
    }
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

    pub(super) connection: Connection,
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
    marker_list: marker_list::MarkerList,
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
    /// Android's Back is down ([`top_bar::back_as_escape`]).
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
    meter_fit: MeterFit,
    /// What each column of the layout measured of itself last frame.
    column_heights: [layout::ColumnHeights; crate::settings::layouts::MAX_COLUMNS],
    /// What the window's height keeps from the columns with the settings
    /// closed, which the forms of their panels are picked from.
    columns_under_window: Option<f32>,
    /// The forms of the column being drawn.
    forms: layout::Forms,
    /// The size the reading's value was last drawn at in a column, which
    /// the forms count the reading's height from.
    reading_size_drawn: f32,
    /// What the reading in a column and the statistics remember of their
    /// layouts.
    kept_reading: crate::layout::Kept,
    kept_stats: crate::layout::Kept,
    /// Each column's forms and the height it left its graph or recording,
    /// for the tests of the forms.
    #[cfg(test)]
    column_seen: [Option<(layout::Forms, f32, f32)>; crate::settings::layouts::MAX_COLUMNS],
    /// How wide the Statistics columns have been drawn since its figures
    /// started over.
    stats_widths: stats_panel::StatsWidths,
    /// Transient big meter mode (not persisted to settings).
    big_meter_mode: BigMeterMode,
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
            marker_list: marker_list::MarkerList::default(),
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
            meter_fit: MeterFit::new(),
            column_heights: Default::default(),
            columns_under_window: None,
            forms: layout::Forms::FULL,
            #[cfg(test)]
            column_seen: Default::default(),
            reading_size_drawn: crate::display::BASE_READING_FONT_SIZE,
            kept_reading: crate::layout::Kept::default(),
            kept_stats: crate::layout::Kept::default(),
            stats_widths: stats_panel::StatsWidths::default(),
            big_meter_mode: BigMeterMode::Off,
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

    /// The selected device's row and profile, resolved again only when
    /// `device_family` changed since the last read ([`SelectedDevice`]).
    fn selection(
        &self,
    ) -> (
        Option<registry::Listing>,
        Option<dmm_lib::protocol::DeviceProfile>,
    ) {
        let family = &self.settings.shared.device_family;
        let mut selection = self.selection.borrow_mut();
        if selection.family != *family {
            *selection = SelectedDevice::for_family(family);
        }
        (selection.listing, selection.profile)
    }

    /// Profile of the selected device. `None` under Auto-detect: no meter is
    /// named, so there is no profile to describe until one answers — what
    /// the connection then reports stands in ([`Connection::detected`]).
    fn selected_profile(&self) -> Option<dmm_lib::protocol::DeviceProfile> {
        self.selection().1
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
            plain: !self.draws_meter_controls()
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
        self.big_meter_mode != BigMeterMode::Off || self.settings.layouts.current().is_big_meter()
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

    /// Keep the Settings row's mock pin truthful after a dropdown pick.
    ///
    /// `settings.shared.mock_mode` is the scenario the mock is pinned to at connect;
    /// a pick moves the mock's live scenario without a reconnect, so a pinned
    /// mock is re-pinned to the scenario picked. No `needs_reconnect`: the mock has
    /// already switched, and a reconnect would restart it. An auto-cycling
    /// mock (empty pin) is left alone — it carries on cycling from the picked
    /// scenario, so the row stays right. The SELECT button has the same
    /// desync and is left alone: the GUI cannot learn which scenario the
    /// mock cycled to.
    fn repin_mock(&mut self, id: u16) {
        if self
            .selected_device()
            .is_none_or(|d| d.id != dmm_lib::mock::MOCK.id)
            || self.settings.shared.mock_mode.is_empty()
        {
            return;
        }
        let Some(mode) = MockMode::from_choice_id(id) else {
            return;
        };
        self.settings.shared.mock_mode = mode.label().to_string();
        // An explicit choice, as in the Settings row: it replaces a
        // `--mock-mode` override rather than being saved under it.
        self.settings.overrides.mock_mode = None;
    }

    /// The meter the user named, or `None` when the one on the cable is to be
    /// identified instead.
    fn selected_device(&self) -> Option<&'static registry::SelectableDevice> {
        self.selection().0.map(|l| l.device)
    }

    /// [`Self::selected_device`] by the name the user picked it by: the UNI-T
    /// UT217A, not the OWON CMS061 entry it opens.
    fn picked_listing(&self) -> Option<registry::Listing> {
        self.selection().0
    }

    /// The row the session calls its meter by, the counterpart of
    /// [`Self::active_device`]: the pick, else the connected meter's.
    fn active_listing(&self) -> Option<registry::Listing> {
        self.picked_listing().or(self.connection.listing())
    }

    /// The meter this session is actually talking about: the one the user
    /// named, else the one detection found. `None` until a meter answers
    /// under Auto-detect.
    fn active_device(&self) -> Option<&'static registry::SelectableDevice> {
        self.selected_device().or(self.connection.detected())
    }

    fn manual_url(&self) -> Option<&'static str> {
        self.active_device().and_then(|d| d.manual_url)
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
    /// The meter alone draws its notice under the buttons and fits the
    /// reading to what is left, so a notice that arrives re-opens the fit
    /// and one that goes re-opens it again; the big meter draws its title
    /// under the reading, which makes room for the line the first time. A
    /// read timeout is a couple of seconds, and a slow range or a mode
    /// change can take that long: fitted from the first, the notice shrank
    /// the reading and everything under it, and the next reading grew them
    /// back. It is neither drawn nor fitted until a second read is missed,
    /// which keeps the reading still and the statistics in the window. A meter that has yet to answer has no reading to keep
    /// still, and is waited for from the first; so is one whose reading was
    /// cleared off the screen, where the placeholder would say "No reading"
    /// of a meter that is being waited for.
    fn is_one_missed_read(&self, notice: &connection_issue::ConnectionNotice) -> bool {
        notice.kind == connection_issue::NoticeKind::Waiting
            && self.connection.has_read
            && self.last_measurement.is_some()
            && self.connection.waiting_timeouts < 2
    }

    /// The big meter: one reading scaled to fill the window, with the command
    /// buttons under it — and, when the mode is `Off` and it is only the
    /// hidden panels that left the reading alone, the connection help, specs
    /// and statistics too.
    fn show_meter_only(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, minimal: bool) {
        // Big meter mode: compute scale from window size, only recalculate
        // when the window is resized to avoid frame-to-frame oscillation.
        // Shrink panel margins at small window sizes so the reading fills
        // the space tighter.
        let margin_scale = meter_fit::margin_scale(ctx.content_rect().size());
        let default_margin = ctx.global_style().spacing.window_margin;
        let frame = egui::Frame::central_panel(ctx.global_style().as_ref())
            .inner_margin(default_margin * margin_scale);

        // One notice for the fit's key and for whichever place draws it,
        // so the fit cannot miss what reaches the screen. Built here, outside
        // the closure that borrows `self` mutably.
        let notice = self
            .connection_notice()
            .filter(|n| !self.is_one_missed_read(n));
        // Full and Minimal fill the window with the reading, leaving nowhere
        // to draw the connection help: the issue's title takes the reading's
        // place, or a line under a reading still on screen, and the steps
        // become its hover text. With the mode `Off` the whole help is drawn
        // under the buttons.
        let in_readout = notice
            .as_ref()
            .filter(|_| self.big_meter_mode != BigMeterMode::Off);
        // The sections and the prose under them as one string: the tooltip is
        // the only place a big-meter session can read them.
        let tooltip = in_readout.map(|n| n.help_text(&self.l10n));
        // The keys rendered by the context rather than spelled out: the
        // binding uses `Modifiers::COMMAND`, which is Cmd on macOS.
        let hint = in_readout.map(|_| {
            let keys = self
                .keymap
                .keys(shortcuts::Shortcut::CycleBigMeter, ctx, &self.l10n);
            dmm_shared::tr_keys!(self.l10n, "reading-big-meter-hint", keys = keys).into_owned()
        });

        // A notice's line under a reading still on screen.
        let line_drawn = in_readout.is_some() && self.last_measurement.is_some();

        // From the corner to where the sub-values stop for the button in it: a
        // little off the button, as text does not scale to the pixel.
        let button_reach = egui::Vec2::splat(BIG_METER_BUTTON_INSET + 2.0);

        let main = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let size = ctx.content_rect();
            let mut fit_inputs = FitInputs {
                width: size.width() as u32,
                height: size.height() as u32,
                meter: self.capture.meter_id,
                mode_raw: self.last_measurement.as_ref().map_or(0, |m| m.mode_raw),
                mode: self
                    .last_measurement
                    .as_ref()
                    .map(|m| m.mode.clone())
                    .unwrap_or_default(),
                range_label: self
                    .last_measurement
                    .as_ref()
                    .map(|m| m.range_label.clone())
                    .unwrap_or_default(),
                aux_values: self
                    .last_measurement
                    .as_ref()
                    .map_or(0, |m| m.aux_values.len().min(2)),
                badges: self
                    .last_measurement
                    .as_ref()
                    .map(display::shown_badges)
                    .unwrap_or_default(),
                mode_offered: self.connection.readouts().mode_offered(),
                range_offered: self.connection.choices.range_offered(),
                show_stats: self.settings.shows(Panel::Statistics),
                show_specs: self.settings.shows(Panel::Specifications),
                spec_fields: self.settings.spec_fields,
                big_meter_mode: self.big_meter_mode,
                transform_is_identity: self.transform.is_identity(),
                alarm_set: self.alarm.is_some(),
                notice_kind: notice.as_ref().filter(|_| !line_drawn).map(|n| n.kind),
                notice_line: line_drawn,
                late_readings_note: self.late_readings_note_shown(),
                capture_ask_note: self.capture_ask_shown(),
                bluetooth_offer: self.bluetooth_offer_shape(),
                unsupported: notice
                    .as_ref()
                    .and_then(|n| n.unsupported.as_ref())
                    .map_or(0, |found| found.instruments.len()),
                screen_only_note: self.screen_only_note_shown(),
                language: self.l10n.language().id,
                stats_widths: self.stats_widths.fit_key(),
                control_height: (Sizing::of(ctx).control * 100.0) as u32,
            };
            self.meter_fit.keep_line_room(&mut fit_inputs, line_drawn);
            let needs_recalc = self.meter_fit.needs_recalc(&fit_inputs);

            let panel_rect = ui.max_rect();
            let toggle = layout::big_meter_toggle_size(ui, self.big_meter_mode);
            let toggle_shown = panel_rect.width() > 100.0 && panel_rect.height() > 80.0;
            let mut add_content = |ui: &mut egui::Ui| {
                ui.vertical(|ui| {
                    // In minimal mode there's nothing below the reading but
                    // a notice's line, so without room held for one pass 0
                    // to let the reading fill all available space.
                    let content_h = if minimal && !fit_inputs.notice_line {
                        0.0
                    } else {
                        self.meter_fit.content_height
                    };
                    let tc = self.settings.theme_colors(ui.visuals().dark_mode);
                    let no_reading = match (in_readout, hint.as_deref(), tooltip.as_deref()) {
                        (Some(n), Some(hint), Some(tooltip)) => display::NoReadingText::Notice {
                            title: &n.title,
                            hint,
                            tooltip,
                            color: tc.status_warning(),
                        },
                        _ => display::NoReadingText::Plain,
                    };
                    self.weigh_big_meter(ui, ui.available_size());
                    let aux = self.aux_shown();
                    let cx = display::ReadingCtx {
                        l10n: &self.l10n,
                        tc: &tc,
                        state: self.reading_state(),
                        choices: self.readouts(),
                        meter: self.capture.meter_id,
                        aux: &aux,
                    };
                    let drawn = display::show_reading_large(
                        ui,
                        &cx,
                        self.last_measurement.as_ref(),
                        display::ReadingFit {
                            base_content_height: content_h,
                            ratios: &self.meter_fit.reading_ratios,
                            guessed: self.meter_fit.guessed(),
                            button: toggle + button_reach,
                            button_shown: toggle_shown,
                        },
                        no_reading,
                    );
                    let (scale, below) = (drawn.scale, drawn.below);
                    let measured_ratios = drawn.ratios;
                    if let Some(pick) = drawn.picked {
                        self.apply_pick(ui.ctx(), pick);
                    }
                    self.meter_fit.least = drawn.least;
                    let after_reading = ui.cursor().top();
                    // Under the reading and measured with what is below it,
                    // so the fit makes room for the line as for the buttons.
                    if line_drawn {
                        no_reading.show_under_reading(ui, below);
                    }

                    if !minimal {
                        // The big-meter toggle sits in the panel corner
                        // here, not on the row: nothing to keep clear of.
                        // No Scale or Alarm row: a row of fields drawn at the
                        // big meter's size takes room the fit gave the
                        // reading. Their chips switch them on and off.
                        self.show_remote_controls(ui, below, false);
                    }

                    if self.big_meter_mode == BigMeterMode::Off {
                        // Only here: in Full and Minimal the notice is
                        // already in or under the readout, and the help
                        // drawn under a window-filling reading would land
                        // off-screen.
                        if let Some(notice) = &notice {
                            self.show_notice_help(ui, notice);
                        }
                        self.show_bluetooth_offers(ui);
                        self.show_screen_only_note(ui);
                        self.show_late_readings(ui);
                        self.show_capture_ask(ui);
                        self.show_specs_under_big_meter(ui, below);

                        if self.settings.shows(Panel::Statistics) {
                            ui.add_space(12.0 * below);
                            ui.separator();
                            self.show_stats_section(ui, stats_panel::StatsPlace::Column, below);
                        }
                    }

                    // Re-measure until the fit settles, a pass a frame, each
                    // drawn with what the one before measured. Each asks for
                    // the next frame: a paused meter sends no readings to
                    // draw one, and a fit left halfway can clip the buttons.
                    // A settled fit is only ever raised, to a frame that
                    // drew more than it was sized for (`MeterFit::grow`), and
                    // only by a frame at the size of the one before it.
                    if scale > 0.0 {
                        let below_reading = (ui.cursor().top() - after_reading) / below;
                        let as_before = self.meter_fit.drawn_as_before(scale);
                        let redraw = if needs_recalc {
                            self.meter_fit
                                .record_pass(&fit_inputs, below_reading, measured_ratios)
                        } else if as_before {
                            self.meter_fit.grow(below_reading, &measured_ratios)
                        } else {
                            // Not a frame to measure: the next one is.
                            true
                        };
                        if redraw {
                            ui.ctx().request_repaint();
                        }
                    }
                });
            };
            if minimal {
                add_content(ui);
            } else {
                ui.centered_and_justified(add_content);
            }
            // Overlay toggle button in the bottom-right, outside the
            // measured content so it doesn't affect scaling convergence.
            let button = toggle_shown.then(|| {
                egui::Rect::from_min_size(
                    panel_rect.max - egui::Vec2::splat(BIG_METER_BUTTON_INSET + 28.0),
                    egui::vec2(28.0, 28.0),
                )
            });
            if minimal {
                let tc = self.settings.theme_colors(ui.visuals().dark_mode);
                let warnings = self.folded_warnings();
                display::show_corner_warnings(ui, &self.l10n, &tc, &warnings, button);
            }
            if let Some(button) = button {
                self.show_big_meter_toggle_at(ui, button);
            }
        });
        main.response.a11y_role(egui::accesskit::Role::Main);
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
    /// single column in a narrow one. The window's minimum size follows the
    /// choice before the layout is drawn.
    ///
    /// Returns where the toast hangs from, and the panels' page scrollers
    /// (`None` with the meter alone).
    fn show_window(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
    ) -> (f32, Option<layout::Columns>) {
        let minimal = self.big_meter_mode == BigMeterMode::Minimal;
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
        self.update_min_window_size(ctx, content, bar_h);

        let columns = match content {
            WindowContent::ReadingOnly | WindowContent::Meter => {
                self.show_meter_only(ui, ctx, minimal);
                None
            }
            WindowContent::Panels => self.show_layout(ui, frame_fill),
        };
        // After the reading, whose pin opens it.
        self.show_pin_list(ctx);
        (toast_top, columns)
    }

    /// Draw the layout in use: its columns that show a panel, left to
    /// right. The one holding the graph, or the recording where no graph is
    /// shown, takes the width the others leave; a column with nothing
    /// shown takes none.
    fn show_layout(
        &mut self,
        ui: &mut egui::Ui,
        frame_fill: egui::Color32,
    ) -> Option<layout::Columns> {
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
        let flexible = holds(Panel::Graph).or_else(|| holds(Panel::Recording))?;
        let reading = holds(Panel::Reading)?;
        let mut wishes: Vec<f32> = columns
            .iter()
            .map(|(c, _)| layout.column_widths[*c])
            .collect();
        let kept = wishes.clone();
        let scrollers = self.show_columns(ui, frame_fill, &columns, flexible, &mut wishes);
        if wishes != kept {
            let widths = &mut self.settings.layouts.current_mut().column_widths;
            for ((c, _), wish) in columns.iter().zip(wishes) {
                widths[*c] = wish;
            }
        }
        let (mut in_reading, mut in_flexible, mut rest) = (None, None, Vec::new());
        for (i, scroller) in scrollers.into_iter().enumerate() {
            if i == reading {
                in_reading = Some(scroller);
            } else if i == flexible {
                in_flexible = Some(scroller);
            } else {
                rest.push(scroller);
            }
        }
        Some(layout::Columns {
            reading: in_reading?,
            graph: in_flexible,
            rest,
        })
    }

    /// Keep the window's minimum size, and its size, fitting what this frame
    /// shows.
    fn update_min_window_size(
        &mut self,
        ctx: &egui::Context,
        window_content: WindowContent,
        bar_h: f32,
    ) {
        // Reading dimensions come from cached ratios × minimum big meter
        // font size; the top bar says its own minimum.
        let bar_min_w = self.bar.min_width();

        let bar = egui::vec2(bar_min_w, bar_h);
        let margin = ctx.global_style().spacing.window_margin.sum();
        let min_size = self.meter_fit.min_window_size(window_content, bar, margin);
        // Only when it changes. Its inputs — cached top-bar widths, meter
        // ratios, big-meter mode — are stable across the vast majority of
        // frames, and a viewport command sent every repaint is the same class
        // of mistake .claude/rules/gui.md calls out for set_visuals() and
        // set_zoom_factor().
        if let Some(min) = meter_fit::min_size_request(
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
        if let Some(grown) = meter_fit::grow_request(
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

    /// On Android, connect when the user has answered the system's offer
    /// of a USB cable while no session runs. They plugged it in, which is
    /// asking for its meter: allowed, the cable opens, and turned down, the
    /// failed open says the cable waits to be allowed. Not over an imported
    /// session, which Connect asks about.
    #[cfg(target_os = "android")]
    fn connect_to_offered_cable(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::{AtomicBool, Ordering};
        /// Whether a session ran since the offer was last looked at.
        static SESSION_SINCE: AtomicBool = AtomicBool::new(false);

        // Taken only while there is a use for the answer (the watcher that
        // hears of an offer wakes the window for it, `watch_the_activity`).
        // An open in progress leaves it for the frame after
        // it has ended: failed, which it may well have for want of this
        // cable, the cable is the next thing to try.
        match self.connection.state {
            ConnectionState::Disconnected => {}
            ConnectionState::Connecting => return,
            ConnectionState::Connected | ConnectionState::Reconnecting => {
                SESSION_SINCE.store(true, Ordering::Relaxed);
                return;
            }
        }
        let offered = crate::take_cable_offer();
        // An offer answered during a session is not one to act on when
        // that session ends: the user has just disconnected.
        let stale = SESSION_SINCE.swap(false, Ordering::Relaxed);
        if offered && !stale && !self.source.is_import() {
            self.connect(ctx);
        }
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
                top_bar::back_as_escape(&mut raw_input.events, &mut self.back_down);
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

        let (toast_top, _) = self.show_window(ui, &ctx);

        self.show_toast(&ctx, toast_top);
        self.show_shortcut_help(&ctx);
        self.show_discard_confirmation(&ctx);
        self.show_whats_new(&ctx);

        // The recording's elapsed time is the only thing on screen that moves
        // with time alone. Readings, connection notices and export results
        // each ask for their frame; toasts schedule their own.
        if self.capture.recording.is_active() {
            ctx.request_repaint_after(RECORDING_LABEL_TICK);
        }
        self.track_layout(ui);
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
mod tests {
    use super::*;
    use crate::app::test_support::{a11y, click_frames, headless_frame, node_rect, to_rect};
    use egui::accesskit::{Node, NodeId};

    /// A corner hides nothing further in than r·(1 − 1/√2) from both edges,
    /// and the margin is in points, so a denser screen takes fewer.
    #[test]
    fn a_rounded_screen_insets_every_side_alike() {
        let mut app = App::from_cli(
            Settings::default(),
            crate::CliOverrides {
                screen_corner_px: 100.0,
                ..crate::CliOverrides::none()
            },
        );
        let window = egui::vec2(1080.0, 2400.0);
        let egui::SafeAreaInsets(margin) = app
            .safe_insets(2.0, window, None)
            .expect("a rounded screen");
        for side in [margin.left, margin.right, margin.top, margin.bottom] {
            assert!((side - 14.645).abs() < 0.01, "{side}");
        }
        app.screen_corner_px = 0.0;
        assert_eq!(app.safe_insets(2.0, window, None), None);
    }

    /// The window keeps clear of what the system draws over it: a status
    /// bar above, a soft keyboard below. A side the system leaves alone
    /// still clears the screen's corner, and a rectangle from before the
    /// window was laid out, or not this window's, is no rectangle.
    #[test]
    fn the_window_stays_inside_what_the_system_leaves_it() {
        let mut app = App::from_cli(Settings::default(), crate::CliOverrides::none());
        let window = egui::vec2(1080.0, 2400.0);
        let px = |l: f32, t: f32, r: f32, b: f32| {
            Some(egui::Rect::from_min_max(egui::pos2(l, t), egui::pos2(r, b)))
        };
        let insets = |app: &App, content| {
            let egui::SafeAreaInsets(m) = app.safe_insets(2.0, window, content).expect("insets");
            [m.left, m.top, m.right, m.bottom]
        };
        // A 60 px status bar and a 900 px keyboard.
        let keyboard = px(0.0, 60.0, 1080.0, 1500.0);
        assert_eq!(insets(&app, keyboard), [0.0, 30.0, 0.0, 450.0]);
        // The whole window: zero insets, sent all the same, as egui keeps
        // the last ones it was given.
        assert_eq!(insets(&app, px(0.0, 0.0, 1080.0, 2400.0)), [0.0; 4]);
        assert_eq!(insets(&app, px(0.0, 0.0, 0.0, 0.0)), [0.0; 4]);
        assert_eq!(insets(&app, px(0.0, 0.0, 2400.0, 1080.0)), [0.0; 4]);

        app.screen_corner_px = 100.0;
        let [left, top, right, bottom] = insets(&app, keyboard);
        assert!((left - 14.645).abs() < 0.01 && (right - 14.645).abs() < 0.01);
        assert_eq!([top, bottom], [30.0, 450.0]);
    }

    fn app(device: &str, mock_mode: &str) -> App {
        let mut settings = Settings::default();
        settings.shared.device_family = device.to_string();
        settings.shared.mock_mode = mock_mode.to_string();
        // As after `--mock-mode`: the pin on screen is an override.
        settings.overrides.mock_mode = Some(String::new());
        App::from_settings(settings, dmm_lib::Clock::real())
    }

    /// A settings file that could not be loaded raises one error toast,
    /// naming the copy kept when there is one, else the file.
    #[test]
    fn a_settings_load_problem_is_toasted_once() {
        let file = std::path::PathBuf::from("/config/settings.json");
        let copy = std::path::PathBuf::from("/config/settings.json.bad");
        for (kept, expected) in [
            (
                Some(copy),
                "Your settings file could not be read, so the defaults are in use. \
                 A copy of it is kept as /config/settings.json.bad.",
            ),
            (
                None,
                "Your settings file /config/settings.json could not be read, \
                 so the defaults are in use.",
            ),
        ] {
            let settings = Settings {
                load_problem: Some(crate::settings::LoadProblem {
                    path: file.clone(),
                    kept,
                }),
                ..Settings::default()
            };
            let mut app = App::from_settings(settings, dmm_lib::Clock::real());
            app.settings_load_toast();
            let toast = app.toasts.take_latest().expect("no toast");
            assert!(toast.is_error());
            assert_eq!(toast.message, expected);
            app.settings_load_toast();
            assert!(app.toasts.is_empty(), "raised twice");
        }
    }

    /// A saved device no entry answers to raises one caution, naming it,
    /// and a run that names its own meter raises none.
    #[test]
    fn an_unknown_saved_device_is_said_once() {
        let unknown = crate::CliOverrides::none;
        let mut settings = Settings::default();
        settings.shared.device_family = "nope".to_string();
        let mut app = App::from_cli(settings.clone(), unknown());
        app.saved_device_toast();
        let toast = app.toasts.take_latest().expect("no toast");
        assert!(toast.is_caution());
        assert!(
            toast.message.contains("names the device \"nope\"")
                && toast.message.ends_with("so the meter is detected instead."),
            "{}",
            toast.message
        );
        app.saved_device_toast();
        assert!(app.toasts.is_empty(), "raised twice");

        // `--device` or a replay names the meter.
        for device in ["mock", "ut61eplus"] {
            let named = crate::CliOverrides {
                device: Some(device.to_string()),
                ..crate::CliOverrides::none()
            };
            let mut app = App::from_cli(settings.clone(), named);
            app.saved_device_toast();
            assert!(app.toasts.is_empty(), "{device}");
        }

        // A failure on screen stays, with the caution over it.
        let mut settings = Settings::default();
        settings.shared.device_family = "nope".to_string();
        let mut app = App::from_cli(settings, unknown());
        app.toasts
            .push(Toast::error("The meter stopped answering."));
        app.saved_device_toast();
        assert!(app.toasts.take_latest().is_some_and(|t| t.is_caution()));
        assert!(app.toasts.take_latest().is_some_and(|t| t.is_error()));

        // Another device picked before the first Connect: nothing to say.
        let mut settings = Settings::default();
        settings.shared.device_family = "nope".to_string();
        let mut app = App::from_cli(settings, unknown());
        app.settings.shared.device_family = "ut61eplus".to_string();
        app.saved_device_toast();
        assert!(app.toasts.is_empty());
    }

    /// The most strings the main scenes may draw without going through the
    /// localizer. Comes down as each panel's text moves into `i18n/`, and
    /// ends at what is meant to stay as it is: brand and model names, key
    /// names, theme names, the version, numbers formatted in Rust (`500K`),
    /// the commands and links a notice quotes, a spec text's English on the
    /// hover of its translation, and egui's own colour picker (Hue, R, G, B,
    /// U8). Two above the Linux count: macOS draws a Minimise row in the
    /// shortcut help.
    const UNTRANSLATED_CEILING: usize = 49;

    /// Every distinct text the whole app draws or names to a screen reader
    /// in `scene`, under the pseudo-locale, that has a word outside the
    /// brackets the pseudo-locale puts around each message.
    ///
    /// Numbers and unit symbols are never translated — a reading's "22V"
    /// range, its "V", a "0.5 s" tick — and the library's labels made of
    /// nothing else come back from the localizer as they are, unbracketed
    /// ([`dmm_shared::l10n::is_units_only`]); text whose words outside the
    /// brackets are all unit symbols is not counted ([`units_only`]).
    ///
    /// Blind spot: English passed into a message as a variable sits inside
    /// its brackets, so a caller that hands a message an English word, or
    /// a whole English sentence, is not counted. Only reading the call
    /// sites finds those.
    fn untranslated_texts(scene: impl Fn(&mut App)) -> std::collections::BTreeSet<String> {
        untranslated_after_clicks(scene, &[], &[])
    }

    /// Where a scene clicks once its first frames have settled, and with
    /// which button, found in the frame before: `None` fails the test.
    type Click = dyn Fn(&App, &egui::FullOutput) -> Option<(egui::Pos2, egui::PointerButton)>;

    /// [`untranslated_texts`] once `clicks` have been made, in order, on a
    /// frame that shows each message of `shows`: what the clicks opened.
    fn untranslated_after_clicks(
        scene: impl Fn(&mut App),
        clicks: &[&Click],
        shows: &[&str],
    ) -> std::collections::BTreeSet<String> {
        let mut settings = Settings {
            auto_connect: false,
            // On a release version, What's New would open over the scene
            // and take its clicks.
            last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            ..Settings::default()
        };
        settings.shared.device_family = "ut61eplus".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let options = dmm_shared::l10n::Options {
            pseudo: true,
            ..Default::default()
        };
        app.l10n = std::sync::Arc::new(dmm_shared::l10n::Localizer::new(
            &dmm_shared::l10n::EN_US,
            &crate::l10n::resources(),
            &options,
        ));
        scene(&mut app);
        let mut texts = drawn_texts(&frame_after_clicks(&mut app, clicks));
        for id in shows {
            let shown = app.l10n.message(id, &[]);
            assert!(
                texts.iter().any(|t| t.contains(&*shown)),
                "no {shown:?} drawn: {texts:#?}"
            );
        }
        texts.retain(|t| {
            let mut depth = 0usize;
            let outside: String = t
                .chars()
                .filter(|&c| match c {
                    '[' => {
                        depth += 1;
                        false
                    }
                    ']' => {
                        depth = depth.saturating_sub(1);
                        false
                    }
                    _ => depth == 0,
                })
                .collect();
            outside.chars().any(|c| c.is_ascii_alphabetic()) && !units_only(&outside)
        });
        texts
    }

    /// Whether `text` is nothing but numbers and units, as
    /// [`dmm_shared::l10n::is_units_only`] reads it, except for a lone
    /// letter: an SI prefix or a one-letter unit (M, k, F, S) alone is more
    /// likely a key's name than a unit, so it counts only right after a
    /// number or the `---` of a missing one ("5 V", "2 M", "--- V"), after
    /// the `·` of a compound unit (an integral's "V·s"), or as the whole
    /// text when it is a unit (a reading's "V").
    fn units_only(text: &str) -> bool {
        const PREFIXES: [&str; 8] = ["p", "n", "\u{b5}", "u", "m", "k", "M", "G"];
        let mut words = Vec::new();
        let (mut before, mut start) = (None, None);
        for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
            if c.is_alphabetic() || c == '\u{b0}' {
                start.get_or_insert((i, before));
                continue;
            }
            if let Some((from, before)) = start.take() {
                words.push((&text[from..i], before));
            }
            if !c.is_whitespace() {
                before = Some(c);
            }
        }
        let lone = |word: &str, before: Option<char>| {
            word.chars().count() == 1
                && !before.is_some_and(|c| c.is_ascii_digit() || c == '-' || c == '\u{b7}')
                && !(text.trim() == word && !PREFIXES.contains(&word))
        };
        dmm_shared::l10n::is_units_only(text) && !words.iter().any(|&(w, b)| lone(w, b))
    }

    #[test]
    fn a_lone_letter_is_a_unit_only_after_a_number() {
        for units in [
            "22V",
            "5 V",
            "0.5 s",
            "2 M",
            "100kHz",
            "\u{b0}C",
            "V",
            "--- V",
            "24.5 V\u{b7}s",
        ] {
            assert!(units_only(units), "{units}");
        }
        for words in ["M", "k", "F11", "Ctrl+F", "S / V"] {
            assert!(!units_only(words), "{words}");
        }
    }

    /// The fourth frame of `app` in a 1600×1000 window, AccessKit on: by
    /// then the layout has settled.
    fn last_frame(app: &mut App) -> egui::FullOutput {
        frame_after_clicks(app, &[])
    }

    /// [`last_frame`], then each of `clicks` — a press and a release on
    /// frames of their own — and the frames that settle after each.
    fn frame_after_clicks(app: &mut App, clicks: &[&Click]) -> egui::FullOutput {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            headless_frame(&ctx, Some(screen), None, events, |ui| {
                eframe::App::ui(app, ui, &mut frame)
            })
        };
        let mut out = run(app, vec![]);
        for _ in 0..3 {
            out = run(app, vec![]);
        }
        for (i, click) in clicks.iter().enumerate() {
            let (pos, button) = click(app, &out).unwrap_or_else(|| panic!("click {i}: no target"));
            let [moved, pressed, released] = click_frames(pos, button);
            run(app, moved);
            run(app, pressed);
            out = run(app, released);
            for _ in 0..4 {
                out = run(app, vec![]);
            }
        }
        out
    }

    /// The centre of the first AccessKit node whose label `label` accepts.
    fn node_centre(out: &egui::FullOutput, label: impl Fn(&str) -> bool) -> Option<egui::Pos2> {
        node_rect(&a11y(out).0, |n| n.label().is_some_and(&label)).map(|r| r.center())
    }

    /// Connected to the mock UT61E+, with a few seconds of its readings
    /// through the pipeline — the graph, the statistics, the
    /// Specifications panel — and a marker on the last.
    fn with_readings(app: &mut App) {
        app.connection.state = ConnectionState::Connected;
        app.connection.meter = Some(ConnectedMeter::test_fixture(Some("mock")));
        let mut dmm =
            dmm_lib::mock::open_mock_mode(dmm_lib::mock::MockMode::DcV).expect("the mock opens");
        let start = app.clock.now();
        for i in 0..50 {
            let mut m = dmm.request_measurement().expect("the mock reads");
            m.timestamp = start + std::time::Duration::from_millis(100 * i);
            let (m, _) = app
                .capture
                .ingest(m, &app.transform, &mut app.graph, &app.connection);
            app.last_measurement = Some(m);
        }
        app.add_marker(false);
        assert!(!app.markers.is_empty(), "the last reading took a marker");
    }

    /// Every distinct text a frame draws or names to a screen reader.
    fn drawn_texts(out: &egui::FullOutput) -> std::collections::BTreeSet<String> {
        let mut texts: std::collections::BTreeSet<String> =
            crate::app::test_support::drawn_texts(out)
                .into_iter()
                .map(|t| t.galley.text().to_string())
                .collect();
        for (_, node) in a11y(out).0 {
            texts.extend(node.label().map(str::to_string));
            texts.extend(node.value().map(str::to_string));
            texts.extend(node.description().map(str::to_string));
        }
        texts
    }

    /// Text that never went through the localizer shows unbracketed under
    /// the pseudo-locale; its count may only come down.
    #[test]
    fn untranslated_text_only_comes_down() {
        let mut found = untranslated_texts(|_| {});
        found.extend(untranslated_texts(|app| app.settings_open = true));
        found.extend(untranslated_texts(|app| app.shortcut_help.open = true));
        found.extend(untranslated_texts(|app| {
            app.last_measurement = Some(labelled_reading());
        }));
        found.extend(untranslated_after_clicks(
            |app| {
                app.connection.last_error = Some(ConnectionIssue::of(
                    dmm_lib::error::Error::NoTransportFound {
                        cables: Vec::new(),
                        bluetooth_searched: false,
                    },
                ));
            },
            &[],
            &["not-found-usb"],
        ));
        found.extend(untranslated_after_clicks(
            App::buffer_full_toast,
            &[],
            &["connection-dismiss.a11y"],
        ));
        found.extend(untranslated_after_clicks(
            with_readings,
            &[],
            &["stats-heading", "specs-heading"],
        ));
        // The plot's right-click menu, over the readings.
        let plot: &Click = &|app, out| {
            let title = dmm_shared::tr!(app.l10n, "graph-plot-a11y-title");
            let at = node_centre(out, |l| l.starts_with(&*title))?;
            Some((at, egui::PointerButton::Secondary))
        };
        found.extend(untranslated_after_clicks(
            with_readings,
            &[plot],
            &["graph-menu-mark"],
        ));
        // A colour's editor, open from the Settings panel's Customize
        // colours section.
        let customize: &Click = &|app, out| {
            let header = dmm_shared::tr!(app.l10n, "colors-customize");
            let at = node_centre(out, |l| l == header)?;
            Some((at, egui::PointerButton::Primary))
        };
        let swatch: &Click = &|app, out| {
            let label = crate::theme::PaletteField::Background.label(&app.l10n);
            let at = node_centre(out, |l| l == label)?;
            Some((at, egui::PointerButton::Primary))
        };
        found.extend(untranslated_after_clicks(
            |app| app.settings_open = true,
            &[customize, swatch],
            &["colors-hex"],
        ));
        assert!(
            found.len() <= UNTRANSLATED_CEILING,
            "{} untranslated strings, the ceiling is {UNTRANSLATED_CEILING}: {found:#?}",
            found.len()
        );
        assert!(
            found.len() + 20 > UNTRANSLATED_CEILING,
            "{} untranslated strings: lower UNTRANSLATED_CEILING to match",
            found.len()
        );
    }

    /// A reading with a library label in every place the display has one: a
    /// mode, a named main reading, sub-values with MIN/MAX timestamps, flags,
    /// and a range of digits and a unit only.
    fn labelled_reading() -> Measurement {
        use dmm_lib::flags::StatusFlags;
        use dmm_lib::measurement::{AuxValue, Elapsed, MainLabel, MeasuredValue};
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(1.234),
            "V",
            StatusFlags {
                hold: true,
                max: true,
                low_battery: true,
                ..StatusFlags::default()
            },
        );
        m.mode = "AC+DC V".into();
        m.range_label = "22V".into();
        m.main_label = Some(MainLabel::Dc);
        let aux = |label: &'static str, secs| AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(0.5),
            unit: "".into(),
            display_raw: Some("0.500".to_string()),
            elapsed_secs: secs,
        };
        m.aux_values = vec![aux("AC", None), aux("Max", Some(Elapsed::At(3)))];
        m
    }

    /// A language whose files translate a few of the library's labels, as
    /// a translator's `lib.ftl` and `lib-names.ftl` would.
    fn french() -> std::sync::Arc<dmm_shared::l10n::Localizer> {
        use dmm_shared::l10n::{Language, Localizer, Options, Resource};
        static FRENCH: Language = Language {
            id: "fr",
            native_name: "Français",
            reviewed: true,
        };
        let lib = Resource {
            locale: "fr",
            path: "lib.ftl",
            source: "mode-v-dc = V CC\nqualifier-mode-rel = { $mode } RÉL\n\
                     aux-max = Maxi\nkey-current = COURANT\n",
        };
        let names = Resource {
            locale: "fr",
            path: "lib-names.ftl",
            source: "flag-hold = MAINTIEN\nmain-label-dc = CC\n",
        };
        let resources = [crate::l10n::english_resources(), vec![lib, names]].concat();
        std::sync::Arc::new(Localizer::new(&FRENCH, &resources, &Options::default()))
    }

    /// The late-readings notice ends with where to report it on a link the
    /// tool has no fix for, and leaves that line out where it has one.
    #[test]
    fn the_late_readings_notice_asks_for_a_report_only_when_it_should() {
        let report_line = "Please report it through Help & Feedback in the top bar, \
                           naming the meter and the operating system.";
        for report in [true, false] {
            let mut app = App::from_settings(
                Settings {
                    auto_connect: false,
                    ..Settings::default()
                },
                dmm_lib::Clock::real(),
            );
            with_readings(&mut app);
            app.connection.late_readings = Some(dmm_lib::transport::LateReadings {
                adapter: false,
                report,
                ..dmm_lib::transport::LateReadings::plain()
            });
            let texts = drawn_texts(&last_frame(&mut app));
            assert!(
                texts
                    .iter()
                    .any(|t| t.starts_with("A reading sometimes arrives")),
                "no advice in {texts:#?}"
            );
            assert_eq!(texts.contains(report_line), report, "{texts:#?}");
        }
    }

    /// The capture ask is drawn under the reading in both themes, and with
    /// the panels hidden, where the reading is the whole window: what a
    /// capture is for, the command and the guide's link. Its close button
    /// ends it for that meter, in the settings the next session reads.
    #[test]
    fn the_capture_ask_is_drawn_until_dismissed() {
        let ut8803 = registry::find_device("ut8803").expect("a registry id");
        for (theme, panels) in [
            (ThemeMode::Dark, true),
            (ThemeMode::Light, true),
            (ThemeMode::Dark, false),
        ] {
            let mut settings = Settings {
                auto_connect: false,
                // On a release version, What's New would cover the ask.
                last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
                theme,
                ..Settings::default()
            };
            settings.set_shown(Panel::Graph, panels);
            settings.set_shown(Panel::Recording, panels);
            let mut app = App::from_settings(settings, dmm_lib::Clock::real());
            with_readings(&mut app);
            app.settings.capture_asks.insert(
                ut8803.id.to_string(),
                crate::settings::CaptureAsk {
                    first_used: jiff::Timestamp::UNIX_EPOCH,
                    dismissed: false,
                },
            );
            app.connection.meter = Some(ConnectedMeter {
                stability: dmm_lib::protocol::Stability::Experimental,
                ..ConnectedMeter::test_fixture(Some(ut8803.id))
            });
            app.connection.capture_ask = Some(ut8803.listing());

            let texts = drawn_texts(&last_frame(&mut app));
            let case = format!("{theme:?}, panels {panels}: {texts:#?}");
            assert!(texts.contains("Help verify this meter"), "{case}");
            assert!(
                texts.iter().any(|t| t.starts_with(
                    "UNI-T UT8803 support is experimental (unverified against real \
                     hardware). A guided capture from yours is the most valuable"
                )),
                "{case}"
            );
            assert!(texts.contains("dmm-cli --device ut8803 capture"), "{case}");
            assert!(texts.contains("How to capture \u{2197}"), "{case}");

            // A toast has a close button of the same name.
            app.toasts.clear();
            let close: &Click = &|_, out| {
                node_centre(out, |l| l == "Dismiss notification")
                    .map(|pos| (pos, egui::PointerButton::Primary))
            };
            let texts = drawn_texts(&frame_after_clicks(&mut app, &[close]));
            assert!(!texts.contains("Help verify this meter"), "{theme:?}");
            assert!(app.settings.capture_asks[ut8803.id].dismissed);
            assert!(app.connection.capture_ask.is_none());
        }
    }

    /// An overload in another decade ("OL MΩ" after kΩ readings) leaves the
    /// statistics in kΩ, and the panel says so: their caption is the unit
    /// they are held in, not the one the latest frame names.
    #[test]
    fn the_statistics_keep_their_unit_through_an_overload() {
        use dmm_lib::flags::StatusFlags;
        use dmm_lib::measurement::MeasuredValue;
        let mut app = App::from_settings(
            Settings {
                auto_connect: false,
                ..Settings::default()
            },
            dmm_lib::Clock::real(),
        );
        app.connection.state = ConnectionState::Connected;
        app.connection.meter = Some(ConnectedMeter::test_fixture(None));
        for (value, unit) in [
            (MeasuredValue::Normal(1.05), "k\u{3a9}"),
            (MeasuredValue::Overload, "M\u{3a9}"),
        ] {
            let mut m = Measurement::test_fixture(value, unit, StatusFlags::default());
            m.mode = "Ohm".into();
            app.deliver(connection::DmmMessage::Measurement(m));
        }
        let texts = drawn_texts(&last_frame(&mut app));
        assert!(
            texts.iter().any(|t| t.ends_with("1.0500 k\u{3a9}")),
            "no kΩ figure in {texts:#?}"
        );
        assert!(
            !texts.iter().any(|t| t.ends_with("1.0500 M\u{3a9}")),
            "a kΩ figure captioned MΩ in {texts:#?}"
        );
    }

    /// The library's labels are drawn in the app's language — a mode, one
    /// the library composed around a qualifier, a flag, the main reading's
    /// name, a sub-value, a key — while a trace hidden under its English
    /// label in the settings stays hidden, and stays saved as it was.
    #[test]
    fn library_labels_are_drawn_in_the_apps_language() {
        use dmm_lib::flags::StatusFlags;
        use dmm_lib::measurement::{AuxValue, MainLabel, MeasuredValue};
        use dmm_lib::protocol::{MeterKey, MeterKeys};
        const CURRENT: &[MeterKey] = &[MeterKey {
            command: "zero",
            label: "Current",
            in_words: true,
            hover: None,
            applies: |_| true,
        }];
        let mut settings = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        settings.hidden_series.insert("Max".to_string());
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.l10n = french();
        app.connection.state = ConnectionState::Connected;
        app.connection.meter = Some(ConnectedMeter {
            supported_commands: vec!["hold", "zero"],
            meter_keys: MeterKeys {
                context: CURRENT,
                ..MeterKeys::NONE
            },
            ..ConnectedMeter::test_fixture(None)
        });
        let mut m = Measurement::test_fixture(
            MeasuredValue::Normal(1.234),
            "V",
            StatusFlags {
                hold: true,
                ..StatusFlags::default()
            },
        );
        m.mode = "V DC REL".into();
        m.range_label = "6V".into();
        m.main_label = Some(MainLabel::Dc);
        m.aux_values = vec![AuxValue {
            label: "Max".into(),
            value: MeasuredValue::Normal(9.876),
            unit: "".into(),
            display_raw: Some(" 9.876".to_string()),
            elapsed_secs: None,
        }];
        app.deliver(connection::DmmMessage::Measurement(m));

        let out = last_frame(&mut app);
        let texts = drawn_texts(&out);
        for drawn in ["V CC RÉL", "MAINTIEN", "Maxi", "COURANT", "6V"] {
            assert!(texts.contains(drawn), "no {drawn:?} in {texts:#?}");
        }
        assert!(
            texts.iter().any(|t| t.starts_with("CC ")),
            "no main reading named CC in {texts:#?}"
        );
        // HOLD stays: the remote button is the app's own key symbol.
        for english in ["V DC REL", "Max", "Current", "DC"] {
            assert!(!texts.contains(english), "{english:?} drawn in {texts:#?}");
        }
        let chip = a11y(&out)
            .0
            .into_iter()
            .find(|(_, n)| n.label() == Some("Show Maxi trace"))
            .map(|(_, n)| n.toggled())
            .expect("a Show: chip for the sub-value");
        assert_eq!(chip, Some(egui::accesskit::Toggled::False));
        assert_eq!(
            app.settings.hidden_series,
            std::collections::BTreeSet::from(["Max".to_string()])
        );
    }

    fn choice_id_of(mode: MockMode) -> u16 {
        (0..u16::MAX)
            .find(|&id| MockMode::from_choice_id(id) == Some(mode))
            .expect("every mock mode has a choice id")
    }

    /// The Settings row pins the mock at connect; a dropdown pick moves the
    /// mock without a reconnect, so the pin has to follow it or the row lies.
    #[test]
    fn a_pick_re_pins_a_pinned_mock_without_reconnecting() {
        let mut app = app("mock", "temp2");
        app.repin_mock(choice_id_of(MockMode::TempDiff));
        assert_eq!(app.settings.shared.mock_mode, "temp-diff");
        assert_eq!(
            app.settings.overrides.mock_mode, None,
            "the pick replaces a --mock-mode override"
        );
        assert!(!app.connection.needs_reconnect);
    }

    /// A change made outside the Settings panel is saved too, with no call
    /// of its own: the end of the frame finds it.
    #[test]
    fn a_change_anywhere_is_owed_a_save() {
        let mut app = app("mock", "temp2");
        assert!(!app.settings_save_owed(), "as loaded");
        app.zoom_in();
        assert!(app.settings_save_owed(), "a zoom shortcut");
        app.select(Setting::Mode, choice_id_of(MockMode::TempDiff));
        assert!(app.settings_save_owed(), "a mock re-pin");
        app.select(Setting::Mode, choice_id_of(MockMode::TempDiff));
        assert!(!app.settings_save_owed(), "the same pick again");
    }

    /// An auto-cycling mock keeps cycling from the picked scenario, so the
    /// row's "Auto (cycle)" stays true and is left alone.
    #[test]
    fn a_pick_leaves_an_auto_cycling_mock_unpinned() {
        let mut app = app("mock", "");
        app.repin_mock(choice_id_of(MockMode::TempDiff));
        assert_eq!(app.settings.shared.mock_mode, "");
        assert!(!app.connection.needs_reconnect);
    }

    /// `--no-bluetooth` is one session's answer: no scanning
    /// here, and the saved value is what [`Settings::save`] writes back.
    #[test]
    fn the_bluetooth_flag_does_not_reach_the_settings_file() {
        let settings = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        assert!(settings.shared.bluetooth, "probing is on by default");
        let app = App::from_cli(
            settings,
            crate::CliOverrides {
                no_bluetooth: true,
                ..crate::CliOverrides::none()
            },
        );
        assert!(!app.settings.shared.bluetooth, "this session skips it");
        assert_eq!(app.settings.overrides.bluetooth, Some(true));
    }

    /// `--theme` picks a named theme or a mode for one session. A mode sets
    /// a saved named theme aside, since the theme would otherwise win; both
    /// saved values are kept for [`Settings::save`] to write back.
    #[test]
    fn the_theme_flag_does_not_reach_the_settings_file() {
        let session = |saved: Option<&str>, flag: ThemeChoice| {
            let settings = Settings {
                auto_connect: false,
                theme: ThemeMode::Light,
                named_theme: saved.map(str::to_string),
                ..Settings::default()
            };
            App::from_cli(
                settings,
                crate::CliOverrides {
                    theme: Some(flag),
                    ..crate::CliOverrides::none()
                },
            )
        };

        let app = session(None, ThemeChoice::Named("Midnight".to_string()));
        assert_eq!(app.settings.active_theme().unwrap().name, "Midnight");
        assert_eq!(app.settings.overrides.theme, Some((ThemeMode::Light, None)));

        let app = session(Some("Desert"), ThemeChoice::Mode(ThemeMode::Dark));
        assert_eq!(app.settings.theme, ThemeMode::Dark);
        assert_eq!(app.settings.active_theme(), None);
        assert_eq!(
            app.settings.overrides.theme,
            Some((ThemeMode::Light, Some("Desert".to_string())))
        );
    }

    /// A pick on a real meter has nothing to do with the mock's pin.
    #[test]
    fn a_pick_on_a_real_meter_leaves_the_mock_pin_alone() {
        let mut app = app("ut181a", "temp2");
        app.repin_mock(0x1121);
        assert_eq!(app.settings.shared.mock_mode, "temp2");
    }

    /// `--replay` runs the session as the meter the recording came from —
    /// for this session only. The meter the user picked is kept in
    /// `overrides`, which is what [`Settings::save`] writes back, so a
    /// playback cannot leave a device behind in the settings file.
    #[test]
    fn a_replay_device_never_reaches_the_saved_settings() {
        let replay = dmm_lib::replay::Replay::parse(
            "# dmm-replay 1\n\
             # device: ut61eplus\n\
             # recorded: 2026-09-16T10:22:31.123+02:00\n\
             0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n",
        )
        .expect("a well-formed recording");
        let mut settings = Settings {
            // No acquisition thread: this is about the settings only.
            auto_connect: false,
            ..Settings::default()
        };
        settings.shared.device_family = "mock".to_string();

        let app = App::from_cli(
            settings,
            crate::CliOverrides {
                // What `parse_args` resolves a `--replay` file to.
                device: Some(replay.device.id.to_string()),
                replay: Some(crate::ReplaySource {
                    replay: Arc::new(replay),
                    path: std::path::PathBuf::from("dcv-steps.replay"),
                    draws_keys: false,
                    asks_capture: false,
                    recorded: std::time::SystemTime::UNIX_EPOCH,
                }),
                ..crate::CliOverrides::none()
            },
        );

        assert_eq!(app.settings.shared.device_family, "ut61eplus");
        assert_eq!(
            app.settings.overrides.device_family.as_deref(),
            Some("mock"),
            "the saved device is the one Settings::save puts back"
        );
        assert!(
            app.source.replay.is_some(),
            "the session plays the recording"
        );
    }

    /// A named meter still resolves to its entry, aliases included; `auto`
    /// names none. The unknown case is the one that used to bite: it fell
    /// back to the UT61E+, so a typo in the settings file opened a meter the
    /// user had never chosen and failed on the first frame it parsed.
    #[test]
    fn only_a_named_meter_resolves_to_an_entry() {
        assert_eq!(named_device("ut61b+").map(|d| d.id), Some("ut61b+"));
        assert_eq!(named_device("UT61E").map(|d| d.id), Some("ut61eplus"));
        assert!(named_device(registry::AUTO_DEVICE_ID).is_none());
        assert!(named_device("AUTO").is_none());
        assert!(named_device("no such meter").is_none());
        assert!(named_device("").is_none());
    }

    /// A meter picked by another brand's name is called by it, before it
    /// answers and once it has.
    #[test]
    fn a_meter_picked_by_another_brands_name_keeps_it() {
        let mut app = app("ut217a", "");
        assert_eq!(app.selected_device().map(|d| d.id), Some("cms061"));
        let name = |app: &App| app.active_listing().map(|l| l.display_name());
        assert_eq!(name(&app), Some("UNI-T UT217A"));
        let cms061 = registry::find_device("cms061").expect("a registry entry");
        app.connection.meter = Some(ConnectedMeter {
            listing: Some(registry::connected_listing(app.picked_listing(), cms061)),
            ..ConnectedMeter::test_fixture(Some("cms061"))
        });
        assert_eq!(name(&app), Some("UNI-T UT217A"));

        // Picked anew while that meter is still connected: the pick names
        // the session, as it does for `active_device`.
        app.settings.shared.device_family = "ut61eplus".to_string();
        assert_eq!(name(&app), Some("UNI-T UT61E+"));
    }

    /// Auto-detect has no profile of its own, so nothing may assume one: the
    /// stability badge and the connection help both read it every frame.
    #[test]
    fn auto_detect_carries_no_profile_until_a_meter_answers() {
        let mut app = app(registry::AUTO_DEVICE_ID, "");
        assert!(app.selected_device().is_none());
        assert!(app.selected_profile().is_none());
        assert!(app.active_device().is_none(), "nothing connected yet");

        // What `DmmMessage::Connected` does: the meter that answered is the
        // one the top bar names from then on.
        app.connection.meter = Some(ConnectedMeter::test_fixture(Some("ut8803")));
        assert_eq!(app.active_device().map(|d| d.id), Some("ut8803"));

        // And picking a model back out of the picker restores its profile.
        app.settings.shared.device_family = "ut61b+".to_string();
        assert_eq!(
            app.selected_profile().map(|p| p.display_name()),
            Some("UNI-T UT61B+"),
            "the picked model outranks the connected one"
        );
        assert_eq!(app.active_device().map(|d| d.id), Some("ut61b+"));
    }

    /// The distinctive sentence out of the "No response from meter" body —
    /// the steps the big meter has no room to draw.
    const BODY_PHRASE: &str = "enable data transmission";

    /// An app with a meter selected, no reading, and the acquisition thread
    /// reporting silence: the state the readout's placeholder speaks for.
    fn stalled_app(mode: BigMeterMode) -> App {
        let mut settings = Settings {
            // No acquisition thread: the failure is set by hand.
            auto_connect: false,
            ..Settings::default()
        };
        settings.shared.device_family = "ut61eplus".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.big_meter_mode = mode;
        app.connection.last_error = Some(ConnectionIssue::of(dmm_lib::error::Error::Timeout));
        app
    }

    /// Run `draw` in a `w` x `h` window and return the last frame's
    /// accessibility nodes. Several frames, because the big meter's fit
    /// re-measures itself from the one before.
    fn frame_nodes(
        app: &mut App,
        w: f32,
        h: f32,
        draw: impl FnMut(&mut App, &mut egui::Ui),
    ) -> Vec<(NodeId, Node)> {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        frame_nodes_on(&ctx, app, w, h, draw)
    }

    /// [`frame_nodes`] on a context the caller keeps, for a window followed
    /// from one state to the next.
    fn frame_nodes_on(
        ctx: &egui::Context,
        app: &mut App,
        w: f32,
        h: f32,
        mut draw: impl FnMut(&mut App, &mut egui::Ui),
    ) -> Vec<(NodeId, Node)> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let mut nodes = Vec::new();
        for _ in 0..6 {
            let out = headless_frame(ctx, Some(screen), None, vec![], |ui| draw(app, ui));
            nodes = a11y(&out).0;
        }
        nodes
    }

    /// The window of an app showing the meter alone, as a frame draws it.
    fn meter_nodes(app: &mut App, w: f32, h: f32) -> Vec<(NodeId, Node)> {
        frame_nodes(app, w, h, |app, ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        })
    }

    /// [`meter_nodes`] on a context the caller keeps.
    fn meter_nodes_on(ctx: &egui::Context, app: &mut App, w: f32, h: f32) -> Vec<(NodeId, Node)> {
        frame_nodes_on(ctx, app, w, h, |app, ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        })
    }

    /// A window too narrow for the top bar's first row, as a phone's is at
    /// a large zoom: the status takes a row of its own, and the settings
    /// button stays inside the window, not out past the edge the first row
    /// ran over.
    #[test]
    fn a_top_bar_wider_than_the_window_stays_inside_it() {
        let mut app = crate::app::test_support::test_app();
        app.settings.shared.device_family = "ut161b".to_string();
        let width = 280.0;
        let nodes = frame_nodes(&mut app, width, 400.0, |app, ui| {
            egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
        });
        for text in ["Settings", "EXPERIMENTAL", "Disconnected"] {
            let rect = crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
                .unwrap_or_else(|| panic!("no {text:?} on the bar"));
            assert!(
                rect.left() >= 0.0 && rect.right() <= width,
                "{text:?} at {rect:?} is outside the {width} pt window"
            );
        }
    }

    /// A window at its minimum width is the first row's width and the
    /// margins, less the fraction of a point the size is rounded by: the
    /// status stays on the row with the buttons.
    #[test]
    fn a_window_at_its_minimum_width_keeps_the_status_on_the_first_row() {
        let mut app = crate::app::test_support::test_app();
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let frames = |app: &mut App, width: f32| {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0));
            let mut nodes = Vec::new();
            for _ in 0..6 {
                let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
                });
                nodes = a11y(&out).0;
            }
            nodes
        };
        frames(&mut app, 900.0);
        let width = app.bar.min_width() - 0.4;
        let nodes = frames(&mut app, width);
        let rect = |text: &str| {
            crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
                .unwrap_or_else(|| panic!("no {text:?} on the bar"))
        };
        let (button, status) = (rect("Connect"), rect("Disconnected"));
        assert!(
            status.top() < button.bottom(),
            "the status at {status:?} is below the button at {button:?}"
        );
    }

    /// A window too narrow for the first row, with room for the status
    /// beside the settings button: the two share the second row, the
    /// status at its start and the button at its end.
    #[test]
    fn a_status_off_the_first_row_shares_the_right_groups_row() {
        let mut app = crate::app::test_support::connected_to("ut181a");
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let frames = |app: &mut App, width: f32| {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0));
            let mut nodes = Vec::new();
            for _ in 0..6 {
                let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    egui::Panel::top("top_bar").show(ui, |ui| app.show_top_bar(ui));
                });
                nodes = a11y(&out).0;
            }
            nodes
        };
        frames(&mut app, 900.0);
        let width = app.bar.min_width() - 30.0;
        let nodes = frames(&mut app, width);
        let rect = |text: &str| {
            crate::app::test_support::node_rect(&nodes, |n| node_text(n) == Some(text))
                .unwrap_or_else(|| panic!("no {text:?} on the bar"))
        };
        let (button, status, settings) = (rect("Disconnect"), rect("Connected"), rect("Settings"));
        assert!(
            status.top() > button.bottom(),
            "the status left the first row"
        );
        assert!(
            (status.center().y - settings.center().y).abs() < status.height(),
            "the status at {status:?} and Settings at {settings:?} are on two rows"
        );
        assert!(status.right() <= settings.left() && settings.right() <= width);
    }

    /// The text AccessKit reports for a node: a plain label carries it as the
    /// node's value, a button or a link as its label.
    fn node_text(node: &Node) -> Option<&str> {
        node.value().or_else(|| node.label())
    }

    fn shows_text(nodes: &[(NodeId, Node)], needle: &str) -> bool {
        nodes
            .iter()
            .any(|(_, n)| node_text(n).is_some_and(|t| t.contains(needle)))
    }

    /// Where the first node whose text contains `needle` was drawn.
    fn text_bounds(nodes: &[(NodeId, Node)], needle: &str) -> Option<egui::Rect> {
        let (_, node) = nodes
            .iter()
            .find(|(_, n)| node_text(n).is_some_and(|t| t.contains(needle)))?;
        Some(to_rect(node.bounds().expect("a drawn label has bounds")))
    }

    /// The big meter fills the window with the reading, so the connection
    /// help drawn under it used to overflow the bottom edge or miss the
    /// window entirely. The issue now takes the reading's place: the title is
    /// on screen whatever shape the window is, the steps are not drawn there
    /// at all, and a hint line says how to get them back.
    /// The fit re-measures only the layout it drew, so the notice used to be
    /// judged against a cached default tuned to a seven-character value and
    /// lost the stacked layout in windows that plainly had the height for it.
    /// A 3:2 window stacks the title under the dashes; a strip lays them out
    /// side by side.
    #[test]
    fn the_notice_stacks_unless_the_window_is_a_strip() {
        let placed = |w: f32, h: f32| {
            let mut app = stalled_app(BigMeterMode::Full);
            let nodes = meter_nodes(&mut app, w, h);
            let bars = text_bounds(&nodes, crate::NO_DATA).expect("the dashes are drawn");
            // With its line's end: the sentence for screen readers, which spans
            // the dashes too, has none.
            let title = text_bounds(&nodes, "No response from meter\n");
            (bars, title.expect("the title is drawn"))
        };

        let (bars, title) = placed(1920.0, 1280.0);
        assert!(
            title.top() >= bars.bottom(),
            "3:2 window: the title {title:?} should sit under the dashes {bars:?}"
        );

        let (bars, title) = placed(1920.0, 435.0);
        assert!(
            title.left() >= bars.right(),
            "strip window: the title {title:?} should sit beside the dashes {bars:?}"
        );
    }

    /// Bounds of the plain label whose text is exactly `text`: the live
    /// region's sentence and the top bar's longer strings never match.
    fn label_exact(nodes: &[(NodeId, Node)], text: &str) -> Option<egui::Rect> {
        let (_, node) = nodes.iter().find(|(_, n)| n.value() == Some(text))?;
        Some(to_rect(node.bounds().expect("a drawn label has bounds")))
    }

    /// A T2-T1 difference with T1 and T2, or a UT181A's MIN/MAX and Raw, in a
    /// wide, short minimal-mode window. Through the real fit loop the
    /// sub-values settle where they cost the value least height: beside it,
    /// before the mode line, or all on one line under it. Either way the
    /// row's far end — the AUTO badge — stays inside the window.
    #[test]
    fn a_wide_minimal_window_spends_little_height_on_the_sub_values() {
        use dmm_lib::flags::StatusFlags;
        use dmm_lib::measurement::{AuxValue, MeasuredValue, Measurement};
        let row = |label: &'static str, digits: &str| AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
            unit: "".into(),
            display_raw: Some(digits.to_string()),
            elapsed_secs: None,
        };
        let cases = [
            vec![row("T1", "20.500"), row("T2", "22.382")],
            vec![
                row("Max", "24.117"),
                row("Average", "22.050"),
                row("Min", "20.003"),
                row("Raw", "21.996"),
            ],
        ];
        for (w, h) in [(1998.0, 275.0), (1200.0, 200.0)] {
            for rows in &cases {
                let case = format!("{} rows at {w}x{h}", rows.len());
                let mut app = App::from_settings(
                    Settings {
                        auto_connect: false,
                        ..Settings::default()
                    },
                    dmm_lib::Clock::real(),
                );
                app.big_meter_mode = BigMeterMode::Minimal;
                let mut m = Measurement::test_fixture(
                    MeasuredValue::Normal(1.8812),
                    "\u{00B0}C",
                    StatusFlags {
                        auto_range: true,
                        ..StatusFlags::default()
                    },
                );
                m.display_raw = Some(" 1.8812".to_string());
                m.mode = "Temp \u{00B0}C T2-T1".into();
                m.aux_values = rows.clone();
                app.last_measurement = Some(m);

                let nodes = meter_nodes(&mut app, w, h);
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let find = |text: &str| {
                    label_exact(&nodes, text).unwrap_or_else(|| panic!("{case}: no {text:?}"))
                };
                let value = find(" 1.8812");
                let first = find(rows[0].label.as_ref());
                let mode = find("Temp \u{00B0}C T2-T1");
                let auto = find("AUTO");
                let beside = value.right() < first.left() && first.right() < mode.left();
                let one_line = rows.iter().all(|row| {
                    let row = find(row.label.as_ref());
                    row.top() == first.top() && row.top() >= value.bottom()
                });
                assert!(
                    beside || one_line,
                    "{case}: value {value:?}, sub-values from {first:?}, mode {mode:?}"
                );
                assert!(
                    screen.contains_rect(auto),
                    "{case}: AUTO {auto:?} hangs out of {screen:?}"
                );
            }
        }
    }

    /// A meter on its buttons in the big meter, `reading` on screen under
    /// AUTO: a value's digits, its unit, the mode and the range.
    fn big_meter_app(reading: [&'static str; 4]) -> App {
        let mut app = crate::app::test_support::connected_to("ut61eplus");
        app.big_meter_mode = BigMeterMode::Full;
        show_reading(&mut app, reading);
        app
    }

    /// Put `reading` on screen, as the meter's next frame would.
    fn show_reading(app: &mut App, [digits, unit, mode, range]: [&'static str; 4]) {
        let m = app.last_measurement.as_mut().expect("a reading");
        m.flags.auto_range = true;
        m.display_raw = Some(digits.to_string());
        m.unit = unit.into();
        m.mode = mode.into();
        m.range_label = range.into();
    }

    /// Everything a frame drew that hangs out of `screen`, as text for a
    /// failure message; empty when the window holds it all.
    fn outside(nodes: &[(NodeId, Node)], screen: egui::Rect) -> Vec<String> {
        nodes
            .iter()
            .filter_map(|(_, n)| Some((n, to_rect(n.bounds()?))))
            .filter(|(_, rect)| !screen.expand(0.5).contains_rect(*rect))
            .map(|(n, rect)| format!("{:?} at {rect:?}", node_text(n).unwrap_or("?")))
            .collect()
    }

    /// The fit closes on what the reading showed then. A HOLD badge arriving
    /// afterwards wraps the mode line of a narrow window and lengthens the
    /// row of a wide one, which used to push the buttons under the bottom
    /// edge or the badges past the right one. The badges are part of the
    /// fit's key: the reading is fitted again with them, and again without
    /// them when HOLD is released, which brings back the size it had.
    #[test]
    fn a_badge_arriving_after_the_fit_keeps_the_buttons_in_the_window() {
        for (w, h) in [(454.0, 300.0), (700.0, 300.0)] {
            let reading = [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"];
            let mut app = big_meter_app(reading);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let value_height = |nodes: &[(NodeId, Node)]| {
                label_exact(nodes, " 15.070")
                    .expect("the value is drawn")
                    .height()
            };

            let settled = meter_nodes_on(&ctx, &mut app, w, h);
            assert_eq!(outside(&settled, screen), [""; 0], "{w}x{h}: settled");
            assert!(label_exact(&settled, "HOLD").is_none(), "no badge yet");

            app.last_measurement.as_mut().unwrap().flags.hold = true;
            let held = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(label_exact(&held, "HOLD").is_some(), "the badge is drawn");
            assert_eq!(outside(&held, screen), [""; 0], "{w}x{h}: with HOLD");

            app.last_measurement.as_mut().unwrap().flags.hold = false;
            let released = meter_nodes_on(&ctx, &mut app, w, h);
            // To the pixel or two a fit settles within, that is: it is
            // fitted afresh, not restored.
            let (back, before) = (value_height(&released), value_height(&settled));
            assert!(
                (back - before).abs() <= 2.0,
                "{w}x{h}: the reading came back {back} pt tall, from {before}"
            );
        }
    }

    /// What the fit's key does not name can still outgrow it: a resistance
    /// auto-ranging from \u{03A9} to k\u{03A9} keeps its mode and gains a
    /// character at the value's size, which used to run the unit past the
    /// window's right edge. The fit grows to what the frame drew, and the
    /// reading shrinks to fit.
    #[test]
    fn a_reading_that_outgrows_the_fit_stays_in_the_window() {
        for (w, h) in [(400.0, 400.0), (600.0, 400.0)] {
            let mut app = big_meter_app([" 118.26", "\u{03A9}", "\u{03A9}", "220\u{03A9}"]);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

            let settled = meter_nodes_on(&ctx, &mut app, w, h);
            assert_eq!(outside(&settled, screen), [""; 0], "{w}x{h}: settled");

            show_reading(
                &mut app,
                [" 1.1826", "k\u{03A9}", "\u{03A9}", "2.2k\u{03A9}"],
            );
            let ranged = meter_nodes_on(&ctx, &mut app, w, h);
            assert_eq!(outside(&ranged, screen), [""; 0], "{w}x{h}: in k\u{03A9}");
        }
    }

    /// The big meter on AC V with `frequency` and `period` under the
    /// reading, each its digits and unit.
    fn ac_volts_with(frequency: [&'static str; 2], period: [&'static str; 2]) -> App {
        let mut app = big_meter_app([" 118.16", "V", "AC V Hz", "220V"]);
        show_sub_values(&mut app, frequency, period);
        app
    }

    /// Put `frequency` and `period` under the reading, as the meter's next
    /// frame would.
    fn show_sub_values(app: &mut App, frequency: [&'static str; 2], period: [&'static str; 2]) {
        use dmm_lib::measurement::{AuxValue, MeasuredValue};
        let row = |label: &'static str, [digits, unit]: [&'static str; 2]| AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
            unit: unit.into(),
            display_raw: Some(digits.to_string()),
            elapsed_secs: None,
        };
        app.last_measurement.as_mut().expect("a reading").aux_values =
            vec![row("Frequency", frequency), row("Period", period)];
    }

    /// Make `app`'s meter one that lists its modes and its rungs, as the
    /// simulated one does, so both readouts are dropdowns in every layout;
    /// on HOLD in the first of `ranges`.
    fn list_choices(app: &mut App, modes: [&'static str; 2], ranges: [&'static str; 2]) {
        use dmm_lib::protocol::{Choice, Setting};
        let listed = |labels: &[&'static str]| -> Vec<Choice> {
            let choice = |(id, label): (usize, &&'static str)| Choice {
                id: id as u16,
                label: (*label).into(),
                current: id == 0,
            };
            labels.iter().enumerate().map(choice).collect()
        };
        let choices = &mut app.connection.choices;
        choices.set(Setting::Mode, listed(&modes));
        choices.set(Setting::Range, listed(&["Auto", ranges[0], ranges[1]]));
        let m = app.last_measurement.as_mut().expect("a reading");
        m.flags.hold = true;
        m.range_label = ranges[0].into();
    }

    /// A meter stepping up a range keeps its mode and its badges, and its
    /// range gains a character on the mode line: 22 V to 220 V. That is less
    /// than a frame must outgrow the fit by to raise it, so where the line
    /// was as wide as the window its last badge hung out of the right edge
    /// until the next resize. The range is part of the fit's key: the
    /// reading is fitted again with the range the line now shows.
    #[test]
    fn a_range_gaining_a_character_keeps_the_mode_line_in_the_window() {
        // A reading, the modes its meter lists and the two ranges.
        type Reading = (fn() -> App, [&'static str; 2], [&'static str; 2]);
        let capacitance: Reading = (
            || big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]),
            ["Capacitance", "Diode"],
            ["22\u{00B5}F", "220\u{00B5}F"],
        );
        let ac_volts: Reading = (
            || ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]),
            ["AC V Hz", "AC V"],
            ["22V", "220V"],
        );
        for ((make, modes, [range, next]), mode, w, h) in [
            (capacitance, BigMeterMode::Full, 1390.0, 304.0),
            (capacitance, BigMeterMode::Minimal, 1390.0, 157.0),
            (ac_volts, BigMeterMode::Full, 1269.0, 206.0),
        ] {
            let case = format!("{mode:?} at {w}x{h}, {range} to {next}");
            let mut app = make();
            app.big_meter_mode = mode;
            list_choices(&mut app, modes, [range, next]);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

            let settled = meter_nodes_on(&ctx, &mut app, w, h);
            assert_eq!(outside(&settled, screen), [""; 0], "{case}: settled");

            app.last_measurement
                .as_mut()
                .expect("a reading")
                .range_label = next.into();
            let ranged = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(shows_text(&ranged, next), "{case}: the range is drawn");
            assert_eq!(outside(&ranged, screen), [""; 0], "{case}: ranged");
        }
    }

    /// A meter ranging itself between mV and V, with the range's name
    /// changing too: in every layout the digits stay where they are, and
    /// what is beside or under them moves once, when the longer unit first
    /// shows, and never again. The big meter shrinks once with it. A resize
    /// in between loses none of the unit's room; another mode or another
    /// meter starts over.
    #[test]
    fn a_unit_changing_back_and_forth_moves_the_reading_once() {
        use crate::settings::Density;
        use dmm_lib::measurement::{AuxValue, MeasuredValue};
        const V: [&str; 4] = [" 1.1826", "V", "AC V", "2.2V"];
        const MV: [&str; 4] = [" 1.1826", "mV", "AC V", "220mV"];
        const OTHER_MODE: [&str; 4] = [" 1.1826", "V", "DC V", "2.2V"];
        /// Where the digits, the mode and the first sub-value are, each with
        /// its text's size, and the unit as drawn.
        type Places = (Vec<[f32; 3]>, String);
        // Five frames of `shown`, the last one settled.
        let window = |app: &mut App, ctx: &egui::Context, (w, h): (f32, f32), shown, rows| {
            show_reading(app, shown);
            app.last_measurement.as_mut().expect("a reading").aux_values = (1..=rows)
                .map(|i| AuxValue {
                    label: format!("Sub {i}").into(),
                    value: MeasuredValue::Normal(1.025),
                    unit: "".into(),
                    display_raw: Some("1.025".into()),
                    elapsed_secs: None,
                })
                .collect();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let mut frame = || {
                headless_frame(ctx, Some(screen), None, vec![], |ui| {
                    let ctx = ui.ctx().clone();
                    app.show_window(ui, &ctx);
                })
            };
            for _ in 0..4 {
                frame();
            }
            let out = frame();
            let texts = crate::app::test_support::drawn_texts(&out);
            let places: Vec<[f32; 3]> = [shown[0], shown[2], "Sub 1"]
                .iter()
                .filter_map(|want| texts.iter().find(|t| t.galley.text() == *want))
                .map(|t| {
                    let size = t.galley.job.sections[0].format.font_id.size;
                    [t.pos.x, t.pos.y, size]
                })
                .collect();
            let digits = texts.iter().position(|t| t.galley.text() == shown[0]);
            let unit = &texts[digits.expect("the digits are drawn") + 1];
            (places, unit.galley.text().to_owned())
        };
        let (mut moved, mut shrunk) = (0, 0);
        for (view, w, h) in [
            (BigMeterMode::Off, 462.0, 860.0),
            (BigMeterMode::Off, 780.0, 360.0),
            (BigMeterMode::Off, 1280.0, 800.0),
            (BigMeterMode::Full, 480.0, 364.0),
            (BigMeterMode::Full, 780.0, 360.0),
            (BigMeterMode::Full, 1288.0, 182.0),
            (BigMeterMode::Minimal, 780.0, 360.0),
            (BigMeterMode::Minimal, 1288.0, 182.0),
        ] {
            let big = view != BigMeterMode::Off;
            // The big meter's fit settles within a few pixels.
            let near = if big { w / 100.0 } else { 0.1 };
            let same = |(a, _): &Places, (b, _): &Places| {
                let mut pairs = a.iter().flatten().zip(b.iter().flatten());
                a.len() == b.len() && pairs.all(|(a, b)| (a - b).abs() <= near)
            };
            for (rows, density, listed) in [
                (0, Density::Compact, false),
                (1, Density::Touch, true),
                (3, Density::Compact, false),
                (15, Density::Compact, true),
            ] {
                let case = format!("{view:?} {w}x{h}, {rows} rows, {density:?}, listed {listed}");
                let mut app = big_meter_app(V);
                app.big_meter_mode = view;
                app.capture.meter_id = Some("ut61eplus");
                if listed {
                    list_choices(&mut app, ["AC V", "DC V"], ["2.2V", "220mV"]);
                }
                let ctx = crate::app::styled_context();
                crate::app::appearance::install_styles(&ctx, density, 1.0);
                let start = window(&mut app, &ctx, (w, h), V, rows);
                assert_eq!(start.0.len(), 2 + usize::from(rows > 0), "{case}");
                assert_eq!(start.1, "V", "{case}: room for a unit not seen");
                let first = window(&mut app, &ctx, (w, h), MV, rows);
                for flip in 0..2 {
                    let shown = if flip % 2 == 0 { V } else { MV };
                    let now = window(&mut app, &ctx, (w, h), shown, rows);
                    assert!(same(&now, &first), "{case}, flip {flip}: {first:?} {now:?}");
                }
                let (digits, before) = (first.0[0], start.0[0]);
                assert_eq!(digits[0], before[0], "{case}: the digits moved");
                assert!(big || digits == before, "{case}: {before:?} to {digits:?}");
                moved += usize::from(first.0[1][0] > start.0[1][0] + 5.0);
                shrunk += usize::from(digits[2] < before[2] - 1.0);

                let resized = window(&mut app, &ctx, (w + 45.0, h + 30.0), V, rows);
                let back = window(&mut app, &ctx, (w, h), V, rows);
                if big {
                    assert_eq!(resized.1, "V ", "{case}: resized");
                    assert_eq!(back.1, "V ", "{case}");
                } else {
                    // The room is held in the layout, not in the text.
                    assert!(same(&back, &first), "{case}: {first:?} {back:?}");
                }

                let other_mode = window(&mut app, &ctx, (w, h), OTHER_MODE, rows);
                assert_eq!(other_mode.1, "V", "{case}: another mode");
                let again = window(&mut app, &ctx, (w, h), V, rows);
                assert_eq!(again.1, "V", "{case}: the mode again");
                // The big meter can settle on another of two good fits.
                assert!(big || same(&again, &start), "{case}: {start:?} {again:?}");

                assert_eq!(window(&mut app, &ctx, (w, h), MV, rows).1, "mV", "{case}");
                app.capture.meter_id = Some("ut181a");
                let other_meter = window(&mut app, &ctx, (w, h), V, rows);
                assert_eq!(other_meter.1, "V", "{case}: another meter");
            }
        }
        assert!(moved > 5 && shrunk > 5, "{moved} moved, {shrunk} shrunk");
    }

    /// The reading ratios a fit holds, for a test that it kept them.
    fn fitted_ratios(app: &App) -> [f32; 4] {
        let r = &app.meter_fit.reading_ratios;
        [r.w, r.h, r.row_w, r.row_h]
    }

    /// AC V with its frequency and period beside the reading, the frequency
    /// falling under 1 kHz: the sub-values' column loses a character. The
    /// grid is drawn one more frame at the width it had, and the line used
    /// to be measured as the row less the narrower grid, so the fit grew by
    /// a character that was the grid's and the reading stayed smaller than
    /// fits until the next resize.
    #[test]
    fn a_sub_value_losing_a_character_leaves_the_fit_alone() {
        for (w, h) in [(1200.0, 190.0), (1998.0, 275.0)] {
            let mut app = ac_volts_with(["1.0234", "kHz"], ["0.9771", "ms"]);
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let mut nodes = Vec::new();
            for _ in 0..2 {
                nodes = meter_nodes_on(&ctx, &mut app, w, h);
            }
            let (value, grid) = (
                label_exact(&nodes, " 118.16").expect("the value is drawn"),
                label_exact(&nodes, "Frequency").expect("the sub-values are drawn"),
            );
            assert!(
                grid.left() > value.right(),
                "{w}x{h}: not the beside layout"
            );
            let settled = fitted_ratios(&app);

            show_sub_values(&mut app, ["999.51", "Hz"], ["1.0005", "ms"]);
            meter_nodes_on(&ctx, &mut app, w, h);
            assert_eq!(
                fitted_ratios(&app),
                settled,
                "{w}x{h}: a narrower sub-value column grew the fit"
            );
        }
    }

    /// A fit that stops at the pass cap takes the larger of its measures, so
    /// the frame after it can draw the reading much smaller than the last
    /// pass did, around sub-values still laid out at that pass's size. That
    /// frame is no measure of the fit, which used to grow by the oversized
    /// grid; a still window keeps the fit it closed on.
    #[test]
    fn the_frame_after_a_capped_fit_does_not_raise_it() {
        let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
        app.big_meter_mode = BigMeterMode::Off;
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut raised = Vec::new();
        for (w, h) in [
            (459.0, 224.0),
            (512.0, 224.0),
            (565.0, 224.0),
            (830.0, 224.0),
            (936.0, 261.0),
        ] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let frames = |app: &mut App, n: u8| {
                for _ in 0..n {
                    headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                        let ctx = ui.ctx().clone();
                        app.show_window(ui, &ctx);
                    });
                }
            };
            // Closed by now, settled or at the cap.
            frames(&mut app, meter_fit::MAX_RECALC_PASSES + 1);
            let closed = fitted_ratios(&app);
            frames(&mut app, 6);
            if fitted_ratios(&app) != closed {
                raised.push(format!("{w}x{h}: {closed:?} -> {:?}", fitted_ratios(&app)));
            }
        }
        assert!(
            raised.is_empty(),
            "raised after closing:\n{}",
            raised.join("\n")
        );
    }

    /// With both panels hidden the reading is drawn alone and fitted to the
    /// window, with the connection help, specs and statistics under it. A
    /// meter going quiet after the fit closed used to add the help to a
    /// window already full, pushing the statistics under the bottom edge.
    /// The notice is part of the fit's key whatever the big-meter mode: the
    /// reading shrinks to make room for the help, and is fitted again
    /// without it when readings come back.
    #[test]
    fn help_arriving_under_the_meter_alone_keeps_the_statistics_in_the_window() {
        let (w, h) = (1000.0, 540.0);
        let reading = [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"];
        let mut app = crate::app::test_support::connected_to("ut61eplus");
        app.settings.shared.device_family = "ut61eplus".to_string();
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        show_reading(&mut app, reading);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let value_height = |nodes: &[(NodeId, Node)]| {
            label_exact(nodes, " 15.070")
                .expect("the value is drawn")
                .height()
        };
        let statistics = |nodes: &[(NodeId, Node)]| {
            // The heading's line, a row, and the last row.
            ["Statistics", "Mean", "\u{03C3}"].map(|row| {
                text_bounds(nodes, row).unwrap_or_else(|| panic!("no {row:?} statistics line"))
            })
        };

        let settled = meter_nodes_on(&ctx, &mut app, w, h);
        assert_eq!(outside(&settled, screen), [""; 0], "settled");
        statistics(&settled);

        app.connection.last_error = Some(ConnectionIssue::of(dmm_lib::error::Error::Timeout));
        let stalled = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(shows_text(&stalled, BODY_PHRASE), "the help is drawn");
        for row in statistics(&stalled) {
            assert!(
                screen.contains_rect(row),
                "with the help: a statistics line at {row:?} hangs out of {screen:?}"
            );
        }
        assert_eq!(outside(&stalled, screen), [""; 0], "with the help");
        assert!(
            value_height(&stalled) < value_height(&settled),
            "the reading made no room for the help"
        );

        app.connection.last_error = None;
        let cleared = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(!shows_text(&cleared, BODY_PHRASE), "the help is gone");
        let (back, before) = (value_height(&cleared), value_height(&settled));
        assert!(
            (back - before).abs() <= 2.0,
            "the reading came back {back} pt tall, from {before}"
        );
    }

    /// The big meter with a reading on screen and the link failing under it.
    /// The notice used to reach the screen only in place of a reading, so a
    /// reading already there stayed, with nothing to say it was no longer the
    /// meter's. Its title now takes a line under the reading, fitted with
    /// it: the line and the buttons stay in the window, at every shape and
    /// with the longest title, and the reading keeps the size it was given
    /// beside the line once readings come back.
    #[test]
    fn the_big_meter_names_the_connection_issue_under_a_reading() {
        use dmm_lib::error::Error;
        let issues = [
            (Error::Timeout, "No response from meter"),
            (
                Error::ChecksumMismatch {
                    expected: 0x01a3,
                    actual: 0x0003,
                },
                "Meter sent data that could not be read",
            ),
        ];
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for (w, h) in [(1000.0, 540.0), (454.0, 300.0), (1200.0, 190.0)] {
                for (error, title) in &issues {
                    let case = format!("{mode:?} at {w}x{h}, {title:?}");
                    let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
                    app.big_meter_mode = mode;
                    let ctx = crate::app::styled_context();
                    ctx.enable_accesskit();
                    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                    let value = |nodes: &[(NodeId, Node)]| {
                        label_exact(nodes, " 118.16").expect("the value is drawn")
                    };

                    let settled = meter_nodes_on(&ctx, &mut app, w, h);
                    assert_eq!(outside(&settled, screen), [""; 0], "{case}: settled");
                    assert!(label_exact(&settled, title).is_none(), "no notice yet");

                    let issue = match error {
                        Error::Timeout => Error::Timeout,
                        _ => Error::ChecksumMismatch {
                            expected: 0x01a3,
                            actual: 0x0003,
                        },
                    };
                    app.connection.last_error = Some(ConnectionIssue::of(issue));
                    let failing = meter_nodes_on(&ctx, &mut app, w, h);
                    let line = label_exact(&failing, title)
                        .unwrap_or_else(|| panic!("{case}: nothing names the issue"));
                    assert!(
                        screen.contains_rect(line),
                        "{case}: the notice at {line:?} hangs out of {screen:?}"
                    );
                    assert!(
                        line.top() >= value(&failing).bottom() - 0.5,
                        "{case}: the notice at {line:?} is not under the reading"
                    );
                    assert_eq!(outside(&failing, screen), [""; 0], "{case}: failing");
                    if mode == BigMeterMode::Full {
                        let button = text_bounds(&failing, "HOLD").expect("the buttons");
                        assert!(
                            button.top() >= line.bottom() - 0.5,
                            "{case}: the notice at {line:?} is not above the buttons"
                        );
                    }

                    app.connection.last_error = None;
                    let cleared = meter_nodes_on(&ctx, &mut app, w, h);
                    assert!(label_exact(&cleared, title).is_none(), "{case}: cleared");
                    assert_eq!(
                        value(&cleared).height(),
                        value(&failing).height(),
                        "{case}: the reading changed size as the line went"
                    );
                }
            }
        }
    }

    /// A notice that comes and goes under the big meter's reading: a meter
    /// missing two reads now and then, a reconnect, the gaps of a recording.
    /// The reading used to be fitted with the line as it came and without
    /// it as it went, shrinking and growing back each time. The line's room
    /// is kept once it has shown, so the reading changes size once, however
    /// often the notice returns and whichever it is; a resize fits the
    /// reading afresh, and without a line gives the room back.
    #[test]
    fn a_notice_that_comes_and_goes_resizes_the_big_meter_once() {
        use dmm_lib::error::Error;
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for (w, h) in [(1000.0, 540.0), (454.0, 240.0)] {
                let case = format!("{mode:?} at {w}x{h}");
                let mut app = ac_volts_with(["59.951", "Hz"], ["16.680", "ms"]);
                app.big_meter_mode = mode;
                let ctx = crate::app::styled_context();
                ctx.enable_accesskit();
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let height = |app: &mut App, (w, h): (f32, f32)| {
                    let nodes = meter_nodes_on(&ctx, app, w, h);
                    if (w, h) == screen.size().into() {
                        assert_eq!(outside(&nodes, screen), [""; 0], "{case}");
                    }
                    label_exact(&nodes, " 118.16")
                        .expect("the value is drawn")
                        .height()
                };
                let alone = height(&mut app, (w, h));

                app.connection.last_error = Some(ConnectionIssue::of(Error::Timeout));
                let with_line = height(&mut app, (w, h));
                assert!(
                    with_line < alone,
                    "{case}: the reading made no room for the line: {alone} to {with_line}"
                );
                let checksum = Error::ChecksumMismatch {
                    expected: 0x01a3,
                    actual: 0x0003,
                };
                for (step, issue) in [
                    ("cleared", None),
                    ("back", Some(Error::Timeout)),
                    ("cleared again", None),
                    ("another notice", Some(checksum)),
                    ("cleared for good", None),
                ] {
                    app.connection.last_error = issue.map(ConnectionIssue::of);
                    assert_eq!(
                        height(&mut app, (w, h)),
                        with_line,
                        "{case}: the reading changed size, notice {step}"
                    );
                }

                height(&mut app, (w + 40.0, h + 20.0));
                let resized = height(&mut app, (w, h));
                assert!(
                    (resized - alone).abs() <= 2.0,
                    "{case}: a resize left the reading {resized} pt tall, from {alone}"
                );
            }
        }
    }

    /// A range step fits the reading again, and the first pass can close
    /// the fit on its own, raised: the line one character longer is within
    /// what a pass settles by. The frame on screen was drawn before the
    /// raise, with the line past the window's edge, and no other was asked
    /// for until the meter's next reading, seconds away on a slow range.
    /// Whenever the window goes idle, the frame it holds is inside it.
    #[test]
    fn the_frame_left_on_screen_after_a_range_step_is_in_the_window() {
        for (mode, w, h) in [
            (BigMeterMode::Full, 1390.0, 304.0),
            (BigMeterMode::Minimal, 1390.0, 157.0),
        ] {
            let case = format!("{mode:?} at {w}x{h}");
            let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
            app.big_meter_mode = mode;
            list_choices(
                &mut app,
                ["Capacitance", "Diode"],
                ["22\u{00B5}F", "220\u{00B5}F"],
            );
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            meter_nodes_on(&ctx, &mut app, w, h);

            app.last_measurement
                .as_mut()
                .expect("a reading")
                .range_label = "220\u{00B5}F".into();
            let mut frames = 0;
            let idle = loop {
                let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    let ctx = ui.ctx().clone();
                    app.show_window(ui, &ctx);
                });
                frames += 1;
                let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                if repaint > std::time::Duration::from_millis(100) {
                    break a11y(&out).0;
                }
                assert!(frames < 12, "{case}: the window never went idle");
            };
            assert!(shows_text(&idle, "220\u{00B5}F"), "{case}: the range");
            assert_eq!(
                outside(&idle, screen),
                [""; 0],
                "{case}: idle after {frames} frames"
            );
        }
    }

    /// Clear takes the reading off the screen and leaves the meter read.
    /// With no reading to keep still, the first missed read is waited for
    /// in the placeholder, which used to say "No reading" for a timeout
    /// first; in the big meter and with the meter alone.
    #[test]
    fn a_missed_read_with_no_reading_on_screen_is_waited_for_at_once() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal, BigMeterMode::Off] {
            let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
            app.big_meter_mode = mode;
            app.settings.set_shown(Panel::Graph, false);
            app.settings.set_shown(Panel::Recording, false);
            app.connection.has_read = true;
            app.clear_session();
            assert!(app.connection.has_read, "Clear forgot the meter answered");

            app.connection.waiting_timeouts = 1;
            let nodes = meter_nodes(&mut app, 1000.0, 540.0);
            assert!(
                shows_text(&nodes, "Waiting for meter"),
                "{mode:?}: the first missed read says nothing"
            );
        }
    }

    /// One missed read draws no line under the big meter's reading, which
    /// would shrink it and grow it back at every slow range change; the
    /// second in a row does.
    #[test]
    fn one_missed_read_draws_no_line_under_the_big_meter() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            let (w, h) = (1000.0, 540.0);
            let mut app = big_meter_app([" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"]);
            app.big_meter_mode = mode;
            app.connection.has_read = true;
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let settled = meter_nodes_on(&ctx, &mut app, w, h);
            let value = |nodes: &[(NodeId, Node)]| label_exact(nodes, " 15.070").expect("a value");

            app.connection.waiting_timeouts = 1;
            let missed = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(
                !shows_text(&missed, "Waiting for meter"),
                "{mode:?}: one missed read is on screen"
            );
            assert_eq!(
                value(&missed),
                value(&settled),
                "{mode:?}: the reading moved"
            );

            app.connection.waiting_timeouts = 2;
            let waiting = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(
                shows_text(&waiting, "Waiting for meter"),
                "{mode:?}: a second missed read says nothing"
            );
        }
    }

    /// A meter that misses one read is waited for under the reading's own
    /// size. The waiting notice used to re-open the fit as it arrived, after
    /// a single read timeout, and again as the next reading cleared it, so
    /// with both panels hidden the reading and all under it shrank and grew
    /// back at every missed read. The meter alone now takes the notice from
    /// the second read missed in a row, drawn and fitted together, so the
    /// statistics stay in the window; a meter that has yet to answer is
    /// waited for from the first, with no reading to keep still.
    #[test]
    fn one_missed_read_leaves_the_reading_alone_at_its_size() {
        for (w, h) in [(1000.0, 540.0), (600.0, 400.0)] {
            let mut app = crate::app::test_support::connected_to("ut61eplus");
            app.settings.set_shown(Panel::Graph, false);
            app.settings.set_shown(Panel::Recording, false);
            app.connection.has_read = true;
            show_reading(
                &mut app,
                [" 15.070", "\u{00B5}F", "Capacitance", "22\u{00B5}F"],
            );
            let ctx = crate::app::styled_context();
            ctx.enable_accesskit();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            meter_nodes_on(&ctx, &mut app, w, h);
            let frame = |app: &mut App| {
                headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    let ctx = ui.ctx().clone();
                    app.show_window(ui, &ctx);
                })
            };
            // Where the reading and the last line under it were drawn.
            let placed = |out: &egui::FullOutput| {
                let (nodes, _) = a11y(out);
                [" 15.070", "\u{03C3}"]
                    .map(|text| text_bounds(&nodes, text).unwrap_or_else(|| panic!("no {text:?}")))
            };
            let settled = placed(&frame(&mut app));

            app.connection.waiting_timeouts = 1;
            for n in 0..6 {
                let out = frame(&mut app);
                assert_eq!(
                    placed(&out),
                    settled,
                    "{w}x{h}: frame {n} after one missed read moved the window"
                );
                let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                assert!(
                    repaint > std::time::Duration::from_millis(100),
                    "{w}x{h}: frame {n} asked for another in {repaint:?}"
                );
            }

            app.connection.waiting_timeouts = 2;
            let waiting = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(shows_text(&waiting, "Waiting for meter"), "the notice");
            assert_eq!(outside(&waiting, screen), [""; 0], "{w}x{h}: waiting");

            app.connection.waiting_timeouts = 0;
            meter_nodes_on(&ctx, &mut app, w, h);
            app.connection.has_read = false;
            app.connection.waiting_timeouts = 1;
            let unanswered = meter_nodes_on(&ctx, &mut app, w, h);
            assert!(
                shows_text(&unanswered, "Waiting for meter"),
                "{w}x{h}: a meter that never answered is waited for unseen"
            );
        }
    }

    /// The waiting notice's dots move at every timeout under one notice
    /// kind, so the fit stays closed through them; and they change nothing
    /// the fit measures, so the grow guard has no frame to raise it to and
    /// asks for no repaint: the reading keeps one size and the app idles.
    #[test]
    fn the_waiting_dots_leave_a_closed_fit_alone() {
        let (w, h) = (1000.0, 540.0);
        let mut app = crate::app::test_support::connected_to("ut61eplus");
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        show_reading(&mut app, [" 118.26", "\u{03A9}", "\u{03A9}", "220\u{03A9}"]);
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        app.connection.waiting_timeouts = 1;
        let nodes = meter_nodes_on(&ctx, &mut app, w, h);
        assert!(shows_text(&nodes, "Waiting for meter"), "the notice");
        let fitted = |app: &App| (app.meter_fit.content_height, app.meter_fit.reading_ratios.w);
        let settled = fitted(&app);

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        for timeouts in 2..=9 {
            app.connection.waiting_timeouts = timeouts;
            let out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                let ctx = ui.ctx().clone();
                app.show_window(ui, &ctx);
            });
            assert_eq!(fitted(&app), settled, "timeout {timeouts} moved the fit");
            let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            assert!(
                repaint > std::time::Duration::from_millis(100),
                "timeout {timeouts}: the frame asked for another in {repaint:?}"
            );
        }
    }

    /// Where a frame drew every node that has bounds: what a still window
    /// must repeat from one frame to the next.
    fn drawn(out: &egui::FullOutput) -> Vec<(NodeId, egui::Rect)> {
        let (nodes, _) = a11y(out);
        nodes
            .iter()
            .filter_map(|(id, n)| Some((*id, to_rect(n.bounds()?))))
            .collect()
    }

    /// The big meter on a reading with a frequency and a period under it, as
    /// AC V shows them.
    fn with_two_sub_values() -> App {
        use dmm_lib::measurement::{AuxValue, MeasuredValue};
        let row = |label: &'static str, digits: &str, unit: &'static str| AuxValue {
            label: label.into(),
            value: MeasuredValue::Normal(digits.trim().parse().unwrap_or(0.0)),
            unit: unit.into(),
            display_raw: Some(digits.to_string()),
            elapsed_secs: None,
        };
        let mut app = big_meter_app([" 118.16", "V", "AC V Hz", "220V"]);
        app.last_measurement.as_mut().expect("a reading").aux_values = vec![
            row("Frequency", "59.951", "Hz"),
            row("Period", "16.680", "ms"),
        ];
        app
    }

    /// Resize one window through `sizes` and hold it at each: once the fit
    /// has had its passes, every further frame must draw what the one before
    /// drew and ask for no other. Returns the sizes that kept moving.
    fn sizes_that_never_settle(
        app: &mut App,
        sizes: impl Iterator<Item = (u16, u16)>,
    ) -> Vec<String> {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut moving = Vec::new();
        for (w, h) in sizes {
            let screen =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(f32::from(w), f32::from(h)));
            let mut frame = || {
                headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    let ctx = ui.ctx().clone();
                    app.show_window(ui, &ctx);
                })
            };
            // The fit's passes and its closing frame, then the frames the
            // grid and the layout take to follow it.
            for _ in 0..12 {
                frame();
            }
            let mut last = drawn(&frame());
            for n in 0..4 {
                let out = frame();
                let now = drawn(&out);
                let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                if now != last || repaint < std::time::Duration::from_millis(100) {
                    moving.push(format!(
                        "{w}x{h}: frame {n} {}, next frame in {repaint:?}, asked by {:?}",
                        if now == last { "still" } else { "moved" },
                        ctx.repaint_causes()
                    ));
                    break;
                }
                last = now;
            }
        }
        moving
    }

    /// The reported window: AC V with its frequency and period under the
    /// reading, the big meter 746 x 193, reached by a resize. The reading's
    /// size was worked out from the size drawn the frame before, and here
    /// that had no size it came back to: it changed every frame, for ever,
    /// and each frame's new grid asked for the next. A band of sizes around
    /// it, walked both ways as a dragged edge does.
    #[test]
    fn the_big_meter_with_sub_values_settles_at_every_size() {
        let mut app = with_two_sub_values();
        let band = (190..=198).step_by(2).flat_map(|h| {
            let widths: Vec<u16> = if h % 4 == 0 {
                (736..=756).collect()
            } else {
                (736..=756).rev().collect()
            };
            widths.into_iter().map(move |w| (w, h))
        });
        let walk = [(1200, 190), (746, 190), (746, 193)]
            .into_iter()
            .chain(band);
        let moving = sizes_that_never_settle(&mut app, walk);
        assert!(moving.is_empty(), "never settled:\n{}", moving.join("\n"));
    }

    #[test]
    fn the_big_meter_puts_the_connection_issue_in_the_readout() {
        for mode in [BigMeterMode::Full, BigMeterMode::Minimal] {
            for (w, h) in [(1920.0, 1280.0), (1920.0, 435.0), (400.0, 300.0)] {
                let case = format!("{mode:?} at {w}x{h}");
                let mut app = stalled_app(mode);
                let nodes = meter_nodes(&mut app, w, h);
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));

                let title = text_bounds(&nodes, "No response from meter")
                    .unwrap_or_else(|| panic!("{case}: the issue never reached the readout"));
                assert!(
                    screen.contains_rect(title),
                    "{case}: the title {title:?} hangs out of {screen:?}"
                );
                assert!(
                    !shows_text(&nodes, BODY_PHRASE),
                    "{case}: the steps were drawn under a window-filling reading"
                );
                let hint = text_bounds(&nodes, "for details")
                    .unwrap_or_else(|| panic!("{case}: nothing says how to reach the steps"));
                assert!(
                    screen.contains_rect(hint),
                    "{case}: the hint {hint:?} hangs out of {screen:?}"
                );
            }
        }
    }

    /// With the big meter off, the readout and the help below it are exactly
    /// what they always were — the placeholder says "No reading" and the
    /// steps are on screen, not hidden behind a hover. Both layouts that keep
    /// the help: the reading column, and the meter-only branch the hidden
    /// panels also lead to.
    #[test]
    fn the_normal_layout_still_draws_the_whole_help() {
        let mut app = stalled_app(BigMeterMode::Off);
        let column = frame_nodes(&mut app, 1000.0, 700.0, |app, ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                app.show_column(ui, 0, crate::app::layout::SIDE_COLUMN);
            });
        });

        // The case the meter-only branch also serves: both panels hidden.
        app.settings.set_shown(Panel::Graph, false);
        app.settings.set_shown(Panel::Recording, false);
        let meter = meter_nodes(&mut app, 1000.0, 700.0);

        for (name, nodes) in [("the reading column", column), ("the big meter off", meter)] {
            assert!(
                shows_text(&nodes, "No reading"),
                "{name}: the readout stopped saying \"No reading\""
            );
            assert!(
                shows_text(&nodes, "No response from meter"),
                "{name}: the help lost its title"
            );
            assert!(
                shows_text(&nodes, BODY_PHRASE),
                "{name}: the help lost its steps"
            );
        }
    }

    /// Settings' **Shortcuts** row opens the help on its editor, and the
    /// row's button has the focus again once Esc closes it.
    #[test]
    fn the_settings_row_opens_the_shortcut_editor_and_gets_focus_back() {
        const BUTTON: &str = "Customize keyboard shortcuts";
        // No connect attempt: its outcome would change the screen between
        // the frame the click is aimed on and the click. On a release
        // version, What's New would open over Settings and take the click.
        let settings = Settings {
            auto_connect: false,
            last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        app.settings_open = true;
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            headless_frame(&ctx, Some(screen), None, events, |ui| {
                eframe::App::ui(app, ui, &mut frame)
            })
        };
        let settle =
            |app: &mut App, run: &mut dyn FnMut(&mut App, Vec<egui::Event>) -> egui::FullOutput| {
                let mut out = run(app, vec![]);
                for _ in 0..4 {
                    out = run(app, vec![]);
                }
                out
            };
        let focused = |out: &egui::FullOutput| {
            let (nodes, focus) = a11y(out);
            let focus = focus?;
            nodes
                .into_iter()
                .find(|(id, _)| *id == focus)
                .and_then(|(_, n)| n.label().map(str::to_string))
        };

        let out = settle(&mut app, &mut run);
        let at = node_centre(&out, |l| l == BUTTON).expect("the Shortcuts row");
        for events in click_frames(at, egui::PointerButton::Primary) {
            run(&mut app, events);
        }
        let out = settle(&mut app, &mut run);
        assert!(
            app.shortcut_help.open && app.shortcut_help.editor.is_some(),
            "the editor is open"
        );
        assert_eq!(focused(&out).as_deref(), Some("Done"));

        run(
            &mut app,
            crate::app::test_support::key_tap(egui::Key::Escape),
        );
        let out = settle(&mut app, &mut run);
        assert!(!app.shortcut_help.open, "Esc closed the help");
        assert_eq!(focused(&out).as_deref(), Some(BUTTON));
    }

    /// Settings closed by its key from one of its rows gives the focus
    /// back to what had it when Settings opened, or to the gear when
    /// nothing had; a click on a row is not needed to lose it.
    #[test]
    fn settings_closed_by_its_key_gives_the_focus_back() {
        use crate::app::test_support::{key_tap, key_tap_with};
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let focused = |out: &egui::FullOutput| {
            let (nodes, focus) = a11y(out);
            let focus = focus?;
            nodes
                .into_iter()
                .find(|(id, _)| *id == focus)
                .and_then(|(_, n)| n.label().map(str::to_string))
        };
        let ctrl_comma = || key_tap_with(egui::Key::Comma, egui::Modifiers::COMMAND);
        for tab_first in [true, false] {
            // No connect attempt: one still running when Tab lands shows
            // Cancel, and the same button reads Connect once it fails.
            let settings = Settings {
                auto_connect: false,
                ..Settings::default()
            };
            let mut app = App::from_settings(settings, dmm_lib::Clock::real());
            let mut run = |app: &mut App, events: Vec<egui::Event>| {
                let mut out = headless_frame(&ctx, Some(screen), None, events, |ui| {
                    eframe::App::ui(app, ui, &mut frame)
                });
                for _ in 0..3 {
                    out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                        eframe::App::ui(app, ui, &mut frame)
                    });
                }
                out
            };
            ctx.memory_mut(|m| m.stop_text_input());
            let mut out = run(&mut app, vec![]);
            if tab_first {
                out = run(&mut app, key_tap(egui::Key::Tab));
            }
            let before = focused(&out);
            assert_eq!(before.is_some(), tab_first);
            run(&mut app, ctrl_comma());
            assert!(app.settings_open);
            let mut tabs = 0;
            while focused(&out).as_deref() != Some("Compact") {
                tabs += 1;
                assert!(tabs < 80, "Tab never reached the Density row");
                out = run(&mut app, key_tap(egui::Key::Tab));
            }
            let out = run(&mut app, ctrl_comma());
            assert!(!app.settings_open);
            let expected = before.unwrap_or_else(|| "Settings".to_string());
            assert_eq!(focused(&out), Some(expected), "tab first: {tab_first}");
        }
    }

    /// Esc closes Settings, but a list open in it, a text field and a
    /// dialog over it take the key first, and Android's Back is the same
    /// key.
    #[test]
    fn esc_closes_settings_after_what_is_nearer() {
        use crate::app::test_support::key_tap;
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let settings = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            headless_frame(&ctx, Some(screen), None, events, |ui| {
                eframe::App::ui(app, ui, &mut frame)
            });
            headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                eframe::App::ui(app, ui, &mut frame)
            })
        };
        let gear_open = |out: &egui::FullOutput| {
            let (nodes, _) = a11y(out);
            nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Settings"))
                .and_then(|(_, n)| n.is_expanded())
        };
        let esc = || key_tap(egui::Key::Escape);
        assert_eq!(gear_open(&run(&mut app, vec![])), Some(false));
        app.settings_open = true;
        assert_eq!(gear_open(&run(&mut app, vec![])), Some(true));

        let list = egui::Id::unique("a list open in the panel");
        egui::Popup::open_id(&ctx, list);
        run(&mut app, esc());
        assert!(app.settings_open, "Esc was the open list's");
        egui::Popup::close_all(&ctx);

        app.typing_last_frame = true;
        run(&mut app, esc());
        assert!(app.settings_open, "Esc was the text field's");

        app.shortcut_help.open = true;
        run(&mut app, vec![]);
        run(&mut app, esc());
        assert!(!app.shortcut_help.open && app.settings_open);
        run(&mut app, vec![]);

        // The edge swipe that is Back: a touch that ends without a release.
        let at = egui::pos2(2.0, 500.0);
        let press = egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(at), press]);
        run(&mut app, esc());
        assert!(app.settings_open, "Esc was the drag's");
        run(&mut app, vec![egui::Event::PointerGone]);

        let mut back = key_tap(egui::Key::BrowserBack);
        run(&mut app, back.clone());
        assert!(app.settings_open, "a desktop's browser key is no Esc");
        assert!(top_bar::back_as_escape(&mut back, &mut false));
        app.back_pressed = true;
        run(&mut app, back);
        assert!(!app.settings_open && !app.back_pressed);
    }

    /// Esc closing Settings gives the focus back from one of its rows and
    /// to the gear that had it, and to nothing else: Space would press the
    /// gear. A held Esc's repeats close nothing.
    #[test]
    fn esc_returns_only_the_focus_settings_had() {
        use crate::app::test_support::key_tap;
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1000.0));
        let settings = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            let mut out = headless_frame(&ctx, Some(screen), None, events, |ui| {
                eframe::App::ui(app, ui, &mut frame)
            });
            for _ in 0..3 {
                out = headless_frame(&ctx, Some(screen), None, vec![], |ui| {
                    eframe::App::ui(app, ui, &mut frame)
                });
            }
            out
        };
        for (on, after) in [
            (Some("Compact"), Some("Settings")),
            (Some("Settings"), Some("Settings")),
            (Some("Connect"), None),
            (None, None),
        ] {
            app.settings_open = true;
            app.settings_focus = SettingsFocus::default();
            ctx.memory_mut(|m| m.stop_text_input());
            let mut out = run(&mut app, vec![]);
            let mut tabs = 0;
            while on.is_some() && focused_label(&out).as_deref() != on {
                tabs += 1;
                assert!(tabs < 120, "Tab never reached {on:?}");
                out = run(&mut app, key_tap(egui::Key::Tab));
            }
            // egui tells a repeat by the key being down already.
            let press = key_tap(egui::Key::Escape).remove(0);
            let out = run(&mut app, vec![press.clone()]);
            assert!(!app.settings_open, "{on:?}");
            assert_eq!(focused_label(&out).as_deref(), after, "from {on:?}");
            app.settings_open = true;
            run(&mut app, vec![press]);
            assert!(app.settings_open, "a repeat closed it");
            run(&mut app, key_tap(egui::Key::Escape).split_off(1));
        }
    }

    /// The label of the AccessKit node with the focus.
    fn focused_label(out: &egui::FullOutput) -> Option<String> {
        let (nodes, focus) = a11y(out);
        let focus = focus?;
        nodes
            .into_iter()
            .find(|(id, _)| *id == focus)
            .and_then(|(_, n)| n.label().map(str::to_string))
    }

    /// Back leaves the app once it has nothing to close; Esc never does.
    #[test]
    fn back_leaves_the_app_when_nothing_is_open() {
        use crate::app::test_support::key_tap;
        let ctx = crate::app::styled_context();
        let mut app = App::from_settings(Settings::default(), dmm_lib::Clock::real());
        let leaves = |app: &mut App, back: bool| {
            app.back_pressed = back;
            let mut leave = false;
            headless_frame(&ctx, None, None, key_tap(egui::Key::Escape), |ui| {
                leave |= app.handle_escape(ui.ctx());
            });
            leave
        };
        assert!(leaves(&mut app, true));
        assert!(!leaves(&mut app, false), "Esc");
        app.settings_open = true;
        assert!(!leaves(&mut app, true), "it closed Settings");
        assert!(!app.settings_open);
        app.typing_last_frame = true;
        assert!(!leaves(&mut app, true), "it left the text field");
    }

    /// Back acts when it is let go, once however long it was held, and not
    /// when the window lost the focus under the press.
    #[test]
    fn back_acts_on_its_release() {
        use crate::app::test_support::key_tap;
        let tap = key_tap(egui::Key::BrowserBack);
        let (press, release) = (&tap[0], &tap[1]);
        let mut down = false;
        let mut back = |events: &[&egui::Event]| {
            let mut events: Vec<_> = events.iter().copied().cloned().collect();
            let back = top_bar::back_as_escape(&mut events, &mut down);
            (back, events.len())
        };
        assert_eq!(back(&[press]), (false, 0));
        assert_eq!(back(&[press, press]), (false, 0), "repeats");
        assert_eq!(back(&[release]), (true, 2), "Esc down and up");
        assert_eq!(back(&[release]), (false, 0), "no press of ours");
        let unfocused = egui::Event::WindowFocused(false);
        assert_eq!(back(&[press, &unfocused, release]), (false, 1));
    }

    /// `--mock-mode` saves the mode's label for the session, which the
    /// Settings row matches on, whatever alias was typed, and keeps the
    /// file's own value to save back.
    #[test]
    fn a_mock_mode_alias_is_kept_as_its_label() {
        let mode: dmm_lib::mock::MockMode = "temp_dual".parse().unwrap();
        let mut settings = Settings::default();
        settings.shared.mock_mode = "saved".to_string();
        let app = App::from_cli(
            settings,
            crate::CliOverrides {
                mock_mode: Some(mode),
                ..crate::CliOverrides::none()
            },
        );
        assert_eq!(app.settings.shared.mock_mode, mode.label());
        assert_ne!(mode.label(), "temp_dual", "an alias, not the label");
        assert_eq!(app.settings.overrides.mock_mode.as_deref(), Some("saved"));
    }

    /// The viewport commands the first frame of an app on `settings`
    /// sends, and the app after it. On the simulated meter, so an
    /// auto-connect opens no cable, and with What's New already seen.
    fn first_frame(
        settings: Settings,
        cli: crate::CliOverrides,
        on_wayland: bool,
    ) -> (Vec<egui::ViewportCommand>, App) {
        let settings = Settings {
            last_seen_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            ..settings
        };
        let mut app = App::from_cli(settings, cli);
        app.settings.shared.device_family = "mock".to_string();
        app.on_wayland = on_wayland;
        let ctx = crate::app::styled_context();
        let out = crate::app::test_support::headless_run(&ctx, Default::default(), |ui| {
            app.on_first_frame(ui.ctx());
        });
        let commands = out
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default();
        (commands, app)
    }

    /// The window is put on top and maximized as the settings say, on top
    /// only where the system lets an app ask.
    #[test]
    fn the_first_frame_restores_the_window() {
        let no_connect = Settings {
            auto_connect: false,
            ..Settings::default()
        };
        let on_top = egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop);
        let maximized = egui::ViewportCommand::Maximized(true);
        let (plain, _) = first_frame(no_connect.clone(), crate::CliOverrides::none(), false);
        assert!(
            !plain.contains(&on_top) && !plain.contains(&maximized),
            "{plain:?}"
        );

        let both = Settings {
            always_on_top: true,
            window_maximized: true,
            ..no_connect
        };
        let (x11, _) = first_frame(both.clone(), crate::CliOverrides::none(), false);
        assert!(x11.contains(&on_top) && x11.contains(&maximized), "{x11:?}");
        let (wayland, _) = first_frame(both, crate::CliOverrides::none(), true);
        assert!(!wayland.contains(&on_top), "{wayland:?}");
        assert!(wayland.contains(&maximized), "{wayland:?}");
    }

    /// `--import` makes the file the session: no meter is opened beside
    /// it, even with auto-connect on. Without it, auto-connect connects.
    #[test]
    fn an_import_on_the_command_line_beats_auto_connect() {
        let dir = tempfile::tempdir().unwrap();
        let import = crate::CliOverrides {
            import: Some(dir.path().join("bench.csv")),
            ..crate::CliOverrides::none()
        };
        let (_, app) = first_frame(Settings::default(), import, false);
        assert!(app.settings.auto_connect);
        assert!(app.source.import_job.is_some());
        assert!(app.source.cli_import.is_none(), "taken");
        assert_eq!(app.connection.state, ConnectionState::Disconnected);

        let (_, mut app) = first_frame(Settings::default(), crate::CliOverrides::none(), false);
        assert!(app.source.import_job.is_none());
        assert_ne!(app.connection.state, ConnectionState::Disconnected);
        app.disconnect();
    }
}
