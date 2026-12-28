//! Application keyboard shortcuts: the binding table, its handler, and the
//! rows the help modal shows.
//!
//! `BINDINGS` holds the default keys, and the [`Keymap`] built from it and
//! from the keys the user saved is the single source of truth.
//! `handle_keyboard_shortcuts` walks it to dispatch key presses, `help_rows`
//! and `graph_help_rows` render the same shortcuts into the help modal's
//! "General" and graph-key grids, and every hover that names a key
//! reads it here, so a binding cannot be added, moved or retired in one
//! place and forgotten in another.
//!
//! The graph's keys are rows like any other: a press becomes a
//! [`GraphAction`] the graph acts on when it is drawn, and the graph is
//! handed the keys' text for its hovers ([`graph_key_text`]).

mod chord;
mod edit;
pub(super) mod editor;
pub(super) mod global_keys;
pub(super) mod help;
pub(super) mod key_layout;
mod keymap;
mod places;

use std::borrow::Cow;

pub(super) use chord::{BoundKey, Chord, SideButton, Trigger, Unbindable};
pub(super) use edit::{assign, remove, reset, reset_all};
use global_keys::Picked;
pub(super) use keymap::Keymap;

use places::Labels;

use crate::graph::{GraphAction, KeyText};
use crate::l10n::key_name;
use dmm_shared::export::Rows;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{self, Key, Modifiers};

use super::controls::meter_buttons::{Buttons, MeterAction, is_shared};
use super::export::ExportFormat;
use super::toast::Toast;
use super::{App, BigMeterMode, ConnectionState};

/// What a key press does, independent of the keys bound to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shortcut {
    ConnectToggle,
    Quit,
    ClearSession,
    ToggleRecording,
    CycleBigMeter,
    ToggleSettings,
    ToggleAlwaysOnTop,
    ToggleDecorations,
    /// One of the files Export… writes. All but the CSV have no key until
    /// the user gives them one.
    Export(ExportFormat),
    ImportFile,
    ToggleFullscreen,
    Minimize,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Close,
    TogglePause,
    ToggleHelp,
    AddMarker,
    AddMarkerAndNote,
    /// One of the graph's keys: the graph acts on it when it is drawn.
    Graph(GraphAction),
    /// One of the meter's buttons, which has no key until the user gives it
    /// one.
    Meter(MeterAction),
}

/// What a focused widget keeps of a shortcut's typing chords
/// ([`Chord::types`]). A chord that types nothing is never yielded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Yield {
    /// The key belongs to whatever holds the keyboard: Space has to press
    /// the focused button rather than also toggling pause, and the arrows
    /// have to drive the focused widget rather than panning the graph.
    AnyWidget,
    /// Only a text field would type the key. A focused button has no use for
    /// a letter: blocking N there would swallow the press after Tab moved
    /// on from a note, and blocking the graph's letters would silence them
    /// after a click on a toolbar chip, which leaves the focus on it.
    TextField,
}

/// The machines a binding applies to.
///
/// Window keys are the one place the platforms disagree outright: `F11` is
/// Show Desktop on macOS and fullscreen everywhere else, and the macOS
/// fullscreen chord collapses to a plain `Ctrl+F` on Linux and Windows
/// (`Modifiers::COMMAND` *is* Ctrl there). Neither can simply be bound
/// everywhere, so a binding says where it is live.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Os {
    Any,
    Mac,
    NotMac,
}

impl Os {
    fn applies(self, is_mac: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Mac => is_mac,
            Self::NotMac => !is_mac,
        }
    }
}

/// One key combination and the shortcut it triggers: a row of the default
/// table, or of the [`Keymap`] in force. `key` is what is pressed, which
/// in the keymap may be a side button of the mouse.
#[derive(Clone, Copy)]
struct Binding {
    modifiers: Modifiers,
    key: Trigger,
    shortcut: Shortcut,
    os: Os,
}

impl Binding {
    /// `chord` for `shortcut`, on every system: a key the settings give.
    const fn any(chord: Chord, shortcut: Shortcut) -> Self {
        Self {
            modifiers: chord.modifiers,
            key: chord.trigger,
            shortcut,
            os: Os::Any,
        }
    }

    const fn chord(&self) -> Chord {
        Chord {
            modifiers: self.modifiers,
            trigger: self.key,
        }
    }
}

/// A bare graph key, its row no different from its neighbours'.
const fn graph_key(key: Key, action: GraphAction) -> Binding {
    graph_chord(Modifiers::NONE, key, action)
}

/// A graph key pressed with `modifiers` held.
const fn graph_chord(modifiers: Modifiers, key: Key, action: GraphAction) -> Binding {
    Binding {
        modifiers,
        key: Trigger::Key(key),
        shortcut: Shortcut::Graph(action),
        os: Os::Any,
    }
}

/// macOS fullscreen: `Ctrl+Cmd+F`.
///
/// `MAC_CMD` rather than `COMMAND` on purpose. `consume_key` matches with
/// `Modifiers::matches_logically`, whose `mac_cmd` branch demands the real ⌘
/// key and an exact `ctrl` match — so this fires on `Ctrl+Cmd+F` and on
/// nothing else. `mac_cmd` is a flag egui-winit only ever sets on macOS;
/// elsewhere it is ours for the Super key ([`mark_presses_with_super`]), so
/// the `Os` filter is what keeps the chord a Mac's.
/// `CTRL | COMMAND` would take a bare `Ctrl+F` on Linux and Windows.
const MAC_FULLSCREEN: Modifiers = Modifiers::CTRL.plus(Modifiers::MAC_CMD);

/// Which key does what until the user says otherwise: the defaults the
/// [`Keymap`] starts from. A shortcut's first row here is the one its label
/// names, and the order of the rows is the order a key saved for two actions is
/// settled in; the handler walks them most specific first
/// ([`Keymap::tried`]), and the help modal reads in an order of its own —
/// see `Shortcut::HELP_ORDER`.
const BINDINGS: &[Binding] = &[
    // --- macOS window chords ---
    // Both patterns are the more specific of their kind, and a ⌘ press sets
    // `command` as well as `mac_cmd`, so a Command binding on the same key
    // would swallow these if it were tried first.
    Binding {
        modifiers: MAC_FULLSCREEN,
        key: Trigger::Key(Key::F),
        shortcut: Shortcut::ToggleFullscreen,
        os: Os::Mac,
    },
    Binding {
        modifiers: Modifiers::MAC_CMD,
        key: Trigger::Key(Key::M),
        shortcut: Shortcut::Minimize,
        os: Os::Mac,
    },
    // --- Ctrl shortcuts ---
    // Not a Ctrl+C chord: egui-winit turns Ctrl+C (Shift held or not),
    // Ctrl+X and Ctrl+V into clipboard events before egui sees a key, so no
    // binding on them can ever fire. Ctrl+O also stays clear of TextEdit's
    // Ctrl+H/K/U/W and Ctrl+Z/Y — Ctrl+W is bound below, but only takes the
    // key when no text field has focus.
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::O),
        shortcut: Shortcut::ConnectToggle,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Q),
        shortcut: Shortcut::Quit,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::L),
        shortcut: Shortcut::ClearSession,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::R),
        shortcut: Shortcut::ToggleRecording,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::B),
        shortcut: Shortcut::CycleBigMeter,
        os: Os::Any,
    },
    // Cmd+, is the Mac's settings key, and Ctrl+, many apps' elsewhere.
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Comma),
        shortcut: Shortcut::ToggleSettings,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::T),
        shortcut: Shortcut::ToggleAlwaysOnTop,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::D),
        shortcut: Shortcut::ToggleDecorations,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::E),
        shortcut: Shortcut::Export(ExportFormat::Csv(Rows::All)),
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::I),
        shortcut: Shortcut::ImportFile,
        os: Os::Any,
    },
    // Fires inside a note too: from one note, it moves on to the next marker.
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::N),
        shortcut: Shortcut::AddMarkerAndNote,
        os: Os::Any,
    },
    // Ctrl++ and Ctrl+= both zoom in: keyboards that need Shift for `+`
    // still report the logical `=`.
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Plus),
        shortcut: Shortcut::ZoomIn,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Equals),
        shortcut: Shortcut::ZoomIn,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Minus),
        shortcut: Shortcut::ZoomOut,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::Num0),
        shortcut: Shortcut::ZoomReset,
        os: Os::Any,
    },
    // The close key of every platform: it shuts the help modal if that is
    // what is open, and otherwise the window — which for a single-window
    // app is the way out. Escape closes the modal too, handled natively by
    // `egui::Modal::should_close()` inside `show_shortcut_help`, so only
    // Ctrl+W is bound here. The What's New window is a separate OS viewport
    // and handles its own close.
    Binding {
        modifiers: Modifiers::COMMAND,
        key: Trigger::Key(Key::W),
        shortcut: Shortcut::Close,
        os: Os::Any,
    },
    // --- Bare-key shortcuts ---
    // Space, `?` and N are a focused widget's first (`Shortcut::yields_to`);
    // the function keys are ours whatever has focus.
    Binding {
        modifiers: Modifiers::NONE,
        key: Trigger::Key(Key::Space),
        shortcut: Shortcut::TogglePause,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::NONE,
        key: Trigger::Key(Key::Questionmark),
        shortcut: Shortcut::ToggleHelp,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::NONE,
        key: Trigger::Key(Key::N),
        shortcut: Shortcut::AddMarker,
        os: Os::Any,
    },
    Binding {
        modifiers: Modifiers::NONE,
        key: Trigger::Key(Key::F1),
        shortcut: Shortcut::ToggleHelp,
        os: Os::Any,
    },
    // F11 is Show Desktop on macOS, where `Ctrl+Cmd+F` above does this.
    Binding {
        modifiers: Modifiers::NONE,
        key: Trigger::Key(Key::F11),
        shortcut: Shortcut::ToggleFullscreen,
        os: Os::NotMac,
    },
    // --- Graph keys ---
    // After the app's own bare keys: a press handled above — `?` opening the
    // help — is in force by the time these are tried.
    graph_key(Key::OpenBracket, GraphAction::WindowShorter),
    graph_key(Key::CloseBracket, GraphAction::WindowLonger),
    graph_key(Key::ArrowLeft, GraphAction::ScrollBack),
    graph_key(Key::ArrowRight, GraphAction::ScrollForward),
    graph_key(Key::Home, GraphAction::JumpToStart),
    graph_key(Key::End, GraphAction::JumpToLive),
    graph_key(Key::M, GraphAction::ToggleMean),
    graph_key(Key::X, GraphAction::ToggleEnvelope),
    graph_key(Key::H, GraphAction::ToggleHistogram),
    graph_key(Key::R, GraphAction::ToggleRefLines),
    graph_key(Key::T, GraphAction::ToggleTriggers),
    graph_key(Key::C, GraphAction::ToggleCursors),
    // The arrows that scroll, with Shift: a step to a place, not a distance.
    graph_chord(
        Modifiers::SHIFT,
        Key::ArrowLeft,
        GraphAction::PreviousMarker,
    ),
    graph_chord(Modifiers::SHIFT, Key::ArrowRight, GraphAction::NextMarker),
    // And with Ctrl, Cmd on macOS: a step to whatever is drawn next, of any
    // kind. The steps to one kind alone have no key until the user gives
    // them one (`Shortcut::keyless`).
    graph_chord(
        Modifiers::COMMAND,
        Key::ArrowLeft,
        GraphAction::PreviousEvent,
    ),
    graph_chord(Modifiers::COMMAND, Key::ArrowRight, GraphAction::NextEvent),
];

/// The graph's keys in the two groups the help and the editor list them
/// in, so that neither list grows past a glance: the keys that move the
/// view, and the keys that switch what is drawn over the trace.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum GraphKeys {
    Navigation,
    Overlays,
}

impl GraphKeys {
    pub(super) const ALL: [Self; 2] = [Self::Navigation, Self::Overlays];

    /// The group's grid of the help, in display order: an action a row, or
    /// a pair that reads as one.
    const fn help_order(self) -> &'static [&'static [GraphAction]] {
        match self {
            Self::Navigation => &[
                &[GraphAction::WindowShorter, GraphAction::WindowLonger],
                &[GraphAction::ScrollBack, GraphAction::ScrollForward],
                &[GraphAction::JumpToStart],
                &[GraphAction::JumpToLive],
                // A row each: the key column never wraps, and the two
                // chords side by side would be the widest cell of the help
                // by far.
                &[GraphAction::PreviousEvent],
                &[GraphAction::NextEvent],
                &[GraphAction::PreviousMarker],
                &[GraphAction::NextMarker],
                &[GraphAction::PreviousTrigger],
                &[GraphAction::NextTrigger],
                &[GraphAction::PreviousBreak],
                &[GraphAction::NextBreak],
                &[GraphAction::GoToCursorA],
                &[GraphAction::GoToCursorB],
            ],
            Self::Overlays => &[
                &[GraphAction::ToggleMean],
                &[GraphAction::ToggleEnvelope],
                &[GraphAction::ToggleHistogram],
                &[GraphAction::ToggleRefLines],
                &[GraphAction::ToggleTriggers],
                &[GraphAction::ToggleCursors],
            ],
        }
    }
}

