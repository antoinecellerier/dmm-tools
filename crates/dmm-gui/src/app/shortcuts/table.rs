//! Every action a key can have but the meter's buttons, a row each: the id
//! the settings know it by, its default keys and its words. The keymap, the
//! help and the editor all read it here.
//!
//! To add one: a variant of [`Shortcut`] or [`GraphAction`], its row here,
//! and an arm for what it does in `App::run_shortcut` or `Graph::perform`.
//! None of the three compiles without the others.
//!
//! The rows stand in the order the help and the editor show them, which is
//! reading order: Pause sits next to Connect because that is the pair a user
//! reaches for first, and Quit is last because it is the way out. A key saved
//! for two actions is the first one's, and of two keys that ask for as many
//! modifiers the first is tried first. That is why the graph's rows follow
//! the app's: a press handled above, `?` opening the help, is in force by the
//! time theirs are tried.

use std::borrow::Cow;

use dmm_shared::export::Rows;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use eframe::egui::{Key, Modifiers};

use super::{Chord, MeterAction, Shortcut};
use crate::app::export::ExportFormat;
use crate::graph::{GraphAction, Tool};

/// The table, and the check that it has a row for every action.
macro_rules! actions {
    ($($action:ident $(($($of:tt)+))? => $row:expr,)+) => {
        static TABLE: &[(Shortcut, Row)] = &[$((Shortcut::$action $(($($of)+))?, $row)),+];

        /// Never called: it is what fails to compile when an action has no
        /// row, or two.
        const _: fn(Shortcut) = |action| match action {
            $(Shortcut::$action $(($($of)+))? => {})+
            Shortcut::Meter(_) => {}
        };
    };
}