impl Shortcut {
    /// Display order of the help modal's "General" grid.
    ///
    /// Reading order, not handler order: Pause sits next to Connect because
    /// that is the pair a user reaches for first, and Quit is last because
    /// it is the way out.
    const HELP_ORDER: &'static [Self] = &[
        Self::ConnectToggle,
        Self::TogglePause,
        Self::ClearSession,
        Self::ToggleRecording,
        Self::Export(ExportFormat::Csv(Rows::All)),
        Self::Export(ExportFormat::Json(Rows::All)),
        Self::Export(ExportFormat::Replay),
        Self::Export(ExportFormat::Csv(Rows::Marked)),
        Self::Export(ExportFormat::Json(Rows::Marked)),
        Self::ImportFile,
        Self::AddMarker,
        Self::AddMarkerAndNote,
        Self::CycleBigMeter,
        Self::ToggleSettings,
        Self::ToggleAlwaysOnTop,
        Self::ToggleDecorations,
        Self::ToggleFullscreen,
        Self::Minimize,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomReset,
        Self::Close,
        Self::Quit,
    ];

    /// The "General" rows of the editor, in the help's order: every action
    /// of the app's whose keys can change, the key that opens the help
    /// last, which the help itself has no row for. `android` as in
    /// [`Shortcut::help_row`].
    pub(super) fn editable_general(android: bool) -> impl Iterator<Item = Self> {
        Self::HELP_ORDER
            .iter()
            .copied()
            .chain([Self::ToggleHelp])
            .filter(|shortcut| !shortcut.is_fixed())
            .filter(move |shortcut| {
                !(android && matches!(shortcut, Self::ToggleAlwaysOnTop | Self::ToggleDecorations))
            })
    }

    /// One of the editor's two groups of graph rows, in the help's order.
    pub(super) fn editable_graph_of(keys: GraphKeys) -> impl Iterator<Item = Self> {
        keys.help_order()
            .iter()
            .flat_map(|row| row.iter())
            .map(|action| Self::Graph(*action))
    }

    /// Every graph row of the editor, group after group.
    pub(super) fn editable_graph() -> impl Iterator<Item = Self> {
        GraphKeys::ALL.into_iter().flat_map(Self::editable_graph_of)
    }

    /// What the editor calls this action: its row of the help, or one half
    /// of a row the help folds. `None` for a meter button, which is named
    /// by its meter ([`App::shortcut_label`]), and for a fixed action,
    /// which the editor does not list.
    fn label(self, l10n: &Localizer) -> Option<Cow<'_, str>> {
        Some(match self {
            Self::ConnectToggle => tr!(l10n, "shortcuts-connect"),
            Self::TogglePause => tr!(l10n, "shortcuts-pause"),
            Self::ClearSession => tr!(l10n, "shortcuts-clear"),
            Self::ToggleRecording => tr!(l10n, "shortcuts-record"),
            Self::CycleBigMeter => tr!(l10n, "shortcuts-big-meter"),
            Self::ToggleSettings => tr!(l10n, "shortcuts-settings"),
            Self::ToggleAlwaysOnTop => tr!(l10n, "shortcuts-always-on-top"),
            Self::ToggleDecorations => tr!(l10n, "shortcuts-decorations"),
            Self::Export(format) => match format {
                ExportFormat::Csv(Rows::All) => tr!(l10n, "shortcuts-export"),
                ExportFormat::Json(Rows::All) => tr!(l10n, "shortcuts-export-json"),
                ExportFormat::Replay => tr!(l10n, "shortcuts-export-replay"),
                ExportFormat::Csv(Rows::Marked) => tr!(l10n, "shortcuts-export-marked-csv"),
                ExportFormat::Json(Rows::Marked) => tr!(l10n, "shortcuts-export-marked-json"),
            },
            Self::ImportFile => tr!(l10n, "shortcuts-import"),
            Self::AddMarker => tr!(l10n, "shortcuts-add-marker"),
            Self::AddMarkerAndNote => tr!(l10n, "shortcuts-add-marker-note"),
            Self::ToggleFullscreen => tr!(l10n, "shortcuts-fullscreen"),
            Self::ToggleHelp => tr!(l10n, "shortcuts-edit-help"),
            Self::Graph(action) => match action {
                GraphAction::WindowShorter => tr!(l10n, "shortcuts-edit-graph-shorter"),
                GraphAction::WindowLonger => tr!(l10n, "shortcuts-edit-graph-longer"),
                GraphAction::ScrollBack => tr!(l10n, "shortcuts-edit-graph-back"),
                GraphAction::ScrollForward => tr!(l10n, "shortcuts-edit-graph-forward"),
                GraphAction::JumpToStart => tr!(l10n, "shortcuts-graph-start"),
                GraphAction::JumpToLive => tr!(l10n, "shortcuts-graph-live"),
                GraphAction::ToggleMean => tr!(l10n, "shortcuts-graph-mean"),
                GraphAction::ToggleEnvelope => tr!(l10n, "shortcuts-graph-band"),
                GraphAction::ToggleHistogram => tr!(l10n, "shortcuts-graph-histogram"),
                GraphAction::ToggleRefLines => tr!(l10n, "shortcuts-graph-reference"),
                GraphAction::ToggleTriggers => tr!(l10n, "shortcuts-graph-triggers"),
                GraphAction::ToggleCursors => tr!(l10n, "shortcuts-graph-cursors"),
                GraphAction::PreviousMarker => tr!(l10n, "shortcuts-graph-marker-previous"),
                GraphAction::NextMarker => tr!(l10n, "shortcuts-graph-marker-next"),
                GraphAction::PreviousEvent => tr!(l10n, "shortcuts-graph-event-previous"),
                GraphAction::NextEvent => tr!(l10n, "shortcuts-graph-event-next"),
                GraphAction::PreviousTrigger => tr!(l10n, "shortcuts-graph-trigger-previous"),
                GraphAction::NextTrigger => tr!(l10n, "shortcuts-graph-trigger-next"),
                GraphAction::PreviousBreak => tr!(l10n, "shortcuts-graph-break-previous"),
                GraphAction::NextBreak => tr!(l10n, "shortcuts-graph-break-next"),
                GraphAction::GoToCursorA => tr!(l10n, "shortcuts-graph-cursor-a"),
                GraphAction::GoToCursorB => tr!(l10n, "shortcuts-graph-cursor-b"),
            },
            Self::Meter(_)
            | Self::Minimize
            | Self::ZoomIn
            | Self::ZoomOut
            | Self::ZoomReset
            | Self::Close
            | Self::Quit => return None,
        })
    }

    /// Who a typing chord of `key` bound to this is left to while a widget
    /// has focus. A key widgets use (Space presses a button, the arrows and
    /// the page keys drive a slider, a list or a scroller) is any widget's,
    /// whatever it is bound to; otherwise only a text field's by default,
    /// so that no bare key ever both types into a note and fires.
    fn yields_to(self, key: Option<Key>) -> Yield {
        let widgets_use = key.is_some_and(|key| {
            matches!(
                key,
                Key::Space
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End
                    | Key::PageUp
                    | Key::PageDown
            )
        });
        match self {
            _ if widgets_use => Yield::AnyWidget,
            Self::TogglePause | Self::ToggleHelp => Yield::AnyWidget,
            _ => Yield::TextField,
        }
    }

    /// Row in the help grid: `(keys, action, inert)`; `None` for a binding
    /// folded into another row and an action the help does not list yet
    /// ([`Keymap::lists`]). `inert` marks a key that does nothing in
    /// this session, so the modal can grey the row as well as say so.
    ///
    /// `on_wayland` marks the one key the compositor makes inert. `android`
    /// leaves out the keys with nothing to act on there: the app is the
    /// screen, with no window to keep on top, undress, close or quit.
    fn help_row<'a>(
        self,
        keymap: &Keymap,
        ctx: &egui::Context,
        l10n: &'a Localizer,
        on_wayland: bool,
        android: bool,
    ) -> Option<(String, Cow<'a, str>, bool)> {
        if !keymap.lists(self) {
            return None;
        }
        let action = match self {
            Self::ToggleAlwaysOnTop | Self::ToggleDecorations | Self::Close | Self::Quit
                if android =>
            {
                return None;
            }
            Self::ConnectToggle => tr!(l10n, "shortcuts-connect"),
            Self::TogglePause => tr!(l10n, "shortcuts-pause"),
            Self::ClearSession => tr!(l10n, "shortcuts-clear"),
            Self::ToggleRecording => tr!(l10n, "shortcuts-record"),
            Self::CycleBigMeter => tr!(l10n, "shortcuts-big-meter"),
            Self::ToggleSettings => tr!(l10n, "shortcuts-settings"),
            // Same explanation as the settings caption and the toast, so
            // the three surfaces read alike — a test pins the English tail
            // to the toast's.
            Self::ToggleAlwaysOnTop if on_wayland => tr!(l10n, "shortcuts-always-on-top-wayland"),
            Self::ToggleAlwaysOnTop => tr!(l10n, "shortcuts-always-on-top"),
            Self::ToggleDecorations => tr!(l10n, "shortcuts-decorations"),
            Self::Export(_) => self.label(l10n)?,
            Self::ImportFile => tr!(l10n, "shortcuts-import"),
            Self::AddMarker => tr!(l10n, "shortcuts-add-marker"),
            Self::AddMarkerAndNote => tr!(l10n, "shortcuts-add-marker-note"),
            Self::ToggleFullscreen => tr!(l10n, "shortcuts-fullscreen"),
            // macOS only: elsewhere the title bar's own button is the way to
            // minimise, and a row for a key that does nothing would mislead.
            Self::Minimize if !ctx.os().is_mac() => return None,
            Self::Minimize => tr!(l10n, "shortcuts-minimize"),
            Self::ZoomIn => tr!(l10n, "shortcuts-zoom"),
            // Folded into the row above.
            Self::ZoomOut => return None,
            Self::ZoomReset => tr!(l10n, "shortcuts-zoom-reset"),
            // Ctrl+W with the help closed quits, which the Quit row says.
            Self::Close => tr!(l10n, "shortcuts-close-help"),
            Self::Quit => tr!(l10n, "shortcuts-quit"),
            // Not listed: the grid it opens *is* the documentation, and the
            // toolbar's `?` button spells the key out in its tooltip.
            Self::ToggleHelp => return None,
            // The graph grids': `graph_help_rows_of`.
            Self::Graph(_) => return None,
            // Listed after these rows while it has a key: `meter_help_rows`.
            Self::Meter(_) => return None,
        };
        let key = keymap.help_keys_of(self, ctx, l10n);
        let inert = on_wayland && self == Self::ToggleAlwaysOnTop;
        Some((key, action, inert))
    }
}

impl Keymap {
    /// Whether the help has a row for `shortcut`: an action with no default
    /// key has one once the user gives it a key. Unbound it is the editor's
    /// to offer, not the help's to list. An action whose default key the
    /// user took away keeps its row, which says so.
    fn lists(&self, shortcut: Shortcut) -> bool {
        shortcut.has_default() || self.of(shortcut).next().is_some()
    }

    /// The key that triggers `shortcut`, as this machine renders it — for
    /// every tooltip that names a shortcut. The first of its keys; empty
    /// when the user left it none, and `tr_keys!` then adds no hint.
    ///
    /// Rendered from the bindings by [`shortcut_text`], not spelled out: a
    /// rebinding reaches the labels, and the bindings use
    /// `Modifiers::COMMAND`, which is Cmd on macOS, so a literal "Ctrl+O"
    /// would name a key macOS users don't have.
    pub(super) fn keys(&self, shortcut: Shortcut, ctx: &egui::Context, l10n: &Localizer) -> String {
        // The first row this machine answers to (F11 or the macOS chord for
        // fullscreen, `?` before F1), else, for a fixed key, the first row
        // anywhere: Minimize still names its key off macOS.
        let first = |shortcut: Shortcut| {
            self.of(shortcut)
                .next()
                .or_else(|| {
                    BINDINGS
                        .iter()
                        .find(|b| b.shortcut == shortcut && shortcut.is_fixed())
                })
                .map_or_else(String::new, |b| {
                    self.written(ctx, l10n, self.bound(b.chord()))
                })
        };
        match shortcut {
            // One pair, named together.
            Shortcut::ZoomIn | Shortcut::ZoomOut => format!(
                "{}{}/{}",
                command_prefix(ctx, l10n),
                tr!(l10n, "shortcuts-key-plus"),
                tr!(l10n, "shortcuts-key-minus")
            ),
            // Escape is egui's own (`Modal::should_close`), so it has no
            // binding to render — only the Ctrl+W half comes from the table.
            Shortcut::Close => format!(
                "{} / {}",
                tr!(l10n, "shortcuts-key-escape"),
                first(Shortcut::Close)
            ),
            // Ctrl+W with the help closed quits too.
            Shortcut::Quit => format!("{} / {}", first(Shortcut::Quit), first(Shortcut::Close)),
            _ => first(shortcut),
        }
    }

    /// Every key of `shortcut` joined with ` / `, for its row of the help,
    /// which is where a second key is found, a global key under its mark; `shortcuts-no-key`, in words,
    /// when it has none: a dash there read as the dash key. The grid draws
    /// those words apart from the keys (`help_section`).
    /// The rows composed by hand ([`Keymap::keys`]) are of fixed keys.
    fn help_keys_of(&self, shortcut: Shortcut, ctx: &egui::Context, l10n: &Localizer) -> String {
        if shortcut.is_fixed() {
            return self.keys(shortcut, ctx, l10n);
        }
        let keys: Vec<_> = self
            .of(shortcut)
            .map(|b| {
                let key = self.written(ctx, l10n, self.bound(b.chord()));
                if self.is_global(b.chord()) {
                    global_keys::marked(&key)
                } else {
                    key
                }
            })
            .collect();
        if keys.is_empty() {
            tr!(l10n, "shortcuts-no-key").into_owned()
        } else {
            keys.join(" / ")
        }
    }

    /// The key that works in the place of `key`, for the help and the
    /// hovers: the desktop's where it picked another ([`Picked::text`]),
    /// else by [`Keymap::render`]. The editor shows the two apart.
    fn written(&self, ctx: &egui::Context, l10n: &Localizer, key: BoundKey) -> String {
        self.picked_by_desktop(key)
            .map_or_else(|| self.render(ctx, l10n, key), |key| key.text(ctx, l10n))
    }

    /// `key` as this machine writes it: the one place a key becomes a
    /// label, for the editor's chips and what it says about a key, the
    /// help's rows and every hover that names a shortcut. Two keys are told
    /// apart by their chords, never by what this returns.
    ///
    /// By [`named`], but a key whose place on the keyboard is known
    /// ([`Keymap::place`]) as the layout in use prints the key there
    /// ([`Keymap::show_layout`]). AZERTY's `:` key pressed with Ctrl and
    /// Alt is `Ctrl+Alt+.` to egui, and `Ctrl+Alt+:` here; its `&` key is
    /// egui's `1`, `&` here, and `1` with Shift
    /// ([`places::Printed::label`]); and the default `[`, which nobody
    /// pressed, is the `^` key that answers to it. On a layout of another
    /// script a key keeps its Latin name.
    pub(super) fn render(&self, ctx: &egui::Context, l10n: &Localizer, key: BoundKey) -> String {
        let chord = key.chord;
        let Some(place) = self.place(key) else {
            return named(ctx, l10n, chord);
        };
        if self.layout().is_foreign() {
            return named(ctx, l10n, Chord::new(chord.modifiers, place));
        }
        let Some(there) = self.layout().at(place) else {
            return named(ctx, l10n, chord);
        };
        let (printed, folded) = there.label(chord.modifiers.shift);
        let modifiers = Modifiers {
            shift: chord.modifiers.shift && !folded,
            ..chord.modifiers
        };
        // By its name where the character is a key's own: a named key is
        // written in the window's language, and `-` as a word.
        match Key::from_name(printed.encode_utf8(&mut [0; 4])) {
            Some(key) => named(ctx, l10n, Chord::new(modifiers, key)),
            None => {
                let (mut text, _) = held_text(ctx, l10n, modifiers);
                text.push(printed);
                text
            }
        }
    }

    /// The help's first two keys, `?` and F1 until the user changes them,
    /// for the hover that names them both; either is empty when the help
    /// has fewer.
    pub(super) fn help_keys(&self, ctx: &egui::Context, l10n: &Localizer) -> (String, String) {
        let mut keys = self
            .of(Shortcut::ToggleHelp)
            .map(|b| self.written(ctx, l10n, self.bound(b.chord())));
        (
            keys.next().unwrap_or_default(),
            keys.next().unwrap_or_default(),
        )
    }
}

/// `chord` by the names of its keys, as [`shortcut_text`] writes them; a
/// side button of the mouse by its name, after the modifiers as that writes
/// them. What [`Keymap::render`] falls back on, and how a key the desktop
/// picked is written ([`Picked::text`]); nothing else calls it.
fn named(ctx: &egui::Context, l10n: &Localizer, chord: Chord) -> String {
    match chord.trigger {
        // A bare key is written as the keyboard prints it, and not by
        // `shortcut_text`: on macOS that draws an arrow as a glyph.
        Trigger::Key(key) if chord.modifiers.is_none() => printed_key(l10n, key).into_owned(),
        Trigger::Key(key) => shortcut_text(ctx, l10n, chord.modifiers, key),
        Trigger::Side(button) => {
            let (mut text, _) = held_text(ctx, l10n, chord.modifiers);
            text.push_str(&match button {
                SideButton::Back => tr!(l10n, "shortcuts-key-mouse-back"),
                SideButton::Forward => tr!(l10n, "shortcuts-key-mouse-forward"),
            });
            text
        }
        Trigger::Desktop(..) => tr!(l10n, "shortcuts-key-desktop").into_owned(),
    }
}

impl Picked {
    /// This key as the chips, the help and the hovers write it. By its name
    /// on any layout: the desktop names the key by what it types.
    pub(in crate::app) fn text(&self, ctx: &egui::Context, l10n: &Localizer) -> String {
        match self {
            Self::Key(chord) => named(ctx, l10n, *chord),
            Self::Words(words) => words.clone(),
        }
    }
}

/// `key` as the keyboard prints it: a named key in the window's language,
/// else its symbol — `[`, where egui's name is "OpenBracket" — else egui's
/// name for it. Never egui's arrow glyphs, which few fonts have.
fn printed_key(l10n: &Localizer, key: Key) -> Cow<'_, str> {
    key_name(l10n, key).unwrap_or(Cow::Borrowed(match key {
        Key::ArrowUp | Key::ArrowDown => key.name(),
        _ => key.symbol_or_name(),
    }))
}