actions! {
    ConnectToggle => row("connect", &[ctrl(Key::O)], |l| tr!(l, "shortcuts-connect")),
    TogglePause => row("pause", &[bare(Key::Space)], |l| tr!(l, "shortcuts-pause")),
    ClearSession => row("clear", &[ctrl(Key::L)], |l| tr!(l, "shortcuts-clear")),
    ToggleRecording => row("toggle_recording", &[ctrl(Key::R)], |l| tr!(l, "shortcuts-record")),
    Export(ExportFormat::Csv(Rows::All)) =>
        row("export", &[ctrl(Key::E)], |l| tr!(l, "shortcuts-export")),
    Export(ExportFormat::Json(Rows::All)) =>
        row("export_json", &[], |l| tr!(l, "shortcuts-export-json")),
    Export(ExportFormat::Replay) =>
        row("export_replay", &[], |l| tr!(l, "shortcuts-export-replay")),
    Export(ExportFormat::Csv(Rows::Marked)) =>
        row("export_marked_csv", &[], |l| tr!(l, "shortcuts-export-marked-csv")),
    Export(ExportFormat::Json(Rows::Marked)) =>
        row("export_marked_json", &[], |l| tr!(l, "shortcuts-export-marked-json")),
    ImportFile => row("import", &[ctrl(Key::I)], |l| tr!(l, "shortcuts-import")),
    AddMarker => row("add_marker", &[bare(Key::N)], |l| tr!(l, "shortcuts-add-marker")),
    // Fires inside a note too: from one note, it moves on to the next marker.
    AddMarkerAndNote =>
        row("add_marker_note", &[ctrl(Key::N)], |l| tr!(l, "shortcuts-add-marker-note")),
    CycleBigMeter => row("big_meter", &[ctrl(Key::B)], |l| tr!(l, "shortcuts-big-meter")),
    // Cmd+, is the Mac's settings key, and Ctrl+, many apps' elsewhere.
    ToggleSettings => row("settings", &[ctrl(Key::Comma)], |l| tr!(l, "shortcuts-settings")),
    ToggleAlwaysOnTop =>
        row("always_on_top", &[ctrl(Key::T)], |l| tr!(l, "shortcuts-always-on-top"))
            .not_on_android(),
    ToggleDecorations =>
        row("decorations", &[ctrl(Key::D)], |l| tr!(l, "shortcuts-decorations"))
            .not_on_android(),
    // F11 is Show Desktop on macOS.
    ToggleFullscreen => row(
        "fullscreen",
        &[held(MAC_FULLSCREEN, Key::F).on(Os::Mac), bare(Key::F11).on(Os::NotMac)],
        |l| tr!(l, "shortcuts-fullscreen"),
    ),
    // The help it opens *is* the documentation, and the toolbar's `?` button
    // spells the key out in its tooltip.
    ToggleHelp =>
        row("help", &[bare(Key::Questionmark), bare(Key::F1)], |l| tr!(l, "shortcuts-edit-help"))
            .not_in_help(),
    // A Mac's alone: elsewhere the title bar's own button is the way to
    // minimise.
    Minimize => row(
        "minimize",
        &[held(Modifiers::MAC_CMD, Key::M).on(Os::Mac)],
        |l| tr!(l, "shortcuts-minimize"),
    )
    .fixed(),
    // Ctrl++ and Ctrl+= both zoom in: keyboards that need Shift for `+`
    // still report the logical `=`.
    ZoomIn => row("zoom_in", &[ctrl(Key::Plus), ctrl(Key::Equals)], |l| tr!(l, "shortcuts-zoom"))
        .fixed(),
    // In the row above, whose words and keys (`Keymap::keys`) are both's.
    ZoomOut => row("zoom_out", &[ctrl(Key::Minus)], |l| tr!(l, "shortcuts-zoom"))
        .fixed()
        .not_in_help(),
    ZoomReset =>
        row("zoom_reset", &[ctrl(Key::Num0)], |l| tr!(l, "shortcuts-zoom-reset")).fixed(),
    // The close key of every platform: it shuts the help modal if that is
    // what is open, and otherwise the window — which for a single-window
    // app is the way out, as the Quit row says. Escape closes the modal too,
    // handled natively by `egui::Modal::should_close()` inside
    // `show_shortcut_help`, so only Ctrl+W is bound here. The What's New
    // window is a separate OS viewport and handles its own close.
    Close => row("close", &[ctrl(Key::W)], |l| tr!(l, "shortcuts-close-help"))
        .fixed()
        .not_on_android(),
    Quit => row("quit", &[ctrl(Key::Q)], |l| tr!(l, "shortcuts-quit"))
        .fixed()
        .not_on_android(),

    Graph(GraphAction::WindowShorter) =>
        row("graph_window_shorter", &[bare(Key::OpenBracket)], |l| {
            tr!(l, "shortcuts-edit-graph-shorter")
        })
        .with(Shortcut::Graph(GraphAction::WindowLonger), |l| {
            tr!(l, "shortcuts-graph-window")
        }),
    Graph(GraphAction::WindowLonger) =>
        row("graph_window_longer", &[bare(Key::CloseBracket)], |l| {
            tr!(l, "shortcuts-edit-graph-longer")
        })
        .not_in_help(),
    Graph(GraphAction::ScrollBack) =>
        row("graph_scroll_back", &[bare(Key::ArrowLeft)], |l| tr!(l, "shortcuts-edit-graph-back"))
            .with(Shortcut::Graph(GraphAction::ScrollForward), |l| {
                tr!(l, "shortcuts-graph-scroll")
            }),
    Graph(GraphAction::ScrollForward) =>
        row("graph_scroll_forward", &[bare(Key::ArrowRight)], |l| {
            tr!(l, "shortcuts-edit-graph-forward")
        })
        .not_in_help(),
    Graph(GraphAction::JumpToStart) =>
        row("graph_start", &[bare(Key::Home)], |l| tr!(l, "shortcuts-graph-start")),
    Graph(GraphAction::JumpToLive) =>
        row("graph_live", &[bare(Key::End)], |l| tr!(l, "shortcuts-graph-live")),
    // The arrows that scroll, with Ctrl, Cmd on macOS: a step to whatever is
    // drawn next, of any kind. The steps to one kind alone have no key until
    // the user gives them one. A row of the help each, unlike the pairs
    // above: the key column never wraps, and the two chords side by side
    // would be the widest cell of the help by far.
    Graph(GraphAction::PreviousEvent) =>
        row("graph_event_previous", &[ctrl(Key::ArrowLeft)], |l| {
            tr!(l, "shortcuts-graph-event-previous")
        }),
    Graph(GraphAction::NextEvent) =>
        row("graph_event_next", &[ctrl(Key::ArrowRight)], |l| tr!(l, "shortcuts-graph-event-next")),
    // And with Shift: a step to a place, not a distance.
    Graph(GraphAction::PreviousMarker) =>
        row("graph_marker_previous", &[held(Modifiers::SHIFT, Key::ArrowLeft)], |l| {
            tr!(l, "shortcuts-graph-marker-previous")
        }),
    Graph(GraphAction::NextMarker) =>
        row("graph_marker_next", &[held(Modifiers::SHIFT, Key::ArrowRight)], |l| {
            tr!(l, "shortcuts-graph-marker-next")
        }),
    Graph(GraphAction::PreviousTrigger) =>
        row("graph_trigger_previous", &[], |l| tr!(l, "shortcuts-graph-trigger-previous")),
    Graph(GraphAction::NextTrigger) =>
        row("graph_trigger_next", &[], |l| tr!(l, "shortcuts-graph-trigger-next")),
    Graph(GraphAction::PreviousBreak) =>
        row("graph_break_previous", &[], |l| tr!(l, "shortcuts-graph-break-previous")),
    Graph(GraphAction::NextBreak) =>
        row("graph_break_next", &[], |l| tr!(l, "shortcuts-graph-break-next")),
    Graph(GraphAction::GoToCursorA) =>
        row("graph_cursor_a", &[], |l| tr!(l, "shortcuts-graph-cursor-a")),
    Graph(GraphAction::GoToCursorB) =>
        row("graph_cursor_b", &[], |l| tr!(l, "shortcuts-graph-cursor-b")),

    Graph(GraphAction::Toggle(Tool::Mean)) =>
        row("graph_mean", &[bare(Key::M)], |l| tr!(l, "shortcuts-graph-mean")),
    Graph(GraphAction::Toggle(Tool::Envelope)) =>
        row("graph_min_max", &[bare(Key::X)], |l| tr!(l, "shortcuts-graph-band")),
    Graph(GraphAction::Toggle(Tool::Histogram)) =>
        row("graph_histogram", &[bare(Key::H)], |l| tr!(l, "shortcuts-graph-histogram")),
    Graph(GraphAction::Toggle(Tool::RefLines)) =>
        row("graph_ref", &[bare(Key::R)], |l| tr!(l, "shortcuts-graph-reference")),
    Graph(GraphAction::Toggle(Tool::Triggers)) =>
        row("graph_triggers", &[bare(Key::T)], |l| tr!(l, "shortcuts-graph-triggers")),
    Graph(GraphAction::Toggle(Tool::Cursors)) =>
        row("graph_cursors", &[bare(Key::C)], |l| tr!(l, "shortcuts-graph-cursors")),
}

/// Looks an action's words up, in the window's language.
type Words = for<'a> fn(&'a Localizer) -> Cow<'a, str>;

/// What the table says of an action.
pub(super) struct Row {
    /// The name the settings file knows it by. Never renamed: a saved
    /// binding would silently fall back to the default key. None has a `:`
    /// in it: `meter:<command>` is a button of the meter's.
    id: &'static str,
    /// The keys it has until the user says otherwise; its label names the
    /// first. With none it has no row in the help until the user gives it
    /// one.
    keys: &'static [DefaultKey],
    /// Its row of the help and of the editor.
    pub(super) words: Words,
    /// The action that shares its row of the help, and that row's words.
    pub(super) with: Option<(Shortcut, Words)>,
    in_help: bool,
    on_android: bool,
    fixed: bool,
}

const fn row(id: &'static str, keys: &'static [DefaultKey], words: Words) -> Row {
    Row {
        id,
        keys,
        words,
        with: None,
        in_help: true,
        on_android: true,
        fixed: false,
    }
}

impl Row {
    /// One row of the help for this action and `other`, which is
    /// [`Row::not_in_help`] itself: a pair that reads as one.
    const fn with(self, other: Shortcut, words: Words) -> Self {
        Self {
            with: Some((other, words)),
            ..self
        }
    }

    /// No row of its own in the help. The editor still lists it.
    const fn not_in_help(self) -> Self {
        Self {
            in_help: false,
            ..self
        }
    }

    /// Nothing to act on there: the app is the screen, with no window to
    /// keep on top, undress, close or quit.
    const fn not_on_android(self) -> Self {
        Self {
            on_android: false,
            ..self
        }
    }

    /// The settings can't change its keys, no other action may have them,
    /// and the editor leaves it out. Zoom has to stay where egui's own zoom
    /// keys are, and the ways out of the help and of the app have to be
    /// where every user expects them, whatever a settings file did.
    const fn fixed(self) -> Self {
        Self {
            fixed: true,
            ..self
        }
    }
}

/// A default key, and the machines that have it.
struct DefaultKey {
    chord: Chord,
    os: Os,
}