/// The key of every graph action, for the graph's hovers.
pub(super) fn graph_key_text(keymap: &Keymap, ctx: &egui::Context, l10n: &Localizer) -> KeyText {
    KeyText::new(|action| keymap.keys(Shortcut::Graph(action), ctx, l10n))
}

/// Every graph row of the help, grid after grid.
#[cfg(test)]
pub(super) fn graph_help_rows<'a>(
    keymap: &'a Keymap,
    ctx: &'a egui::Context,
    l10n: &'a Localizer,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    GraphKeys::ALL
        .into_iter()
        .flat_map(move |keys| graph_help_rows_of(keymap, ctx, l10n, keys))
}

/// One of the two graph grids of the shortcut help modal, in display order.
pub(super) fn graph_help_rows_of<'a>(
    keymap: &Keymap,
    ctx: &egui::Context,
    l10n: &'a Localizer,
    group: GraphKeys,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    let keys =
        GraphAction::ALL.map(|action| keymap.help_keys_of(Shortcut::Graph(action), ctx, l10n));
    let shown: Vec<_> = group
        .help_order()
        .iter()
        .filter(|row| row.iter().any(|a| keymap.lists(Shortcut::Graph(*a))))
        .collect();
    shown.into_iter().map(move |row| {
        let key = row
            .iter()
            .map(|action| keys[*action as usize].as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        let action = match row[0] {
            GraphAction::WindowShorter | GraphAction::WindowLonger => {
                tr!(l10n, "shortcuts-graph-window")
            }
            GraphAction::ScrollBack | GraphAction::ScrollForward => {
                tr!(l10n, "shortcuts-graph-scroll")
            }
            GraphAction::JumpToStart => tr!(l10n, "shortcuts-graph-start"),
            GraphAction::JumpToLive => tr!(l10n, "shortcuts-graph-live"),
            GraphAction::ToggleMean => tr!(l10n, "shortcuts-graph-mean"),
            GraphAction::ToggleEnvelope => tr!(l10n, "shortcuts-graph-band"),
            GraphAction::ToggleHistogram => tr!(l10n, "shortcuts-graph-histogram"),
            GraphAction::ToggleRefLines => tr!(l10n, "shortcuts-graph-reference"),
            GraphAction::ToggleTriggers => tr!(l10n, "shortcuts-graph-triggers"),
            GraphAction::ToggleCursors => tr!(l10n, "shortcuts-graph-cursors"),
            GraphAction::PreviousMarker => tr!(l10n, "shortcuts-graph-marker-previous"),
            GraphAction::NextMarker => tr!(l10n, "shortcuts-graph-marker-next"),
            GraphAction::PreviousEvent => tr!(l10n, "shortcuts-graph-event-previous"),
            GraphAction::NextEvent => tr!(l10n, "shortcuts-graph-event-next"),
            GraphAction::PreviousTrigger => tr!(l10n, "shortcuts-graph-trigger-previous"),
            GraphAction::NextTrigger => tr!(l10n, "shortcuts-graph-trigger-next"),
            GraphAction::PreviousBreak => tr!(l10n, "shortcuts-graph-break-previous"),
            GraphAction::NextBreak => tr!(l10n, "shortcuts-graph-break-next"),
            GraphAction::GoToCursorA => tr!(l10n, "shortcuts-graph-cursor-a"),
            GraphAction::GoToCursorB => tr!(l10n, "shortcuts-graph-cursor-b"),
        };
        (key, action, false)
    })
}

/// `modifiers`+`key` as this machine writes a shortcut, in the window's
/// language: egui's own rendering (`Context::format_shortcut`), with the
/// modifier and key names it spells out in English looked up instead —
/// Ctrl, Shift, Alt, and the named keys of [`key_name`]. Where egui draws
/// symbols (`⌘`, `⇧` on a macOS whose font has them), the symbols stay.
pub(crate) fn shortcut_text(
    ctx: &egui::Context,
    l10n: &Localizer,
    modifiers: Modifiers,
    key: Key,
) -> String {
    let (mut text, symbols) = held_text(ctx, l10n, modifiers);
    let symbol = (key.symbol_or_name() != key.name()).then(|| key.symbol_or_name());
    match symbol.filter(|_| symbols) {
        Some(symbol) => text.push_str(symbol),
        None => text.push_str(&printed_key(l10n, key)),
    }
    text
}

/// `modifiers` as [`shortcut_text`] writes them ahead of a key, with what
/// joins them to it, and whether this machine draws symbols for them.
fn held_text(ctx: &egui::Context, l10n: &Localizer, modifiers: Modifiers) -> (String, bool) {
    let is_mac = ctx.os().is_mac();
    // egui draws symbols only on a macOS whose font has them: ask it how it
    // writes one shortcut, rather than guessing the font.
    let probe = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
    let symbols =
        ctx.format_shortcut(&probe) == probe.format(&egui::ModifierNames::SYMBOLS, is_mac);
    let (ctrl, shift, alt) = (
        tr!(l10n, "shortcuts-key-ctrl"),
        tr!(l10n, "shortcuts-key-shift"),
        tr!(l10n, "shortcuts-key-alt"),
    );
    let names = if symbols {
        egui::ModifierNames::SYMBOLS
    } else {
        egui::ModifierNames {
            ctrl: &ctrl,
            shift: &shift,
            alt: &alt,
            ..egui::ModifierNames::NAMES
        }
    };
    let mut text = names.format(&modifiers, is_mac);
    if !text.is_empty() {
        text.push_str(names.concat);
    }
    // The Super key, which egui has no name for off a Mac: ahead of the
    // rest, as Windows writes its own `Win+Shift+S`.
    if !is_mac && modifiers.mac_cmd {
        let name = if ctx.os() == egui::os::OperatingSystem::Windows {
            tr!(l10n, "shortcuts-key-win")
        } else {
            tr!(l10n, "shortcuts-key-super")
        };
        text.insert_str(0, names.concat);
        text.insert_str(0, &name);
    }
    (text, symbols)
}

/// `modifiers` alone, as this machine writes them in a shortcut: `Ctrl`,
/// `Cmd` or `⌘` for the command modifier, `Shift` or `⇧`. For a mouse
/// gesture's label, which names its modifier beside a word, not a key.
pub(crate) fn modifier_text(ctx: &egui::Context, l10n: &Localizer, modifiers: Modifiers) -> String {
    // `Key::Num0` renders as "0" both ways: trimming it, and the `+` that
    // joins spelled-out names, leaves the modifier.
    let mut formatted = shortcut_text(ctx, l10n, modifiers, Key::Num0);
    let len = formatted
        .trim_end_matches(Key::Num0.name())
        .trim_end_matches('+')
        .len();
    formatted.truncate(len);
    formatted
}

/// The command modifier as this machine renders it, followed by whatever
/// goes between it and the key: `+` where the modifier is spelled out
/// (`Ctrl+`, or `Cmd+` on a macOS whose body font has no `⌘`), nothing where
/// it is drawn as a symbol (`⌘`). A row that folds two keys into one label
/// has to join them the way the single-key rows above it do.
fn command_prefix(ctx: &egui::Context, l10n: &Localizer) -> String {
    // `Key::Num0` renders as "0" both ways, so trimming it off a formatted
    // Ctrl+0 leaves exactly the modifier and the separator.
    let mut formatted = shortcut_text(ctx, l10n, Modifiers::COMMAND, Key::Num0);
    let prefix_len = formatted.trim_end_matches(Key::Num0.name()).len();
    formatted.truncate(prefix_len);
    formatted
}

/// What `event` presses, with the modifiers held for it, and where on the
/// keyboard, if it says; `None` for an event that presses nothing a binding
/// can have.
pub(super) fn press_of(event: &egui::Event) -> Option<(Chord, Option<Key>)> {
    match event {
        egui::Event::Key {
            key,
            physical_key,
            pressed: true,
            modifiers,
            ..
        } => Some((Chord::new(*modifiers, *key), *physical_key)),
        egui::Event::PointerButton {
            button,
            pressed: true,
            modifiers,
            ..
        } => SideButton::of(*button).map(|side| (Chord::side(*modifiers, side), None)),
        _ => None,
    }
}

/// Whether a press of `pressed`, made at the place `at` of the keyboard if
/// the event says, is a press of a binding's `key`, which was given by a
/// press at `position` if the settings say.
///
/// A key given by a press is the key at that place, whatever it types: the
/// one the user pressed and sees named, on the layout it was given on and
/// on any other. Every other key, a default or one written by hand, is
/// whichever key types it.
///
/// The place decides only for a press that is a key of the typing block's
/// itself. The keypad's keys are reported at the places of the main block's
/// digits (Home, with NumLock off, where the `7` is), and a key named for
/// a character typed with Shift (`!`, at the place of `1`) is another key
/// than the one without.
fn is_press_of(pressed: Key, at: Option<Key>, key: Key, position: Option<Key>) -> bool {
    match (at, position) {
        (Some(at), Some(position)) if places::is_place(pressed) => at == position,
        _ => pressed == key,
    }
}

/// Whether the binding tried in `place` would take a press that a binding
/// tried before it answers to as well, and left in the input.
///
/// A binding that reads its presses takes every one of them, so one still
/// there was left on purpose: for the focused widget to type, for the help
/// to scroll with, because its action is not ours in this state of the
/// app, or because the system reports it as a global key's. It is that
/// binding's press still, and a binding of the same key that asks for
/// fewer modifiers, which `consume_key` would give it to, leaves it too,
/// where it was, for the handler it was left to.
fn left_by_an_earlier_binding(keymap: &Keymap, ctx: &egui::Context, place: usize) -> bool {
    let is_mac = ctx.os().is_mac();
    // As a press is consumed: the same key, with at least the modifiers
    // the binding asks for.
    let answers = |binding: Binding, (press, at): (Chord, Option<Key>)| {
        let same = match (press.trigger, binding.key) {
            (Trigger::Key(pressed), Trigger::Key(key)) => {
                is_press_of(pressed, at, key, keymap.position(binding.chord()))
            }
            (pressed, key) => pressed == key,
        };
        same && held_for(press.modifiers, binding.modifiers, is_mac)
    };
    let Some(binding) = keymap.tried(place) else {
        return false;
    };
    ctx.input(|i| {
        i.events.iter().filter_map(press_of).any(|press| {
            answers(binding, press)
                && (0..place)
                    .filter_map(|earlier| keymap.tried(earlier))
                    .any(|earlier| answers(earlier, press))
        })
    })
}

/// Mark the presses made with the Super key (the Windows key) held, off a
/// Mac, with `mac_cmd`, which nothing else sets there: on a Mac the key is
/// the command key, which egui-winit names among the modifiers itself.
///
/// Elsewhere it names only Ctrl, Shift and Alt, so Super+N arrives as N.
/// Super's own press and release do arrive, as a key's, which is all there
/// is to tell by, and they are followed here event by event: a macro pad
/// sends the whole of Super+Shift+I within one frame. A Super pressed
/// while another window had the focus is not seen, and egui forgets the
/// keys held when the window loses the focus, so one let go elsewhere does
/// not stay held here.
///
/// It reads nothing but the frame's input, so marking twice changes
/// nothing: every reader of key presses calls it first. The mark is the
/// key passes' alone: egui's text field reads `mac_cmd` as the Mac's Cmd
/// whatever the system, so Super+Backspace would delete a paragraph, and
/// [`App::handle_keys`] takes it off again before anything is drawn.
pub(super) fn mark_presses_with_super(ctx: &egui::Context) {
    const SUPER: [Key; 2] = [Key::SuperLeft, Key::SuperRight];
    if ctx.os().is_mac() {
        return;
    }
    ctx.input_mut(|i| {
        // Whether each was down before the frame's first event: as its
        // first event of the frame says, a fresh press being of a key that
        // was up, else as it is now.
        let mut down = SUPER.map(|side| {
            let first = i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed,
                    repeat,
                    ..
                } if *key == side => Some(!*pressed || *repeat),
                egui::Event::WindowFocused(false) => Some(false),
                _ => None,
            });
            first.unwrap_or_else(|| i.keys_down.contains(&side))
        });
        for event in &mut i.events {
            match event {
                egui::Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    if let Some(side) = SUPER.iter().position(|side| side == key) {
                        down[side] = *pressed;
                    }
                    modifiers.mac_cmd = down != [false; 2];
                }
                egui::Event::PointerButton { modifiers, .. } => {
                    modifiers.mac_cmd = down != [false; 2];
                }
                egui::Event::WindowFocused(false) => down = [false; 2],
                _ => {}
            }
        }
    });
}

/// Take [`mark_presses_with_super`]'s mark off the frame's events again,
/// off a Mac, where egui-winit never sets `mac_cmd` itself.
fn unmark_presses_with_super(ctx: &egui::Context) {
    if ctx.os().is_mac() {
        return;
    }
    ctx.input_mut(|i| {
        for event in &mut i.events {
            if let egui::Event::Key { modifiers, .. }
            | egui::Event::PointerButton { modifiers, .. } = event
            {
                modifiers.mac_cmd = false;
            }
        }
    });
}

/// Whether a press with `held` answers to a binding that asks for `asked`:
/// as `consume_key` matches, by `Modifiers::matches_logically`, and off a
/// Mac with Super ([`mark_presses_with_super`]) held for the binding that
/// asks for it and for no other. Super+N is not N.
fn held_for(held: Modifiers, asked: Modifiers, is_mac: bool) -> bool {
    if is_mac {
        return held.matches_logically(asked);
    }
    let rest = Modifiers {
        mac_cmd: false,
        ..asked
    };
    held.mac_cmd == asked.mac_cmd && held.matches_logically(rest)
}

/// Consume the presses of `modifiers`+`key`, as `consume_key` does but for
/// Super ([`held_for`]) and for a key given by a press at `position`
/// ([`is_press_of`]), and say whether there was one, and whether one of
/// them was a fresh press rather than the key repeating while held.
pub(super) fn consume_presses(
    ctx: &egui::Context,
    modifiers: Modifiers,
    key: Key,
    position: Option<Key>,
) -> (bool, bool) {
    let is_mac = ctx.os().is_mac();
    ctx.input_mut(|i| {
        let (mut any, mut fresh) = (false, false);
        i.events.retain(|event| match event {
            egui::Event::Key {
                key: k,
                physical_key: at,
                pressed: true,
                repeat,
                modifiers: held,
            } if is_press_of(*k, *at, key, position) && held_for(*held, modifiers, is_mac) => {
                any = true;
                fresh |= !repeat;
                false
            }
            _ => true,
        });
        (any, fresh)
    })
}

/// Consume the presses of `button` with `modifiers` held, matched as a
/// key's are, and say whether there was one. A button does not repeat:
/// every press is a fresh one.
fn consume_side_button(ctx: &egui::Context, modifiers: Modifiers, button: SideButton) -> bool {
    let is_mac = ctx.os().is_mac();
    ctx.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|event| {
            !matches!(
                event,
                egui::Event::PointerButton {
                    button: b,
                    pressed: true,
                    modifiers: held,
                    ..
                } if *b == button.button() && held_for(*held, modifiers, is_mac)
            )
        });
        i.events.len() != before
    })
}