impl DefaultKey {
    const fn on(self, os: Os) -> Self {
        Self { os, ..self }
    }
}

/// `key` with Ctrl held, Cmd on macOS.
///
/// Never C, X or V: egui-winit turns Ctrl+C (Shift held or not), Ctrl+X and
/// Ctrl+V into clipboard events before egui sees a key, so no binding on
/// them can ever fire. A new one also stays clear of TextEdit's Ctrl+H/K/U/W
/// and Ctrl+Z/Y; Ctrl+W is bound, but only takes the key when no text field
/// has focus.
const fn ctrl(key: Key) -> DefaultKey {
    held(Modifiers::COMMAND, key)
}

/// `key` alone. One that types is a focused widget's first
/// (`Shortcut::yields_to`); the function keys are ours whatever has focus.
const fn bare(key: Key) -> DefaultKey {
    held(Modifiers::NONE, key)
}

const fn held(modifiers: Modifiers, key: Key) -> DefaultKey {
    DefaultKey {
        chord: Chord::new(modifiers, key),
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
///
/// [`mark_presses_with_super`]: super::mark_presses_with_super
pub(super) const MAC_FULLSCREEN: Modifiers = Modifiers::CTRL.plus(Modifiers::MAC_CMD);

/// The machines a default key is for.
///
/// Window keys are the one place the platforms disagree outright: `F11` is
/// Show Desktop on macOS and fullscreen everywhere else, and the macOS
/// fullscreen chord collapses to a plain `Ctrl+F` on Linux and Windows
/// (`Modifiers::COMMAND` *is* Ctrl there). Neither can simply be bound
/// everywhere, so a key says where it is live.
#[derive(Clone, Copy)]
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

/// The groups the help and the editor list the actions in, so that no list
/// grows past a glance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Section {
    General,
    /// The graph's keys that move the view.
    GraphNavigation,
    /// The graph's keys that switch what is drawn over the trace.
    GraphOverlays,
}

impl Shortcut {
    /// Every shortcut there is: the table's, then the meter's buttons.
    pub(in crate::app) fn all() -> impl Iterator<Item = Self> {
        let meter = MeterAction::all().iter().copied().map(Self::Meter);
        TABLE.iter().map(|(action, _)| *action).chain(meter)
    }

    /// The rows of the help in `section`, in order.
    pub(super) fn in_help(
        section: Section,
        android: bool,
    ) -> impl Iterator<Item = (Self, &'static Row)> {
        TABLE
            .iter()
            .filter(move |(action, row)| {
                action.section() == section && row.in_help && (row.on_android || !android)
            })
            .map(|(action, row)| (*action, row))
    }

    /// The rows of the editor but the meter's buttons, in order: every
    /// action whose keys can change.
    pub(super) fn editable(android: bool) -> impl Iterator<Item = Self> {
        TABLE
            .iter()
            .filter(move |(_, row)| !row.fixed && (row.on_android || !android))
            .map(|(action, _)| *action)
    }

    pub(super) fn section(self) -> Section {
        match self {
            Self::Graph(GraphAction::Toggle(_)) => Section::GraphOverlays,
            Self::Graph(_) => Section::GraphNavigation,
            _ => Section::General,
        }
    }

    /// `None` for a button of the meter's: it has no default key, and its id
    /// and its words are its own.
    pub(super) fn row(self) -> Option<&'static Row> {
        let found = TABLE.iter().find(|(action, _)| *action == self);
        found.map(|(_, row)| row)
    }

    /// The name the settings file knows this action by.
    pub(in crate::app) fn id(self) -> &'static str {
        match self {
            Self::Meter(action) => action.id(),
            _ => self.row().map_or("", |row| row.id),
        }
    }

    /// The action the settings file calls `id`, if it is one of these.
    pub(in crate::app) fn from_id(id: &str) -> Option<Self> {
        Self::all().find(|shortcut| shortcut.id() == id)
    }

    /// Whether this action's keys are fixed ([`Row::fixed`]).
    pub(in crate::app) fn is_fixed(self) -> bool {
        self.row().is_some_and(|row| row.fixed)
    }

    /// The keys this action has on a machine of this kind while nothing is
    /// saved, the one its label names first.
    pub(super) fn default_chords(self, is_mac: bool) -> impl Iterator<Item = Chord> {
        let keys = self.row().map_or(&[][..], |row| row.keys);
        let here = keys.iter().filter(move |key| key.os.applies(is_mac));
        here.map(|key| key.chord)
    }
}