/// The "General" grid of the shortcut help modal, in display order.
pub(super) fn help_rows<'a>(
    keymap: &'a Keymap,
    ctx: &'a egui::Context,
    l10n: &'a Localizer,
    on_wayland: bool,
    android: bool,
) -> impl Iterator<Item = (String, Cow<'a, str>, bool)> + 'a {
    Shortcut::HELP_ORDER
        .iter()
        .filter_map(move |s| s.help_row(keymap, ctx, l10n, on_wayland, android))
}

impl App {
    /// The help's rows for the meter buttons that have a key, after the
    /// "General" ones: the buttons of the meter the session is about
    /// ([`App::named_meter`]) under its labels, or the shared buttons while
    /// no meter is known. A button without a key is not listed: there are
    /// dozens, and none has a key until the user gives it one.
    pub(super) fn meter_help_rows(
        &self,
        ctx: &egui::Context,
    ) -> Vec<(String, Cow<'static, str>, bool)> {
        let l10n = &self.l10n;
        let meter = self.named_meter();
        MeterAction::all()
            .iter()
            .filter(|action| self.keymap.of(Shortcut::Meter(**action)).next().is_some())
            .filter(|action| match &meter {
                Some(buttons) => buttons.find(action.command()).is_some(),
                None => is_shared(action.command()),
            })
            .map(|action| {
                let button = meter
                    .unwrap_or(Buttons::GENERIC)
                    .name(l10n, action.command());
                (
                    self.keymap
                        .help_keys_of(Shortcut::Meter(*action), ctx, l10n),
                    Cow::Owned(tr!(l10n, "shortcuts-meter-press", button = &*button).into_owned()),
                    false,
                )
            })
            .collect()
    }

    /// What the editor calls `shortcut`, and what it says a key is taken
    /// from: the app's own by their rows of the help, a meter button as the
    /// help's row for it reads, by the label of the meter the session is
    /// about ([`App::named_meter`]).
    pub(super) fn shortcut_label(&self, shortcut: Shortcut) -> String {
        let l10n = &self.l10n;
        match shortcut {
            Shortcut::Meter(action) => {
                let button = self
                    .named_meter()
                    .unwrap_or(Buttons::GENERIC)
                    .name(l10n, action.command());
                tr!(l10n, "shortcuts-meter-press", button = &*button).into_owned()
            }
            // A fixed action is never asked for: its keys are refused
            // before anything names their holder.
            _ => shortcut
                .label(l10n)
                .map_or_else(|| shortcut.id().to_owned(), Cow::into_owned),
        }
    }

    /// Whether no modal is up or about to be: egui's modal layer is last
    /// frame's, so a discard prompt asked for earlier in this frame — Ctrl+R
    /// and N in one batch of keys — is checked for too.
    pub(super) fn no_modal(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.top_modal_layer()).is_none()
            && self.recording_panel_idle()
            && !self.shortcut_help.open
    }

    /// Bring the keymap in line with the keys the settings hold, and with
    /// the machine `ctx` says this is. The one place the table is rebuilt:
    /// whatever changes `settings.keybindings` is in force from the next
    /// key on, and has only the settings to change.
    pub(super) fn sync_keymap(&mut self, ctx: &egui::Context) {
        let is_mac = ctx.os().is_mac();
        let rebuilt = !self
            .keymap
            .is_built_from(&self.settings.keybindings, is_mac);
        // The system's hold on the global keys is suspended while the
        // editor waits for a key: the one pressed may be one of them.
        let waiting = self.shortcut_editor_waits();
        let synced = Some((ctx.cumulative_frame_nr(), waiting));
        if !rebuilt && self.keymap_synced == synced {
            return;
        }
        self.keymap_synced = synced;
        if rebuilt {
            self.keymap = Keymap::new(&self.settings.keybindings, is_mac);
        }
        // The labels follow the keyboard layout in use, and the system's
        // hold on a global key may: a layout switch is seen here, at the
        // next frame.
        let switched = self.key_layout.poll();
        if switched {
            let q = self.key_layout.printed(egui::Key::Q).map(|key| key.plain);
            log::debug!("keyboard layout: another is in use, its Q key types {q:?}");
            self.global_keys.layout_changed();
        }
        if rebuilt || switched {
            let layout = &self.key_layout;
            self.keymap
                .show_layout(Labels::read(|place| layout.printed(place)));
        }
        // And the system's hold on the global keys in line with the
        // keymap.
        // Out of the app for the call: what an action is called is the
        // app's to say.
        let mut global_keys = std::mem::take(&mut self.global_keys);
        global_keys.reconcile(&self.keymap, waiting, &|shortcut| {
            self.shortcut_label(shortcut)
        });
        self.keymap.show_held_at_place(global_keys.held_at_place());
        self.keymap
            .show_held_by_desktop(global_keys.held_by_desktop());
        self.global_keys = global_keys;
    }

    /// The frame's key passes, before anything is drawn. The editor first:
    /// while it waits for a key, that press is no shortcut's and scrolls
    /// nothing. Then the Super mark comes off the events
    /// ([`unmark_presses_with_super`]), so the widgets drawn after see them
    /// as egui-winit gave them.
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        self.handle_shortcut_editor_keys(ctx);
        if self.handle_escape(ctx) {
            // The system may end the app while it is out of sight.
            self.save_settings_now();
            crate::leave_app();
        }
        self.handle_keyboard_shortcuts(ctx);
        self.handle_shortcut_help_keys(ctx);
        unmark_presses_with_super(ctx);
    }

    pub(super) fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        self.sync_keymap(ctx);
        // `egui_wants_keyboard_input()` is any focused widget, not just a
        // TextEdit; `text_edit_focused()` is the narrower test. Which of the
        // two a typing chord is held back by is its shortcut's `yields_to`.
        let wants_keyboard_input = ctx.egui_wants_keyboard_input();
        let is_mac = ctx.os().is_mac();
        mark_presses_with_super(ctx);

        // By place, not by borrowing the table: what a key does needs the
        // whole app.
        let mut place = 0;
        while let Some(binding) = self.keymap.tried(place) {
            place += 1;
            let chord = binding.chord();
            // Not a press that a more specific binding was tried for and
            // left alone: `Ctrl+Shift+R` held back behind a modal is not
            // `Ctrl+R` pressed.
            if left_by_an_earlier_binding(&self.keymap, ctx, place - 1) {
                continue;
            }
            // Guards that decide whether the key press is *consumed* at all.
            // A key that types has to stay available to the focused widget.
            if chord.types(is_mac) {
                let theirs = match binding.shortcut.yields_to(chord.key()) {
                    // The plot is the one widget the graph's keys do not
                    // wait for: they are what it does with the keyboard.
                    Yield::AnyWidget => {
                        let modified = chord.modifiers != Modifiers::NONE;
                        wants_keyboard_input
                            && !(matches!(binding.shortcut, Shortcut::Graph(_))
                                && self.graph.has_keyboard(ctx, modified))
                    }
                    Yield::TextField => ctx.text_edit_focused(),
                };
                if theirs {
                    continue;
                }
            }
            // And some shortcuts are ours only in some states of the app.
            // The open help scrolls with Home and End, whichever action
            // holds them otherwise: left for `handle_shortcut_help_keys`,
            // which runs next.
            if !self.acts_now(ctx, binding.shortcut) || self.help_scrolls_with(chord) {
                continue;
            }
            // A global key the system holds for us comes from there
            // (`App::handle_global_keys`), this window focused or not: read
            // here as well, one press would act twice. One the system does
            // not hold is a key of the window's like any other.
            if self.global_keys.holds(chord) {
                continue;
            }
            let position = self.keymap.position(chord);
            let pressed = match (binding.key, binding.shortcut) {
                // Wherever the pointer is: the button is a key that happens
                // to sit on the mouse.
                (Trigger::Side(button), _) => consume_side_button(ctx, binding.modifiers, button),
                // A held key repeats; one press places one marker, saves
                // one file, and a pedal held down presses HOLD once.
                (
                    Trigger::Key(key),
                    Shortcut::AddMarker
                    | Shortcut::AddMarkerAndNote
                    | Shortcut::Export(_)
                    | Shortcut::Meter(_),
                ) => consume_presses(ctx, binding.modifiers, key, position).1,
                (Trigger::Key(key), _) => consume_presses(ctx, binding.modifiers, key, position).0,
                // Nothing pressed in the window is the desktop's key.
                (Trigger::Desktop(..), _) => false,
            };
            if pressed {
                self.run_shortcut(ctx, binding.shortcut);
            }
        }
    }

    /// Whether `shortcut` is ours in the state the app is in: where it is
    /// not, its key is left alone, and a global key's press does nothing.
    pub(super) fn acts_now(&self, ctx: &egui::Context, shortcut: Shortcut) -> bool {
        match shortcut {
            // Only a text field owns Ctrl+W, where it deletes the
            // previous word. A focused button must not block the window
            // from closing — so this is `text_edit_focused()`, not the
            // any-widget `egui_wants_keyboard_input()`.
            Shortcut::Close => self.shortcut_help.open || !ctx.text_edit_focused(),
            // Neither key reaches past a modal: a marker placed under
            // the discard prompt would change what the prompt is asking
            // about.
            Shortcut::AddMarker | Shortcut::AddMarkerAndNote => self.no_modal(ctx),
            // Nor does a press of the meter's buttons: it would change
            // the reading a prompt asks about, behind it.
            Shortcut::Meter(_) => self.no_modal(ctx),
            // Settings opens in the top bar, under a modal and absent from
            // the minimal big meter: there it would change nothing to see.
            Shortcut::ToggleSettings => {
                self.no_modal(ctx) && self.big_meter_mode != BigMeterMode::Minimal
            }
            // Nor do the keys that act on the session reach past the
            // discard prompt: they would swap its question for their
            // own, or stop, clear or disconnect behind it. Export stays,
            // as saving the recording answers the prompt; a file of the
            // marked readings answers it for the markers.
            Shortcut::ToggleRecording
            | Shortcut::ClearSession
            | Shortcut::ConnectToggle
            | Shortcut::ImportFile => self.recording_panel_idle(),
            // A jump's key is Ctrl and an arrow, or whatever chord the user
            // gives it: in a text field those move the caret by a word, and
            // a chord with Ctrl is not one the field is yielded as a typed
            // key is (`Shortcut::yields_to`). No graph key reaches past a
            // prompt, whose focused button no longer holds a letter back:
            // R would put the caret in a field under it. The help and the
            // editor are the exception, where a key can be tried as it is
            // read.
            Shortcut::Graph(_)
                if !(self.no_modal(ctx)
                    || self.shortcut_help.open
                        && !self.reset_prompt_open()
                        && self.recording_panel_idle()) =>
            {
                false
            }
            Shortcut::Graph(
                GraphAction::PreviousMarker
                | GraphAction::NextMarker
                | GraphAction::PreviousEvent
                | GraphAction::NextEvent
                | GraphAction::PreviousTrigger
                | GraphAction::NextTrigger
                | GraphAction::PreviousBreak
                | GraphAction::NextBreak
                | GraphAction::GoToCursorA
                | GraphAction::GoToCursorB,
            ) => !ctx.text_edit_focused(),
            _ => true,
        }
    }

    /// Do what `shortcut` does: the one path a press takes, of a key in the
    /// window or of a global key.
    pub(super) fn run_shortcut(&mut self, ctx: &egui::Context, shortcut: Shortcut) {
        // The shortcut is ours either way, it just does nothing while
        // disconnected.
        let connected = self.connection.state == ConnectionState::Connected;

        match shortcut {
            Shortcut::ConnectToggle => match self.connection.state {
                ConnectionState::Disconnected => self.request_connect(ctx),
                // Connecting cancels the open and Reconnecting the retry
                // loop, matching the Cancel and Disconnect buttons shown
                // in those states.
                ConnectionState::Connecting
                | ConnectionState::Connected
                | ConnectionState::Reconnecting => self.disconnect(),
            },
            // A close request like the window's own, which `hold_close`
            // holds while a recording isn't exported. macOS never gets
            // here: Cmd+Q is the Quit item of winit's default menu,
            // which calls AppKit's `terminate:` (winit-0.30.13
            // `src/platform_impl/macos/menu.rs`) without the app ever
            // seeing the key, so it quits without asking.
            Shortcut::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Shortcut::ClearSession => {
                if connected {
                    self.clear_session();
                }
            }
            Shortcut::ToggleRecording => {
                if connected {
                    self.toggle_recording();
                }
            }
            Shortcut::CycleBigMeter => self.cycle_big_meter(),
            Shortcut::ToggleAlwaysOnTop => {
                if self.on_wayland {
                    // Flipping the setting there moved a checkbox and
                    // nothing else; say so instead.
                    self.toasts
                        .push(Toast::info(tr!(self.l10n, "shortcuts-always-on-top-toast")));
                } else {
                    self.settings.always_on_top = !self.settings.always_on_top;
                    self.apply_always_on_top(ctx);
                }
            }
            Shortcut::ToggleDecorations => {
                self.settings.hide_decorations = !self.settings.hide_decorations;
                self.apply_decorations(ctx);
            }
            Shortcut::Export(format) => self.export_recording(ctx, format),
            Shortcut::ImportFile => self.begin_import(ctx),
            Shortcut::AddMarker => self.add_marker(false),
            Shortcut::AddMarkerAndNote => self.add_marker(true),
            Shortcut::ToggleSettings => self.toggle_settings(ctx, None),
            // Transient window state, deliberately not saved in settings:
            // a session that ended fullscreen should not reopen that way.
            // On Android the window is the screen already: the key is
            // the Full screen setting, which hides the system's bars.
            Shortcut::ToggleFullscreen if cfg!(target_os = "android") => {
                self.settings.full_screen = !self.settings.full_screen;
                crate::set_full_screen(self.settings.full_screen);
            }
            Shortcut::ToggleFullscreen => {
                let on = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!on));
            }
            // One-way: the window manager restores the window, so there
            // is no un-minimise key to pair with this.
            Shortcut::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            Shortcut::ZoomIn => self.zoom_in(),
            Shortcut::ZoomOut => self.zoom_out(),
            Shortcut::ZoomReset => self.zoom_reset(),
            Shortcut::Close => {
                // The topmost first: the reset prompt, then the help
                // under it.
                if self.reset_prompt_open() {
                    self.close_reset_prompt();
                } else if self.shortcut_help.open {
                    self.shortcut_help.open = false;
                    // Defer focus restoration until after top_modal_layer
                    // clears — same reason as the in-modal close path in
                    // `show_shortcut_help`.
                    self.shortcut_help.restore_focus = self.shortcut_help.opener.take();
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Shortcut::TogglePause => {
                if connected {
                    self.set_paused(!self.connection.paused);
                }
            }
            // Acted on when the graph is drawn, and dropped at the start
            // of the next frame's keys (`App::handle_global_keys`) if it
            // is not: a hidden graph has no keys.
            Shortcut::Graph(action) => self.graph.press(action),
            Shortcut::Meter(action) => self.press_meter_button(action.command()),
            Shortcut::ToggleHelp => {
                let will_open = !self.shortcut_help.open;
                self.shortcut_help.open = will_open;
                if will_open {
                    // Capture whatever widget currently has focus so we
                    // can restore to it when the modal closes. Can't rely
                    // on "egui will retain focus" — Focus::begin_pass
                    // clears focused_widget unconditionally when it sees
                    // Escape, so without an explicit opener the next Tab
                    // lands on the first widget in the top bar instead of
                    // the one the user was on.
                    self.shortcut_help.opener = ctx.memory(|m| m.focused());
                    self.shortcut_help.focus_pending = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::places::Printed;
    use super::*;
    use crate::app::test_support::headless_frame;

    /// Rows are rendered per OS, so the tests that pin their text say which
    /// OS they are pinning. `Nix` is the `Ctrl` rendering — the one the docs
    /// and the literal list below describe.
    /// The default keys of the machines [`crate::app::styled_context`] stands
    /// for: it sets `OperatingSystem::Nix`.
    fn nix_keys() -> &'static Keymap {
        static KEYS: std::sync::LazyLock<Keymap> =
            std::sync::LazyLock::new(|| Keymap::defaults(false));
        &KEYS
    }

    /// The modal is where these keys are documented, so a new binding has to
    /// bring a row with it — or be one of the two deliberate omissions. The
    /// reverse direction matters just as much: `HELP_ORDER` is a second list,
    /// and a row that documents a key nothing binds is worse than no row.
    #[test]
    fn every_shortcut_has_a_help_row_or_is_folded() {
        let ctx = crate::app::styled_context();
        // Rows are per OS too: the grid this asserts on is the one a Linux
        // or Windows machine draws, so the macOS-only bindings are not in it.
        for binding in BINDINGS.iter().filter(|b| b.os.applies(false)) {
            let folded = matches!(
                binding.shortcut,
                // Shares "Ctrl+Plus/Minus" with ZoomIn.
                Shortcut::ZoomOut
                // Documented by the toolbar `?` button's tooltip instead.
                    | Shortcut::ToggleHelp
                // In the "Graph (keys)" grid: `every_graph_action_has_one_help_row`.
                    | Shortcut::Graph(_)
            );
            assert_eq!(
                binding
                    .shortcut
                    .help_row(nix_keys(), &ctx, &crate::l10n::english(), false, false)
                    .is_some(),
                !folded,
                "{:?} help row disagrees with the folded list",
                binding.shortcut
            );
            if !folded {
                assert!(
                    Shortcut::HELP_ORDER.contains(&binding.shortcut),
                    "{:?} has a help row but never reaches the grid",
                    binding.shortcut
                );
            }
        }

        for shortcut in Shortcut::HELP_ORDER {
            assert!(
                shortcut.has_default() || Shortcut::keyless().any(|s| s == *shortcut),
                "{shortcut:?} is documented but can have no key"
            );
            assert_eq!(
                Shortcut::HELP_ORDER
                    .iter()
                    .filter(|s| *s == shortcut)
                    .count(),
                1,
                "{shortcut:?} is listed twice in the help grid"
            );
        }
    }

    /// Every variant, as an exhaustive match and as an array, so a new
    /// shortcut fails to compile here until it is listed.
    macro_rules! every_shortcut {
        ($($shortcut:ident),* $(,)?) => {{
            let _exhaustive = |s: Shortcut| match s {
                // Every one of these is in `GraphAction::ALL`, by a test of
                // its own.
                // And these in `MeterAction::all`, which is all there are.
                $(Shortcut::$shortcut)|*
                | Shortcut::Export(_)
                | Shortcut::Graph(_)
                | Shortcut::Meter(_) => {}
            };
            [$(Shortcut::$shortcut),*]
                .into_iter()
                .chain(ExportFormat::ALL.map(Shortcut::Export))
                .chain(GraphAction::ALL.map(Shortcut::Graph))
        }};
    }

    /// `Keymap::keys` names a shortcut by its first binding, so one bound
    /// to nothing would be labelled with nothing — or, for Close and Quit, a
    /// dangling ` / `. Every shortcut has one, `ToggleHelp` and any outside
    /// `HELP_ORDER` included, and every graph key, whose hover would end in
    /// an empty pair of brackets. The actions that are keyless by design
    /// have neither a row of the help while unbound nor a hover.
    #[test]
    fn every_shortcut_has_a_binding() {
        let every = every_shortcut!(
            ConnectToggle,
            Quit,
            ClearSession,
            ToggleRecording,
            CycleBigMeter,
            ToggleSettings,
            ToggleAlwaysOnTop,
            ToggleDecorations,
            ImportFile,
            ToggleFullscreen,
            Minimize,
            ZoomIn,
            ZoomOut,
            ZoomReset,
            Close,
            TogglePause,
            ToggleHelp,
            AddMarker,
            AddMarkerAndNote,
        );
        const KEYLESS: [Shortcut; 10] = [
            Shortcut::Export(ExportFormat::Json(Rows::All)),
            Shortcut::Export(ExportFormat::Replay),
            Shortcut::Export(ExportFormat::Csv(Rows::Marked)),
            Shortcut::Export(ExportFormat::Json(Rows::Marked)),
            Shortcut::Graph(GraphAction::PreviousTrigger),
            Shortcut::Graph(GraphAction::NextTrigger),
            Shortcut::Graph(GraphAction::PreviousBreak),
            Shortcut::Graph(GraphAction::NextBreak),
            Shortcut::Graph(GraphAction::GoToCursorA),
            Shortcut::Graph(GraphAction::GoToCursorB),
        ];
        for shortcut in every {
            let keyless = KEYLESS.contains(&shortcut);
            assert_eq!(
                BINDINGS.iter().any(|b| b.shortcut == shortcut),
                !keyless,
                "{shortcut:?} is bound to no key, so its label is empty, or has one unlisted"
            );
            assert!(
                Shortcut::all().any(|s| s == shortcut),
                "{shortcut:?} has no id for the settings to name it by"
            );
        }
    }

    /// The table is walked in order and the first match wins, so a key bound
    /// twice on one machine gives the second binding no way to fire. The two
    /// fullscreen bindings are the case this has to allow: same key combo is
    /// what is forbidden, and those two differ in both.
    #[test]
    fn no_key_is_bound_twice_on_one_os() {
        for is_mac in [false, true] {
            let mut seen: Vec<(Modifiers, Trigger)> = Vec::new();
            for binding in BINDINGS.iter().filter(|b| b.os.applies(is_mac)) {
                let combo = (binding.modifiers, binding.key);
                assert!(
                    !seen.contains(&combo),
                    "{:?} + {:?} is bound twice with is_mac = {is_mac}",
                    binding.modifiers,
                    binding.key
                );
                seen.push(combo);
            }
        }
    }

    /// Pinned literally: the grid is user-facing text, and it used to be a
    /// literal list in `show_shortcut_help`.
    #[test]
    fn help_rows_are_the_documented_general_rows() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let rows: Vec<_> = help_rows(nix_keys(), &ctx, &l10n, false, false).collect();
        assert_eq!(
            rows.iter()
                .map(|(key, action, _)| (key.as_str(), action.as_ref()))
                .collect::<Vec<_>>(),
            vec![
                ("Ctrl+O", "Connect / Disconnect"),
                ("Space", "Pause / Resume"),
                ("Ctrl+L", "Clear graph & statistics"),
                ("Ctrl+R", "Toggle recording"),
                ("Ctrl+E", "Export CSV\u{2026}"),
                ("Ctrl+I", "Import a file\u{2026}"),
                ("N", "Add a marker at the reading on screen"),
                ("Ctrl+N", "Add a marker and write its note"),
                ("Ctrl+B", "Cycle big meter (off / full / minimal)"),
                ("Ctrl+,", "Show or hide settings"),
                ("Ctrl+T", "Toggle always on top"),
                ("Ctrl+D", "Toggle window decorations"),
                ("F11", "Toggle fullscreen"),
                ("Ctrl+Plus/Minus", "Zoom in / out"),
                ("Ctrl+0", "Reset zoom to 100%"),
                ("Esc / Ctrl+W", "Close this help"),
                ("Ctrl+Q / Ctrl+W", "Quit"),
            ]
        );
    }

    /// An export with no default key is listed once it has a key, beside the
    /// CSV's; the CSV's row stays when its key is taken away, and says so.
    #[test]
    fn the_help_lists_an_export_once_it_has_a_key() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let saved = [
            ("export", vec![]),
            ("export_marked_csv", vec!["Ctrl+M".into()]),
        ]
        .map(|(id, keys): (&str, Vec<String>)| (id.to_owned(), keys))
        .into();
        let keymap = Keymap::new(&saved, false);
        let rows: Vec<_> = help_rows(&keymap, &ctx, &l10n, false, false)
            .filter(|(_, action, _)| action.starts_with("Export"))
            .map(|(key, action, _)| (key, action.into_owned()))
            .collect();
        assert_eq!(
            rows,
            [
                ("(no key)", "Export CSV\u{2026}"),
                ("Ctrl+M", "Export marked readings, CSV\u{2026}"),
            ]
            .map(|(key, action)| (key.to_owned(), action.to_owned()))
        );
    }

    /// The Graph grid, pinned as the General one is: these rows were
    /// literals in `shortcuts/help.rs`.
    #[test]
    fn graph_help_rows_are_the_documented_graph_rows() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let rows: Vec<_> = graph_help_rows(nix_keys(), &ctx, &l10n).collect();
        assert!(rows.iter().all(|(_, _, inert)| !inert));
        assert_eq!(
            rows.iter()
                .map(|(key, action, _)| (key.as_str(), action.as_ref()))
                .collect::<Vec<_>>(),
            vec![
                ("[ / ]", "Shorter / longer time window"),
                ("Left / Right", "Scroll view"),
                ("Home", "Jump to start"),
                ("End", "Jump to live"),
                ("Ctrl+Left", "Previous event"),
                ("Ctrl+Right", "Next event"),
                ("Shift+Left", "Previous marker"),
                ("Shift+Right", "Next marker"),
                ("M", "Toggle the mean line"),
                ("X", "Toggle the min/max band"),
                ("H", "Toggle the histogram"),
                ("R", "Toggle reference lines, and type the values"),
                ("T", "Toggle trigger markers (with Ref on)"),
                ("C", "Toggle cursors"),
            ]
        );
    }

    /// The grids are where the graph's keys are documented, so a new
    /// action has to bring a row with it, in one of the two, and no row may
    /// name one twice.
    #[test]
    fn every_graph_action_has_one_help_row() {
        for action in GraphAction::ALL {
            let rows = GraphKeys::ALL
                .into_iter()
                .flat_map(GraphKeys::help_order)
                .flat_map(|row| row.iter())
                .filter(|a| **a == action)
                .count();
            assert_eq!(rows, 1, "{action:?} is in {rows} rows of the graph grids");
        }
    }

    /// The keys a graph hover names keep their symbols — `[`, not
    /// "OpenBracket" — and are the table's.
    #[test]
    fn graph_hovers_write_keys_as_symbols() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let keys = graph_key_text(nix_keys(), &ctx, &l10n);
        let cycle = keys.pair(GraphAction::WindowShorter, GraphAction::WindowLonger);
        let window =
            dmm_shared::tr_keys!(l10n, "graph-window.hover", keys = &cycle, window = "10s");
        assert_eq!(window, "Show the last 10s of samples ([ / ])");
        let live = dmm_shared::tr_keys!(
            l10n,
            "graph-live.hover",
            keys = keys.of(GraphAction::JumpToLive)
        );
        assert_eq!(
            live,
            "Auto-follow the newest samples — off while panning (End)"
        );
        let mean = dmm_shared::tr_keys!(
            l10n,
            "graph-mean.hover",
            keys = keys.of(GraphAction::ToggleMean)
        );
        assert_eq!(
            mean,
            "Draw a horizontal line at the mean of visible samples (M)"
        );
    }

    /// On macOS egui draws a bare arrow as a glyph; the graph's rows name
    /// it, as they always have.
    #[test]
    fn graph_keys_read_the_same_on_macos() {
        let l10n = crate::l10n::english();
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        let mut rows = Vec::new();
        headless_frame(&ctx, None, None, vec![], |ui| {
            rows = graph_help_rows(&Keymap::defaults(true), ui.ctx(), &l10n)
                .map(|(key, _, _)| key)
                .collect();
        });
        assert_eq!(
            rows,
            [
                "[ / ]",
                "Left / Right",
                "Home",
                "End",
                "Cmd+Left",
                "Cmd+Right",
                "Shift+Left",
                "Shift+Right",
                "M",
                "X",
                "H",
                "R",
                "T",
                "C"
            ]
        );
    }

    /// `consume_key` lets a press with more held satisfy a pattern asking
    /// for less, so the handler has to try the binding that asks for more
    /// first, wherever the table has it.
    #[test]
    fn the_more_specific_binding_is_tried_first() {
        let specificity = |modifiers| Chord::new(modifiers, Key::R).specificity();
        let ctrl = specificity(Modifiers::COMMAND);
        assert!(specificity(Modifiers::NONE) < specificity(Modifiers::SHIFT));
        assert!(specificity(Modifiers::NONE) < ctrl);
        assert!(ctrl < specificity(Modifiers::COMMAND | Modifiers::SHIFT));
        assert!(ctrl < specificity(Modifiers::COMMAND | Modifiers::ALT));
        // A ⌘ press satisfies both: the pattern that pins Ctrl goes first.
        assert!(ctrl < specificity(Modifiers::MAC_CMD));
        assert!(specificity(Modifiers::MAC_CMD) < specificity(MAC_FULLSCREEN));
    }

    /// A press the binding it belongs to leaves alone — its key is the
    /// focused widget's, or its action is not ours behind a modal — is not
    /// taken by a binding of the same key that asks for fewer modifiers,
    /// and stays in the input for the handler it was left to.
    #[test]
    fn a_press_left_alone_is_no_lesser_bindings() {
        let pressed = |saved: (&str, &str), help_open, focused, key, modifiers| {
            let ctx = crate::app::styled_context();
            let mut app = crate::app::test_support::test_app();
            let keys = &mut app.settings.keybindings;
            keys.insert(saved.0.to_owned(), vec![saved.1.to_owned()]);
            app.shortcut_help.open = help_open;
            let mut left = false;
            let tap = crate::app::test_support::key_tap_with(key, modifiers);
            for events in [vec![], vec![], tap] {
                headless_frame(&ctx, None, None, events, |ui| {
                    app.handle_keyboard_shortcuts(ui.ctx());
                    left = ui.input(|i| {
                        i.events
                            .iter()
                            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                    });
                    let button = ui.button("a button");
                    if focused == Focused::Button {
                        button.request_focus();
                    }
                });
            }
            let did = (
                app.shortcut_help.open != help_open,
                app.graph.presses().len(),
                app.toasts.latest().is_some(),
            );
            (did, left)
        };
        // The marker's key does nothing behind the help, and does not
        // press M, the graph's, which acts there.
        let marker = ("add_marker", "Shift+M");
        let behind_help = |modifiers| pressed(marker, true, Focused::Nothing, Key::M, modifiers);
        assert_eq!(behind_help(Modifiers::SHIFT), (NOTHING, true));
        assert_eq!(behind_help(Modifiers::NONE), (GRAPH, false));
        assert_eq!(
            pressed(marker, false, Focused::Nothing, Key::M, Modifiers::SHIFT),
            (MARKER, false)
        );
        // A key of Pause's is a focused button's, and does not press N,
        // the marker's, which a button has no use for.
        let pause = ("pause", "Shift+N");
        let on_a_button = |modifiers| pressed(pause, false, Focused::Button, Key::N, modifiers);
        assert_eq!(on_a_button(Modifiers::SHIFT), (NOTHING, true));
        assert_eq!(on_a_button(Modifiers::NONE), (MARKER, false));
        assert_eq!(
            pressed(pause, false, Focused::Nothing, Key::N, Modifiers::SHIFT),
            (NOTHING, false),
            "taken, as Pause's"
        );
    }

    /// What holds the keyboard while a key is pressed.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Focused {
        Nothing,
        Button,
        TextField,
    }

    /// What the app did with a press: `(help toggled, graph actions taken,
    /// marker asked for)`.
    fn pressed_with(focused: Focused, key: Key, modifiers: Modifiers) -> (bool, usize, bool) {
        pressed_with_saved(&[], focused, key, modifiers)
    }

    /// [`pressed_with`] with `saved` for the keys of the actions it names.
    fn pressed_with_saved(
        saved: &[(&str, &str)],
        focused: Focused,
        key: Key,
        modifiers: Modifiers,
    ) -> (bool, usize, bool) {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        for (id, key) in saved {
            let keys = &mut app.settings.keybindings;
            keys.entry((*id).to_owned())
                .or_default()
                .push((*key).to_owned());
        }
        let mut text = String::new();
        let tap = crate::app::test_support::key_tap_with(key, modifiers);
        // Two frames for the focus to settle, then the press.
        for events in [vec![], vec![], tap] {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keyboard_shortcuts(ui.ctx());
                let button = ui.button("a button");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut text).id(egui::Id::unique("yield_test_field")),
                );
                match focused {
                    Focused::Nothing => {}
                    Focused::Button => button.request_focus(),
                    Focused::TextField => field.request_focus(),
                }
            });
        }
        (
            app.shortcut_help.open,
            app.graph.presses().len(),
            // With no reading to mark, the marker keys answer with a toast.
            app.toasts.latest().is_some(),
        )
    }

    const HELP: (bool, usize, bool) = (true, 0, false);
    const GRAPH: (bool, usize, bool) = (false, 1, false);
    const MARKER: (bool, usize, bool) = (false, 0, true);
    const NOTHING: (bool, usize, bool) = (false, 0, false);

    /// With nothing focused every bare key is the app's.
    #[test]
    fn bare_keys_fire_while_nothing_has_focus() {
        let bare = |key| pressed_with(Focused::Nothing, key, Modifiers::NONE);
        assert_eq!(bare(Key::Questionmark), HELP);
        assert_eq!(bare(Key::F1), HELP);
        assert_eq!(bare(Key::M), GRAPH);
        assert_eq!(bare(Key::ArrowLeft), GRAPH);
        assert_eq!(bare(Key::N), MARKER);
    }

    /// Whether a press of `key` at the place `at`, with `modifiers` held,
    /// places a marker while the marker's keys are `saved`.
    fn marks(saved: &[&str], key: Key, at: Option<Key>, modifiers: Modifiers) -> bool {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        let saved = saved.iter().map(|key| (*key).to_owned()).collect();
        app.settings
            .keybindings
            .insert("add_marker".to_owned(), saved);
        let press = egui::Event::Key {
            key,
            physical_key: at,
            pressed: true,
            repeat: false,
            modifiers,
        };
        headless_frame(&ctx, None, None, vec![press], |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
        });
        // With no reading to mark, the marker keys answer with a toast.
        app.toasts.latest().is_some()
    }

    /// A key given by a press is the key at that place, whatever it types:
    /// AZERTY's `A`, pressed where a US keyboard has `Q`, stays that key
    /// when the layout changes, and the key that types `A` then is not it.
    #[test]
    fn a_key_given_by_a_press_answers_at_its_place() {
        let none = Modifiers::NONE;
        let azerty_a = ["A@Q"];
        assert!(marks(&azerty_a, Key::A, Some(Key::Q), none));
        assert!(
            marks(&azerty_a, Key::Q, Some(Key::Q), none),
            "on a US layout"
        );
        assert!(!marks(&azerty_a, Key::A, Some(Key::A), none));
        // A press that does not say where is known by what it types.
        assert!(marks(&azerty_a, Key::A, None, none));
        assert!(!marks(&azerty_a, Key::Q, None, none));
        // AZERTY's `à` and `ç` with Ctrl and Alt are egui's `0` and `9`.
        let held = Modifiers::COMMAND | Modifiers::ALT;
        assert!(marks(&["Ctrl+Alt+0@0"], Key::Num0, Some(Key::Num0), held));
        assert!(!marks(&["Ctrl+Alt+0@0"], Key::Num9, Some(Key::Num9), held));
        // A key nobody pressed, a default or one written by hand, is
        // whichever key types it.
        assert!(marks(&["A"], Key::A, Some(Key::Q), none));
        assert!(!marks(&["A"], Key::Q, Some(Key::A), none));
    }

    /// The place decides for the keys of the typing block alone: the
    /// keypad's keys are reported at the main block's digits, and a key
    /// named for a character typed with Shift is another key.
    #[test]
    fn a_place_is_not_the_key_for_a_press_outside_the_typing_block() {
        let none = Modifiers::NONE;
        // The keypad's 7 with NumLock off is Home, where the `7` is.
        assert!(!marks(&["7@7"], Key::Home, Some(Key::Num7), none));
        assert!(marks(&["7@7"], Key::Num7, Some(Key::Num7), none));
        // A US keyboard's `!` is typed at the place of `1`.
        let shift = Modifiers::SHIFT;
        assert!(!marks(
            &["1@1"],
            Key::Exclamationmark,
            Some(Key::Num1),
            shift
        ));
        assert!(marks(&["!"], Key::Exclamationmark, Some(Key::Num1), shift));
        assert!(!marks(&["!"], Key::Num1, Some(Key::Num1), none));
        assert!(is_press_of(Key::A, Some(Key::Q), Key::A, Some(Key::Q)));
        assert!(is_press_of(Key::F13, Some(Key::F13), Key::F13, None));
    }

    /// A French keyboard, the keys the tests press: what each types alone
    /// and with Shift.
    fn azerty() -> Labels {
        let key = |plain, shifted| {
            let shifted = Some(shifted);
            Some(Printed { plain, shifted })
        };
        Labels::read(|place| match place {
            Key::Q => key('a', 'A'),
            Key::A => key('q', 'Q'),
            Key::Period => key(':', '/'),
            Key::Minus => key(')', '°'),
            Key::OpenBracket => key('^', '¨'),
            Key::Quote => key('ù', '%'),
            Key::Num1 => key('&', '1'),
            Key::Num2 => key('é', '2'),
            Key::Num6 => key('-', '6'),
            Key::Num0 => key('à', '0'),
            Key::Equals => key('=', '+'),
            _ => None,
        })
    }

    /// `text`, a settings entry, as `keymap` writes its key.
    fn shown(keymap: &Keymap, text: &str) -> String {
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        let key = BoundKey::parse(text).unwrap();
        let chord = key.chord.normalised(false);
        keymap.render(&ctx, &crate::l10n::english(), BoundKey { chord, ..key })
    }

    /// A key of the window's given by a press is written as the keyboard
    /// layout in use prints the key at its place; a key nobody pressed
    /// keeps its name.
    #[test]
    fn a_window_key_is_written_as_the_layout_prints_its_place() {
        let mut keymap = Keymap::defaults(false);
        // Nothing known of the layout: egui's names, as before.
        assert_eq!(shown(&keymap, "Ctrl+Alt+.@."), "Ctrl+Alt+.");
        assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+Shift+1");
        keymap.show_layout(azerty());
        assert_eq!(shown(&keymap, "Ctrl+Alt+.@."), "Ctrl+Alt+:");
        assert_eq!(shown(&keymap, "-@-"), ")");
        assert_eq!(shown(&keymap, "[@["), "^");
        // A letter is its capital, by egui's name for it, where it is:
        // given on another layout, it is the key at that place now.
        assert_eq!(shown(&keymap, "A@Q"), "A");
        assert_eq!(shown(&keymap, "Q@Q"), "A");
        assert_eq!(shown(&keymap, "Ctrl+Shift+A@Q"), "Ctrl+Shift+A");
        // A character that is a key's own is written as that key is.
        assert_eq!(shown(&keymap, "-@6"), "Minus");
        // A place the layout says nothing of, and a key without a place.
        assert_eq!(shown(&keymap, "Ctrl+,@M"), "Ctrl+,");
        assert_eq!(shown(&keymap, "Ctrl+Alt+."), "Ctrl+Alt+.");
        assert_eq!(shown(&keymap, "-"), "Minus");
        assert_eq!(shown(&keymap, "Space"), "Space");
        assert_eq!(shown(&keymap, "Mouse4"), "Mouse back");

        // A layout of another script: the Latin name of the place.
        keymap.show_layout(Labels::read(|place| {
            let plain = if place == Key::Slash { '.' } else { 'й' };
            Some(Printed::plain(plain))
        }));
        assert_eq!(shown(&keymap, "Ctrl+.@/"), "Ctrl+/");
        assert_eq!(shown(&keymap, "Ctrl+.@."), "Ctrl+.");
        assert_eq!(shown(&keymap, "Q@Q"), "Q");
        assert_eq!(shown(&keymap, "Ctrl+."), "Ctrl+.");
    }

    /// The digits' row of AZERTY reads as its keycaps do without Shift,
    /// and Shift is said by the character it makes of a key, where that is
    /// no letter: the examples of #7.
    #[test]
    fn shift_is_written_as_the_character_it_types() {
        let mut keymap = Keymap::defaults(false);
        keymap.show_layout(azerty());
        assert_eq!(shown(&keymap, "1@1"), "&");
        assert_eq!(shown(&keymap, "2@2"), "é");
        assert_eq!(shown(&keymap, "Shift+1@1"), "1");
        assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+1");
        assert_eq!(shown(&keymap, "Ctrl+1@1"), "Ctrl+&");
        // The third level is spelled out.
        assert_eq!(shown(&keymap, "Ctrl+Alt+0@0"), "Ctrl+Alt+à");
        assert_eq!(shown(&keymap, "Ctrl+Alt+Shift+0@0"), "Ctrl+Alt+0");
        // Shift on other keys: a dead key's second accent, `+` by name.
        assert_eq!(shown(&keymap, "Shift+[@["), "¨");
        assert_eq!(shown(&keymap, "Ctrl+Shift+'@'"), "Ctrl+%");
        assert_eq!(shown(&keymap, "Ctrl+Shift+=@="), "Ctrl+Plus");
        assert_eq!(shown(&keymap, "Ctrl+Shift+.@."), "Ctrl+/");
        // A letter keeps its Shift.
        assert_eq!(shown(&keymap, "Shift+A@Q"), "Shift+A");

        // A US keyboard.
        let key = |plain, shifted| {
            let shifted = Some(shifted);
            Some(Printed { plain, shifted })
        };
        keymap.show_layout(Labels::read(|place| match place {
            Key::Num1 => key('1', '!'),
            Key::Minus => key('-', '_'),
            Key::R => key('r', 'R'),
            _ => None,
        }));
        assert_eq!(shown(&keymap, "Ctrl+Shift+1@1"), "Ctrl+!");
        assert_eq!(shown(&keymap, "Ctrl+1@1"), "Ctrl+1");
        assert_eq!(shown(&keymap, "Ctrl+Shift+-@-"), "Ctrl+_");
        assert_eq!(shown(&keymap, "Ctrl+Shift+R@R"), "Ctrl+Shift+R");
        // No key of the layout types `1` with Shift: the name stays.
        assert_eq!(shown(&keymap, "Ctrl+Shift+1"), "Ctrl+Shift+1");
    }

    /// A global key the system holds at a place is written by the same
    /// rule, off the layout: at the place it was pressed, and else where a
    /// US keyboard has its key. One the system does not hold there is a
    /// key like any other.
    #[test]
    fn a_global_key_held_at_a_place_is_written_as_the_layout_prints_it() {
        let saved = [(
            "pause".to_owned(),
            vec![
                "Global+Ctrl+Shift+1".to_owned(),
                "Global+Ctrl+2".to_owned(),
                "Global+Ctrl+A@Q".to_owned(),
                "Global+F13".to_owned(),
            ],
        )];
        let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
        keymap.show_layout(azerty());
        let chord = |text| Chord::parse(text).unwrap().normalised(false);
        // Not held: `Alt+A`, written without a place, is the key that
        // types `A`.
        assert_eq!(shown(&keymap, "Global+Alt+A"), "Alt+A");
        assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
        keymap.show_held_at_place(vec![
            chord("Ctrl+Shift+1"),
            chord("Ctrl+2"),
            chord("Ctrl+A"),
            chord("Alt+A"),
            chord("F13"),
        ]);
        assert_eq!(shown(&keymap, "Global+Ctrl+Shift+1"), "Ctrl+1");
        assert_eq!(shown(&keymap, "Global+Ctrl+2"), "Ctrl+é");
        assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
        // Held where a US keyboard has `A`, which AZERTY's `Q` key is.
        assert_eq!(shown(&keymap, "Global+Alt+A"), "Alt+Q");
        assert_eq!(shown(&keymap, "Global+F13"), "F13");
        // On a layout of another script: the Latin name of the place.
        keymap.show_layout(Labels::read(|_| Some(Printed::plain('й'))));
        assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+Q");
        assert_eq!(shown(&keymap, "Global+Ctrl+2"), "Ctrl+2");
    }

    /// A global key the desktop picked keeps its name, whatever the
    /// layout has where a key of that name would be: the desktop holds a
    /// key of its own choosing, and says which in its own words. One it
    /// does not hold works in the window, and is written like any key
    /// there.
    #[test]
    fn a_global_key_the_desktop_holds_keeps_its_name() {
        let keys = vec!["Global+Ctrl+0".to_owned(), "Global+Ctrl+A@Q".to_owned()];
        let saved = [("pause".to_owned(), keys)];
        let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
        keymap.show_layout(azerty());
        let chord = |text| Chord::parse(text).unwrap().normalised(false);
        assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+à");
        keymap.show_held_by_desktop(vec![(chord("Ctrl+0"), None), (chord("Ctrl+A"), None)]);
        assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+0");
        assert_eq!(shown(&keymap, "Global+Ctrl+A@Q"), "Ctrl+A");
        // Not the key of the window that shares its name.
        assert_eq!(shown(&keymap, "Ctrl+0"), "Ctrl+à");
        keymap.show_held_by_desktop(Vec::new());
        assert_eq!(shown(&keymap, "Global+Ctrl+0"), "Ctrl+à");
    }

    /// The keys nobody pressed, the defaults and those written by hand, on
    /// the layouts users have: each is written as the key that answers to
    /// it there, and by its name where none does or the layout is of
    /// another script.
    #[test]
    fn a_key_without_a_place_is_written_as_the_key_that_answers() {
        use crate::app::shortcuts::key_layout::fake::{
            AZERTY, Layout, NORDIC, QWERTZ, RUSSIAN, US,
        };
        let layouts = [US, AZERTY, QWERTZ, NORDIC, RUSSIAN];
        // Each key as US, AZERTY, QWERTZ, Nordic and Russian write it.
        let table: [(&str, [&str; 5]); 22] = [
            // The graph's window keys, typed by no key off a US keyboard:
            // the key at their place answers, unless egui names what it
            // types after another key (QWERTZ's `+`, which leaves `]`
            // without a key at all).
            ("[", ["[", "^", "Ü", "Å", "["]),
            ("]", ["]", "$", "]", "¨", "]"]),
            // Letters are where the layout has them, under their names.
            ("M", ["M", "M", "M", "M", "M"]),
            ("Ctrl+Q", ["Ctrl+Q", "Ctrl+Q", "Ctrl+Q", "Ctrl+Q", "Ctrl+Q"]),
            ("Y", ["Y", "Y", "Y", "Y", "Y"]),
            (
                "Shift+N",
                ["Shift+N", "Shift+N", "Shift+N", "Shift+N", "Shift+N"],
            ),
            // AZERTY's digits take Shift: without it the key is its
            // unshifted keycap, with it the digit.
            ("Ctrl+0", ["Ctrl+0", "Ctrl+à", "Ctrl+0", "Ctrl+0", "Ctrl+0"]),
            ("1", ["1", "&", "1", "1", "1"]),
            ("2", ["2", "é", "2", "2", "2"]),
            ("Shift+1", ["Shift+1", "1", "Shift+1", "Shift+1", "Shift+1"]),
            // Shift on a US `1` types `!`, a key of its own to egui, so
            // nothing answers to `Shift+1` there; on its `2` it types `@`,
            // which egui has no name for.
            (
                "Ctrl+Shift+2",
                ["Ctrl+@", "Ctrl+2", "Ctrl+\"", "Ctrl+\"", "Ctrl+Shift+2"],
            ),
            // Punctuation: typed elsewhere, at its own place under
            // another character, or with Shift alone.
            ("-", ["Minus", "Minus", "Minus", "Minus", "Minus"]),
            ("=", ["=", "=", "´", "´", "="]),
            (";", [";", ";", "Ö", "Ö", ";"]),
            ("'", ["Quote", "Quote", "Ä", "Quote", "Quote"]),
            (",", [",", ",", ",", ",", ","]),
            ("/", ["/", "/", "/", "/", "/"]),
            ("`", ["`", "²", "^", "§", "`"]),
            // Keys named for a shifted character, and keys every layout
            // has alike.
            ("?", ["?", "?", "?", "?", "?"]),
            ("Space", ["Space", "Space", "Space", "Space", "Space"]),
            (
                "Alt+Left",
                ["Alt+Left", "Alt+Left", "Alt+Left", "Alt+Left", "Alt+Left"],
            ),
            ("F13", ["F13", "F13", "F13", "F13", "F13"]),
        ];
        let mut keymap = Keymap::defaults(false);
        for (place, rows) in layouts.into_iter().enumerate() {
            let layout = Layout::typing(rows).backend();
            keymap.show_layout(Labels::read(|position| layout.printed(position)));
            for (text, written) in table {
                assert_eq!(
                    shown(&keymap, text),
                    written[place],
                    "{text} on layout {place}"
                );
            }
        }
        // The help's rows and the hovers say the same: AZERTY's graph keys.
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        let l10n = crate::l10n::english();
        let azerty = Layout::typing(AZERTY).backend();
        keymap.show_layout(Labels::read(|position| azerty.printed(position)));
        let graph: Vec<_> = graph_help_rows(&keymap, &ctx, &l10n).collect();
        assert_eq!(graph[0].0, "^ / $");
        let hover = keymap.keys(Shortcut::Graph(GraphAction::WindowShorter), &ctx, &l10n);
        assert_eq!(hover, "^");
        assert_eq!(keymap.keys(Shortcut::ZoomReset, &ctx, &l10n), "Ctrl+à");
        // Nothing known of the layout: every key by its name, as on a
        // layout of another script.
        keymap.show_layout(Labels::default());
        for (text, written) in table {
            assert_eq!(shown(&keymap, text), written[4], "{text}");
        }
    }

    /// A key pressed with Super held is not the plain key: egui names no
    /// Super among the modifiers off a Mac, so Super+N would place a
    /// marker. On a Mac Super is the command key, which the bindings know.
    #[test]
    fn a_key_pressed_with_super_is_not_the_plain_key() {
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let tap = |k| vec![key(k, true), key(k, false)];
        for (os, acts) in [
            (egui::os::OperatingSystem::Nix, false),
            (egui::os::OperatingSystem::Windows, false),
            (egui::os::OperatingSystem::Mac, true),
        ] {
            for held in [Key::SuperLeft, Key::SuperRight] {
                let ctx = crate::app::styled_context();
                ctx.set_os(os);
                let mut app = crate::app::test_support::test_app();
                let mut run = |events: Vec<egui::Event>| {
                    headless_frame(&ctx, None, None, events, |ui| {
                        app.handle_keyboard_shortcuts(ui.ctx());
                    });
                    app.toasts.take_latest().is_some()
                };
                // Pressed in the frame Super goes down, and in a later one.
                let mut together = vec![key(held, true)];
                together.extend(tap(Key::N));
                assert_eq!(run(together), acts, "{os:?} {held:?}");
                assert_eq!(run(tap(Key::N)), acts, "{os:?} {held:?}");
                // Super let go: N is N again.
                assert!(!run(vec![key(held, false)]));
                assert!(run(tap(Key::N)), "{os:?} {held:?}");
                // The window loses the focus with Super held, as when the
                // desktop takes the combination: nothing stays held.
                assert!(!run(vec![key(held, true)]));
                assert!(!run(vec![egui::Event::WindowFocused(false)]));
                assert!(!run(vec![egui::Event::WindowFocused(true)]));
                assert!(run(tap(Key::N)), "{os:?} {held:?}");
            }
        }
    }

    /// The Super key by the name its system gives it, ahead of the other
    /// modifiers.
    #[test]
    fn the_super_key_is_written_as_its_system_names_it() {
        let l10n = crate::l10n::english();
        let ctx = crate::app::styled_context();
        let shown = |text: &str| {
            let chord = Chord::parse(text).unwrap().normalised(ctx.os().is_mac());
            named(&ctx, &l10n, chord)
        };
        ctx.set_os(egui::os::OperatingSystem::Windows);
        assert_eq!(shown("Super+Shift+I"), "Win+Shift+I");
        assert_eq!(shown("Ctrl+Alt+Win+F13"), "Win+Ctrl+Alt+F13");
        assert_eq!(shown("Win+Mouse4"), "Win+Mouse back");
        ctx.set_os(egui::os::OperatingSystem::Nix);
        assert_eq!(shown("Win+Shift+I"), "Super+Shift+I");
        assert_eq!(shown("Super+Left"), "Super+Left");
    }

    /// A key saved with Super answers to its press with Super held and to
    /// no other, followed event by event: a macro pad sends the whole of
    /// Super+Shift+N within one frame. On a Mac the same entry is Cmd's.
    #[test]
    fn a_key_saved_with_super_answers_only_with_super_held() {
        let key = |key, pressed, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let tap = |k, held| vec![key(k, true, held), key(k, false, held)];
        let (shift, none) = (Modifiers::SHIFT, Modifiers::NONE);
        let app_with = |keys: &[&str]| {
            let mut app = crate::app::test_support::test_app();
            let keys = keys.iter().map(|key| (*key).to_owned()).collect();
            app.settings
                .keybindings
                .insert("add_marker".to_owned(), keys);
            app
        };
        for os in [
            egui::os::OperatingSystem::Nix,
            egui::os::OperatingSystem::Windows,
        ] {
            for held in [Key::SuperLeft, Key::SuperRight] {
                let ctx = crate::app::styled_context();
                ctx.set_os(os);
                let mut app = app_with(&["Win+Shift+N"]);
                let mut run = |events: Vec<egui::Event>| {
                    headless_frame(&ctx, None, None, events, |ui| {
                        app.handle_keyboard_shortcuts(ui.ctx());
                    });
                    app.toasts.take_latest().is_some()
                };
                let what = format!("{os:?} {held:?}");
                // Without Super the key is nobody's, Shift held or not.
                assert!(!run(tap(Key::N, shift)), "{what}");
                assert!(!run(tap(Key::N, none)), "{what}");
                // Super down in one frame, the key in the next; and not
                // without the Shift the key asks for.
                assert!(!run(vec![key(held, true, none)]), "{what}");
                assert!(run(tap(Key::N, shift)), "{what}");
                assert!(!run(tap(Key::N, none)), "{what}");
                assert!(!run(vec![key(held, false, none)]), "{what}");
                assert!(!run(tap(Key::N, shift)), "{what}");
                // The whole press in one frame, and the same key after
                // Super was let go in it.
                let mut burst = vec![key(held, true, none)];
                burst.extend(tap(Key::N, shift));
                burst.push(key(held, false, none));
                assert!(run(burst), "{what}");
                let mut after = vec![key(held, true, none), key(held, false, none)];
                after.extend(tap(Key::N, shift));
                assert!(!run(after), "{what}");
                // Let go while another window had the focus: not held on.
                assert!(!run(vec![key(held, true, none)]), "{what}");
                assert!(!run(vec![egui::Event::WindowFocused(false)]), "{what}");
                assert!(!run(vec![egui::Event::WindowFocused(true)]), "{what}");
                assert!(!run(tap(Key::N, shift)), "{what}");
                // And pressed in the frame the focus goes.
                let mut leaving = vec![key(held, true, none)];
                leaving.push(egui::Event::WindowFocused(false));
                leaving.extend(tap(Key::N, shift));
                assert!(!run(leaving), "{what}");
            }
            // Beside the key without it, each press is its own key's:
            // Super+N is not N's, and N is not Super+N's.
            let ctx = crate::app::styled_context();
            ctx.set_os(os);
            let mut app = app_with(&["Super+N"]);
            app.settings
                .keybindings
                .insert("big_meter".to_owned(), vec!["N".to_owned()]);
            let mut run = |events: Vec<egui::Event>| {
                headless_frame(&ctx, None, None, events, |ui| {
                    app.handle_keyboard_shortcuts(ui.ctx());
                });
                (app.toasts.take_latest().is_some(), app.big_meter_mode)
            };
            let (_, small) = run(vec![]);
            let (marked, big) = run(tap(Key::N, none));
            assert!(!marked && big != small, "{os:?}");
            let mut with_super = vec![key(Key::SuperLeft, true, none)];
            with_super.extend(tap(Key::N, none));
            assert_eq!(run(with_super), (true, big), "{os:?}");
        }
        // A Mac names its command key among the modifiers, and the entry
        // is that key's.
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        let mut app = app_with(&["Win+Shift+N"]);
        let mut run = |events: Vec<egui::Event>| {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keyboard_shortcuts(ui.ctx());
            });
            app.toasts.take_latest().is_some()
        };
        assert!(!run(tap(Key::N, shift)));
        let cmd_shift = Modifiers::COMMAND | Modifiers::MAC_CMD | Modifiers::SHIFT;
        assert!(run(tap(Key::N, cmd_shift)));
    }

    /// Super held with Backspace in a focused text field deletes one
    /// character off a Mac: the mark the shortcuts read is gone by the time
    /// the field reads the press, which egui would take for Cmd's and so
    /// delete the whole paragraph before the cursor.
    #[test]
    fn super_held_leaves_a_text_fields_keys_as_they_were() {
        let key = |key, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for os in [
            egui::os::OperatingSystem::Nix,
            egui::os::OperatingSystem::Windows,
        ] {
            let ctx = crate::app::styled_context();
            ctx.set_os(os);
            let mut app = crate::app::test_support::test_app();
            let mut text = String::from("one two");
            let press = vec![
                key(Key::SuperLeft, true),
                key(Key::Backspace, true),
                key(Key::Backspace, false),
            ];
            for events in [vec![], vec![], press] {
                headless_frame(&ctx, None, None, events, |ui| {
                    app.handle_keys(ui.ctx());
                    let id = egui::Id::unique("super_test_field");
                    ui.add(egui::TextEdit::singleline(&mut text).id(id))
                        .request_focus();
                });
            }
            assert_eq!(text, "one tw", "{os:?}");
        }
    }

    /// A focused button keeps the keys that could be meant for it — `?`
    /// and the arrows — but has no use for a letter, the graph's or N.
    #[test]
    fn a_focused_button_keeps_the_keys_that_yield_to_any_widget() {
        let bare = |key| pressed_with(Focused::Button, key, Modifiers::NONE);
        assert_eq!(bare(Key::Questionmark), NOTHING);
        assert_eq!(bare(Key::M), GRAPH);
        assert_eq!(bare(Key::ArrowLeft), NOTHING);
        assert_eq!(bare(Key::N), MARKER);
        assert_eq!(bare(Key::F1), HELP);
    }

    /// A key widgets use is left to a focused button whatever it is bound
    /// to: Space rebound to the marker must still press the button, and an
    /// arrow must still drive the widget. A letter is the action's.
    #[test]
    fn a_focused_button_keeps_the_keys_widgets_use_whatever_they_are_bound_to() {
        let saved = [
            ("add_marker", "Space"),
            ("add_marker", "ArrowUp"),
            ("add_marker", "PageDown"),
            ("add_marker", "B"),
        ];
        let on = |focused, key| pressed_with_saved(&saved, focused, key, Modifiers::NONE);
        for key in [Key::Space, Key::ArrowUp, Key::PageDown] {
            assert_eq!(on(Focused::Button, key), NOTHING, "{key:?}");
            assert_eq!(on(Focused::Nothing, key), MARKER, "{key:?}");
        }
        assert_eq!(on(Focused::Button, Key::B), MARKER);
    }

    /// A text field keeps every key that types; a function key and a Ctrl
    /// chord are still the app's.
    #[test]
    fn a_focused_text_field_keeps_every_typing_key() {
        let bare = |key| pressed_with(Focused::TextField, key, Modifiers::NONE);
        assert_eq!(bare(Key::Questionmark), NOTHING);
        assert_eq!(bare(Key::M), NOTHING);
        assert_eq!(bare(Key::Home), NOTHING);
        assert_eq!(bare(Key::N), NOTHING);
        assert_eq!(bare(Key::F1), HELP);
        assert_eq!(
            pressed_with(Focused::TextField, Key::N, Modifiers::COMMAND),
            MARKER
        );
    }

    /// What the app did with a press of a mouse button over a focused note
    /// field, with `saved` for its keys: [`pressed_with`]'s three, and
    /// whether the press was left in the frame's input.
    fn clicked_with(
        saved: &[(&str, &str)],
        button: egui::PointerButton,
        modifiers: Modifiers,
        help_open: bool,
    ) -> ((bool, usize, bool), bool) {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        for (id, key) in saved {
            let keys = &mut app.settings.keybindings;
            keys.entry((*id).to_owned())
                .or_default()
                .push((*key).to_owned());
        }
        app.shortcut_help.open = help_open;
        let mut text = String::new();
        let mut left = false;
        let at = egui::pos2(300.0, 200.0);
        let tap = crate::app::test_support::button_tap(at, button, modifiers);
        for events in [vec![], vec![], tap] {
            headless_frame(&ctx, None, None, events, |ui| {
                app.handle_keyboard_shortcuts(ui.ctx());
                left = ui.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(event, egui::Event::PointerButton { pressed: true, .. })
                    })
                });
                ui.add(
                    egui::TextEdit::singleline(&mut text).id(egui::Id::unique("yield_test_field")),
                )
                .request_focus();
            });
        }
        (
            (
                app.shortcut_help.open != help_open,
                app.graph.presses().len(),
                app.toasts.latest().is_some(),
            ),
            left,
        )
    }

    /// A side button the user bound fires its action, over a text field
    /// too, and its press goes no further; the button with Ctrl held is
    /// another binding, tried first.
    #[test]
    fn a_bound_side_button_fires_its_action() {
        use egui::PointerButton::{Extra1, Extra2, Primary};
        let saved = [("add_marker", "Mouse4"), ("graph_mean", "Ctrl+Mouse4")];
        let pressed = |button, modifiers| clicked_with(&saved, button, modifiers, false);
        assert_eq!(pressed(Extra1, Modifiers::NONE), (MARKER, false));
        assert_eq!(pressed(Extra1, Modifiers::COMMAND), (GRAPH, false));
        // Shift is no part of either binding, and is not in their way.
        assert_eq!(pressed(Extra1, Modifiers::SHIFT), (MARKER, false));
        // The other button is bound to nothing, and a click is a click.
        assert_eq!(pressed(Extra2, Modifiers::NONE), (NOTHING, true));
        assert_eq!(pressed(Primary, Modifiers::NONE), (NOTHING, true));
        // As with a key, Ctrl held is another chord than the bare button.
        let bare = [("add_marker", "Mouse4")];
        assert_eq!(
            clicked_with(&bare, Extra1, Modifiers::COMMAND, false),
            (NOTHING, true)
        );
    }

    /// The guards are the action's, whatever triggers it: no marker is
    /// placed behind a modal, and the press is left alone.
    #[test]
    fn a_side_button_does_not_reach_past_a_modal() {
        use egui::PointerButton::Extra1;
        let saved = [("add_marker", "Mouse4"), ("graph_mean", "Mouse5")];
        assert_eq!(
            clicked_with(&saved, Extra1, Modifiers::NONE, true),
            (NOTHING, true)
        );
        // As the keys do, the graph's toggles still fire behind the help.
        assert_eq!(
            clicked_with(&saved, egui::PointerButton::Extra2, Modifiers::NONE, true),
            (GRAPH, false)
        );
    }

    /// A side button's press that its binding leaves alone is not the
    /// press of the same button bound with fewer modifiers.
    #[test]
    fn a_side_button_left_alone_is_no_lesser_bindings() {
        use egui::PointerButton::Extra1;
        let saved = [("add_marker", "Shift+Mouse4"), ("graph_mean", "Mouse4")];
        assert_eq!(
            clicked_with(&saved, Extra1, Modifiers::SHIFT, true),
            (NOTHING, true)
        );
        assert_eq!(
            clicked_with(&saved, Extra1, Modifiers::NONE, true),
            (GRAPH, false)
        );
    }

    /// With nothing saved the side buttons do nothing at all.
    #[test]
    fn an_unbound_side_button_does_nothing() {
        for button in [egui::PointerButton::Extra1, egui::PointerButton::Extra2] {
            for modifiers in [Modifiers::NONE, Modifiers::COMMAND, Modifiers::ALT] {
                assert_eq!(
                    clicked_with(&[], button, modifiers, false),
                    (NOTHING, true),
                    "{button:?} with {modifiers:?}"
                );
            }
        }
    }

    /// A side button is written in the help and the hovers as in the
    /// editor: by its name, after the modifiers held for it.
    #[test]
    fn a_side_button_is_named_in_the_help_and_the_hovers() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let saved = [
            ("pause", vec!["Space", "Mouse5"]),
            ("graph_mean", vec!["Ctrl+Shift+Mouse4"]),
        ];
        let saved = saved
            .into_iter()
            .map(|(id, keys)| (id.to_owned(), keys.into_iter().map(str::to_owned).collect()))
            .collect();
        let keymap = Keymap::new(&saved, false);
        let rows: Vec<_> = help_rows(&keymap, &ctx, &l10n, false, false).collect();
        assert_eq!(rows[1].0, "Space / Mouse forward");
        let mean = Shortcut::Graph(GraphAction::ToggleMean);
        assert_eq!(keymap.keys(mean, &ctx, &l10n), "Ctrl+Shift+Mouse back");
        assert!(
            graph_help_rows(&keymap, &ctx, &l10n).any(|(key, _, _)| key == "Ctrl+Shift+Mouse back")
        );
    }

    /// One frame as `App::logic` and `App::ui` order it: the global keys,
    /// the keys, the help's keys, then the window. The help modal itself is
    /// not drawn, so nothing holds the keyboard while it is open — the state
    /// a click on its frame leaves.
    fn window_frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        headless_frame(ctx, Some(screen), None, events, |ui| {
            let ctx = ui.ctx().clone();
            app.handle_global_keys(&ctx);
            app.handle_keyboard_shortcuts(&ctx);
            app.handle_shortcut_help_keys(&ctx);
            app.show_window(ui, &ctx);
        });
    }

    fn tap(key: Key) -> Vec<egui::Event> {
        crate::app::test_support::key_tap(key)
    }

    /// Ctrl+, shows and hides Settings, but not from behind the help, nor
    /// in the minimal big meter, which draws no top bar to show it in.
    #[test]
    fn ctrl_comma_toggles_settings_where_they_can_show() {
        let ctx = crate::app::styled_context();
        let ctrl_comma = || crate::app::test_support::key_tap_with(Key::Comma, Modifiers::COMMAND);
        let mut app = crate::app::test_support::test_app();
        window_frame(&ctx, &mut app, ctrl_comma());
        assert!(app.settings_open, "Ctrl+, did not open Settings");
        window_frame(&ctx, &mut app, ctrl_comma());
        assert!(!app.settings_open, "Ctrl+, did not close Settings");

        app.shortcut_help.open = true;
        window_frame(&ctx, &mut app, ctrl_comma());
        assert!(!app.settings_open, "Ctrl+, reached past the help");
        app.shortcut_help.open = false;

        app.big_meter_mode = BigMeterMode::Minimal;
        window_frame(&ctx, &mut app, ctrl_comma());
        assert!(!app.settings_open, "Ctrl+, opened Settings out of sight");
    }

    /// The graph's keys are the graph's while it is on screen: hidden, a
    /// press does nothing, then or when the graph comes back.
    #[test]
    fn a_graph_key_does_nothing_while_the_graph_is_not_drawn() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        app.settings.set_shown(crate::settings::Panel::Graph, false);
        window_frame(&ctx, &mut app, tap(Key::M));
        assert!(!app.graph.show_mean, "M reached a hidden graph");
        app.settings.set_shown(crate::settings::Panel::Graph, true);
        window_frame(&ctx, &mut app, vec![]);
        assert!(!app.graph.show_mean, "the press waited for the graph");
        window_frame(&ctx, &mut app, tap(Key::M));
        assert!(app.graph.show_mean, "M did not reach the graph on screen");
    }

    /// A marker key with no marker that way says so, once however long the
    /// key is held, and leaves the view where it was.
    #[test]
    fn a_marker_key_with_nowhere_to_go_says_so() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        let shift_right =
            || crate::app::test_support::key_tap_with(Key::ArrowRight, Modifiers::SHIFT);
        window_frame(&ctx, &mut app, shift_right());
        assert!(app.toasts.is_empty(), "an empty graph has no keys");

        app.graph
            .push(1.0, std::time::Instant::now(), "DC V", "V", None);
        for _ in 0..2 {
            window_frame(&ctx, &mut app, shift_right());
        }
        assert_eq!(app.toasts.messages(), ["No marker after this point"]);
    }

    /// The plot reached with Tab keeps the graph's keys: it has no other
    /// use for the keyboard, and Left scrolls the view without also moving
    /// the focus off it.
    #[test]
    fn the_focused_plot_keeps_the_graph_keys() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        let t0 = std::time::Instant::now();
        for secs in 0..120 {
            let at = t0 + std::time::Duration::from_secs(secs);
            app.graph.push(1.0, at, "DC V", "V", None);
        }
        window_frame(&ctx, &mut app, vec![]);
        let plot = app.graph.plot_id().expect("the plot was drawn");
        ctx.memory_mut(|memory| memory.request_focus(plot));
        window_frame(&ctx, &mut app, vec![]);
        assert!(app.graph.has_keyboard(&ctx, false));

        window_frame(&ctx, &mut app, tap(Key::M));
        assert!(app.graph.show_mean, "M did nothing with the plot focused");
        for _ in 0..2 {
            window_frame(&ctx, &mut app, tap(Key::ArrowLeft));
        }
        assert!(!app.graph.live, "Left did not scroll the view");
        assert!(
            app.graph.has_keyboard(&ctx, false),
            "Left moved the focus away"
        );
    }

    /// The focused minimap pans on the bare arrows itself; with Shift they
    /// are the marker keys, as everywhere else on the graph.
    #[test]
    fn the_focused_minimap_leaves_the_modified_arrows_to_the_graph() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        let t0 = std::time::Instant::now();
        for secs in 0..120 {
            let at = t0 + std::time::Duration::from_secs(secs);
            app.graph.push(1.0, at, "DC V", "V", None);
        }
        window_frame(&ctx, &mut app, vec![]);
        let minimap = app.graph.minimap_id().expect("the minimap was drawn");
        ctx.memory_mut(|memory| memory.request_focus(minimap));
        window_frame(&ctx, &mut app, vec![]);

        let shift_left = crate::app::test_support::key_tap_with(Key::ArrowLeft, Modifiers::SHIFT);
        for _ in 0..2 {
            window_frame(&ctx, &mut app, shift_left.clone());
        }
        assert_eq!(app.toasts.messages(), ["No marker before this point"]);
        assert!(app.graph.live, "Shift+Left panned the view");
        assert!(
            ctx.memory(|memory| memory.has_focus(minimap)),
            "Shift+Left moved the focus off the minimap"
        );
        for _ in 0..2 {
            window_frame(&ctx, &mut app, tap(Key::ArrowLeft));
        }
        assert!(!app.graph.live, "the bare arrow no longer pans");
    }

    /// The keys belong to whatever holds the keyboard, so the caret `R`
    /// just placed in the values field types there instead.
    #[test]
    fn a_focused_field_keeps_the_overlay_keys() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        window_frame(&ctx, &mut app, tap(Key::R));
        assert!(
            app.graph.show_ref_line,
            "R did not switch the reference lines on"
        );
        assert!(ctx.text_edit_focused(), "the caret is not in a text field");
        window_frame(&ctx, &mut app, tap(Key::M));
        assert!(
            !app.graph.show_mean,
            "M drew the mean line from inside the field"
        );
        window_frame(&ctx, &mut app, tap(Key::R));
        assert!(
            app.graph.show_ref_line,
            "R switched the lines off from their own field"
        );
    }

    /// While the help is open Home and End scroll it and never reach the
    /// graph behind; the graph's other keys still do.
    #[test]
    fn home_scrolls_the_open_help_and_leaves_the_graph_alone() {
        let ctx = crate::app::styled_context();
        let mut app = crate::app::test_support::test_app();
        window_frame(&ctx, &mut app, tap(Key::Home));
        assert!(!app.graph.live, "Home did not take the graph to its start");
        window_frame(&ctx, &mut app, tap(Key::End));
        assert!(app.graph.live, "End did not take the graph back to live");

        app.shortcut_help.open = true;
        window_frame(&ctx, &mut app, tap(Key::Home));
        assert!(app.graph.live, "Home moved the graph behind the help");
        assert_eq!(app.shortcut_help.scroll, crate::app::HelpScroll::Top);
        window_frame(&ctx, &mut app, tap(Key::M));
        assert!(app.graph.show_mean, "M no longer fires behind the help");
    }

    /// A phone has no window to keep on top, undress, close or quit: those
    /// rows are left out there, and the rest stand as on a desktop.
    #[test]
    fn android_leaves_out_the_window_rows() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let desktop: Vec<_> = help_rows(nix_keys(), &ctx, &l10n, false, false).collect();
        let android: Vec<_> = help_rows(nix_keys(), &ctx, &l10n, false, true).collect();
        let gone: Vec<_> = desktop
            .iter()
            .filter(|row| !android.contains(row))
            .map(|(_, action, _)| action.as_ref())
            .collect();
        assert_eq!(
            gone,
            [
                "Toggle always on top",
                "Toggle window decorations",
                "Close this help",
                "Quit"
            ]
        );
        assert_eq!(android.len() + gone.len(), desktop.len());
    }

    /// On Wayland the grid explains the one key the compositor ignores, greys
    /// it, and changes nothing else, so the modal doesn't quietly diverge per
    /// session. The explanation is the settings caption's, word for word.
    #[test]
    fn wayland_annotates_only_the_always_on_top_row() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let annotated = "Always on top: not available on Wayland — right-click the title bar to keep the window above others";
        // The toast's explanation, minus its capital first letter, and the
        // settings' word for word.
        let toast = tr!(l10n, "shortcuts-always-on-top-toast");
        assert!(
            annotated.ends_with(&toast[1..]),
            "the Ctrl+T row has drifted from the toast"
        );
        assert_eq!(tr!(l10n, "settings-always-on-top.wayland"), toast);
        assert_eq!(
            tr!(l10n, "settings-always-on-top-wayland"),
            format!("({toast})")
        );
        let expected: Vec<_> = help_rows(nix_keys(), &ctx, &l10n, false, false)
            .map(|(key, action, inert)| {
                assert!(!inert, "{key} is inert off Wayland");
                if key == "Ctrl+T" {
                    (key, Cow::Borrowed(annotated), true)
                } else {
                    (key, action, false)
                }
            })
            .collect();
        assert_eq!(
            help_rows(nix_keys(), &ctx, &l10n, true, false).collect::<Vec<_>>(),
            expected
        );
    }

    /// The help's hover names its keys as the keyboard prints them.
    #[test]
    fn the_help_keys_are_printed_as_on_the_keyboard() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let mut keys = (String::new(), String::new());
        headless_frame(&ctx, None, None, vec![], |ui| {
            keys = Keymap::defaults(false).help_keys(ui.ctx(), &l10n);
        });
        assert_eq!(keys, ("?".to_string(), "F1".to_string()));
    }

    /// A key is written the same wherever it is named: the hover, the
    /// help's row and the editor's label all come from [`Keymap::render`].
    #[test]
    fn a_key_reads_the_same_in_a_hover_and_in_the_help() {
        let ctx = crate::app::styled_context();
        let l10n = crate::l10n::english();
        let saved = [("pause".to_owned(), vec!["Global+Ctrl+Alt+.".to_owned()])];
        let mut keymap = Keymap::new(&saved.into_iter().collect(), false);
        let chord = Chord::parse("Ctrl+Alt+.").unwrap().normalised(false);
        keymap.show_held_at_place(vec![chord]);
        keymap.show_layout(azerty());
        assert_eq!(
            keymap.keys(Shortcut::TogglePause, &ctx, &l10n),
            "Ctrl+Alt+:"
        );
        assert_eq!(
            keymap.help_keys_of(Shortcut::TogglePause, &ctx, &l10n),
            global_keys::marked("Ctrl+Alt+:")
        );
        let key = keymap.bound_keys(Shortcut::TogglePause)[0];
        assert_eq!(keymap.render(&ctx, &l10n, key), "Ctrl+Alt+:");
    }

    /// A mouse gesture's label names the modifier the graph reads: the
    /// command modifier is Ctrl here and Cmd on a Mac, where "Ctrl + scroll
    /// wheel" would name a key that doesn't zoom.
    #[test]
    fn a_modifier_alone_is_named_as_the_machine_writes_it() {
        let l10n = crate::l10n::english();
        let mut names = Vec::new();
        for os in [
            egui::os::OperatingSystem::Nix,
            egui::os::OperatingSystem::Mac,
        ] {
            let ctx = crate::app::styled_context();
            ctx.set_os(os);
            headless_frame(&ctx, None, None, vec![], |ui| {
                names.push((
                    modifier_text(ui.ctx(), &l10n, Modifiers::COMMAND),
                    modifier_text(ui.ctx(), &l10n, Modifiers::SHIFT),
                ));
            });
        }
        assert_eq!(names[0], ("Ctrl".to_owned(), "Shift".to_owned()));
        let (cmd, shift) = &names[1];
        assert!(cmd == "⌘" || cmd == "Cmd", "command reads {cmd:?} on macOS");
        assert!(
            shift == "⇧" || shift == "Shift",
            "shift reads {shift:?} on macOS"
        );
    }

    /// The bindings are `Modifiers::COMMAND`, so on macOS they are Cmd —
    /// the grid has to say so, and it has to swap the rows macOS does
    /// differently. Which of the two macOS renderings egui picks depends on
    /// whether the body font carries `⌘`, so accept either, but no row may
    /// still claim a bare Ctrl.
    #[test]
    fn mac_rows_use_cmd() {
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Mac);
        // egui asks the fonts whether they can draw `⌘`, and fonts only
        // exist inside a pass.
        let l10n = crate::l10n::english();
        let mut rows = Vec::new();
        headless_frame(&ctx, None, None, vec![], |ui| {
            rows = help_rows(&Keymap::defaults(true), ui.ctx(), &l10n, false, false)
                .map(|(key, action, inert)| (key, action.into_owned(), inert))
                .collect::<Vec<_>>();
        });

        let (connect, _, _) = &rows[0];
        assert!(
            connect == "⌘O" || connect == "Cmd+O",
            "Connect row reads {connect:?} on macOS"
        );
        for (key, _, _) in &rows {
            // Macs do have a Control key, and the fullscreen chord uses it —
            // but only ever alongside ⌘. Ctrl on its own means a COMMAND
            // binding was rendered the Linux way.
            assert!(
                !key.contains("Ctrl") || key.contains("Cmd"),
                "{key:?} still names Ctrl on macOS"
            );
            assert!(!key.contains("F11"), "{key:?} is Show Desktop on macOS");
        }
        let minimise = rows
            .iter()
            .find(|(_, action, _)| *action == "Minimise window");
        let Some((key, _, _)) = minimise else {
            panic!("macOS has no Window menu, so the grid has to carry the minimise key");
        };
        assert!(
            key == "⌘M" || key == "Cmd+M",
            "Minimise row reads {key:?} on macOS"
        );
    }

    /// Ctrl+O while the meter opens cancels it, as the Cancel button in
    /// Connect's place does, rather than starting a second open.
    #[test]
    fn ctrl_o_cancels_a_connect() {
        let mut settings = crate::settings::Settings::default();
        // The mock: a real open would probe the machine's USB and Bluetooth
        // from a thread that outlives the test.
        settings.shared.device_family = "mock".to_string();
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let ctx = crate::app::styled_context();
        app.connect(&ctx);
        assert_eq!(app.connection.state, ConnectionState::Connecting);
        headless_frame(
            &ctx,
            None,
            None,
            crate::app::test_support::key_tap_with(Key::O, Modifiers::COMMAND),
            |ui| app.handle_keyboard_shortcuts(ui.ctx()),
        );
        assert_eq!(app.connection.state, ConnectionState::Disconnected);
        assert!(app.connection.worker.is_none(), "no second open");
    }
}
