pub(crate) mod layouts;
mod meters;

pub(crate) use meters::{Meters, chosen_among};

use crate::graph::histogram;
use crate::theme::ThemeColors;
use crate::theme::links;
use crate::theme::named::{self, NamedTheme, ThemeCatalog};
use dmm_shared::SharedSettings;
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Samples the graph history and the sample buffer each keep by default: ~14
/// hours at 10 Hz, which is as long as most bench sessions run.
pub(crate) const DEFAULT_MAX_SAMPLES: usize = 500_000;

/// Floor for [`Settings::max_samples`]. Below a few thousand points the graph
/// evicts faster than the user can look away, so a hand-edited zero would
/// leave the app looking broken rather than frugal.
pub(crate) const MIN_MAX_SAMPLES: usize = 1_000;

/// Ceiling for [`Settings::max_samples`], ten times the largest size the row
/// offers.
///
/// Not a judgement about what is sensible — a hand-edited file is welcome to
/// ask for far more than the chips do. It is there so a slipped digit or a
/// corrupted file asks for a buffer some machine could hold, rather than one
/// that fills memory until the process is killed.
pub(crate) const MAX_MAX_SAMPLES: usize = 50_000_000;

/// The window's inner size, in OS logical points, until the user resizes it.
pub(crate) const DEFAULT_WINDOW_SIZE: [f32; 2] = [960.0, 640.0];

/// The smallest window the OS may give us, whatever the content asks for.
pub(crate) const MIN_WINDOW_SIZE: [f32; 2] = [200.0, 150.0];

/// The reading panel's width in the wide layout (points): its default and
/// the range its drag handle allows. The widest fits the Statistics table's
/// three columns (Session, Visible, A–B) with the widest figures in every
/// shipped language. A window too narrow for the kept width and the graph
/// draws the panel narrower (`app/layout.rs`).
pub(crate) const SIDE_PANEL_DEFAULT_WIDTH: f32 = 240.0;
pub(crate) const SIDE_PANEL_MIN_WIDTH: f32 = 180.0;
pub(crate) const SIDE_PANEL_MAX_WIDTH: f32 = 480.0;

/// The recording panel's height under the graph (points): its default and
/// the floor its divider stops at.
pub(crate) const DEFAULT_RECORDING_HEIGHT: f32 = 120.0;
pub(crate) const MIN_RECORDING_HEIGHT: f32 = 40.0;

fn default_max_samples() -> usize {
    DEFAULT_MAX_SAMPLES
}

/// Update checks are on unless the user turns them off, also for a config
/// file written before they existed.
fn default_check_for_updates() -> bool {
    true
}

fn default_announce_interval_secs() -> Option<u32> {
    Some(5)
}

/// Bytes one point costs in the graph's history: a `DataPoint` plus the
/// `VecDeque` slack it sits in.
const GRAPH_BYTES_PER_POINT: usize = 48;
/// Bytes one point costs per sub-value trace drawn beside the plotted one: its
/// frame's time and its value (`OverlayPoint`).
pub(crate) const GRAPH_BYTES_PER_OVERLAY_POINT: usize = 32;
/// Bytes one buffered sample costs for the meter's main reading: about 240
/// inline, plus its `display_raw` heap string and the meter's own frame — 14
/// to 57 bytes across the families, kept so a recording can be exported as a
/// replay file.
const RECORDING_BYTES_PER_SAMPLE: usize = 340;
/// Bytes each sub-value adds to a buffered sample: an `AuxValue`'s two `Cow`
/// strings, its own `display_raw` and the value.
const RECORDING_BYTES_PER_AUX: usize = 140;

/// `n` as the settings row writes it: "500K", "1.5M", "2M".
pub(crate) fn format_sample_count(n: usize) -> String {
    let (scaled, suffix) = if n >= 1_000_000 {
        (n as f64 / 1_000_000.0, "M")
    } else if n >= 1_000 {
        (n as f64 / 1_000.0, "K")
    } else {
        return n.to_string();
    };
    let s = format!("{scaled:.1}");
    format!("{}{suffix}", s.strip_suffix(".0").unwrap_or(&s))
}

/// What a bound of `n` samples costs in memory, for a meter currently sending
/// `aux` sub-values with `overlays` of them drawn beside the plotted series.
///
/// Both copies of the stream are counted, and both are always kept: the
/// graph's history, and its readings in full, which Export… saves and a
/// running recording shares. The full readings dominate, and they grow with
/// the meter: a UT181A's four sub-values roughly triple their per-sample cost.
/// A stopped recording kept beside the history can take as much again; the
/// estimate is for the usual case, and the tooltip says so.
///
/// Decimal MB, matching the figures quoted in the docs.
pub(crate) fn buffer_memory_estimate(n: usize, overlays: usize, aux: usize) -> String {
    let per_point = GRAPH_BYTES_PER_POINT + overlays * GRAPH_BYTES_PER_OVERLAY_POINT;
    let per_sample = RECORDING_BYTES_PER_SAMPLE + aux * RECORDING_BYTES_PER_AUX;
    let bytes = n.saturating_mul(per_point + per_sample);
    format!("\u{2248}{} MB", bytes.div_ceil(1_000_000))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// A theme picked (the Theme row, Save as theme, `--theme`): one of the
/// modes, or a named theme by its name. Never saved as such — a named theme is saved in
/// `Settings::named_theme`, beside the mode, so an older build that knows
/// only the modes still reads the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeChoice {
    Mode(ThemeMode),
    Named(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorPreset {
    #[default]
    Default,
    HighContrast,
    ColorblindSafe,
}

/// How the graph tells its data lines apart. Patterned by default: dashes and
/// dots keep sub-values distinct without colour (`ux-design.md`,
/// Accessibility); solid is the opt-out for those who don't need that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GraphLines {
    #[default]
    Patterned,
    Solid,
}

/// One of the window's panels: what a column is a list of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The reading with the meter's buttons, the Scale and Alarm chips and
    /// their editors, and the notices about the connection.
    Reading,
    Specifications,
    Statistics,
    /// The toolbar, the plot, the minimap and the histogram.
    Graph,
    Recording,
}

/// How roomy the controls are: Compact fits more on screen, Touch gives
/// bigger targets for fingers. Text stays as Zoom sets it either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Density {
    Compact,
    Touch,
}

/// A color that serializes as a hex string (`"#RRGGBB"` or `"#RRGGBBAA"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HexColor(pub Color32);

impl serde::Serialize for HexColor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let [r, g, b, a] = self.0.to_array();
        if a == 255 {
            serializer.serialize_str(&format!("#{r:02X}{g:02X}{b:02X}"))
        } else {
            serializer.serialize_str(&format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
        }
    }
}

impl<'de> serde::Deserialize<'de> for HexColor {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        let Some(hex) = s.strip_prefix('#') else {
            return Err(serde::de::Error::custom("hex color must start with '#'"));
        };
        // The digits are sliced by byte index below, so reject anything that is
        // not an ASCII hex digit first: a multi-byte character would otherwise
        // be split mid-codepoint and panic instead of erroring. This also
        // rejects the leading `+` that `from_str_radix` would accept.
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(serde::de::Error::custom(
                "hex color must contain only hex digits",
            ));
        }
        let parse_byte =
            |slice: &str| u8::from_str_radix(slice, 16).map_err(serde::de::Error::custom);
        match hex.len() {
            6 => {
                let r = parse_byte(&hex[0..2])?;
                let g = parse_byte(&hex[2..4])?;
                let b = parse_byte(&hex[4..6])?;
                Ok(HexColor(Color32::from_rgb(r, g, b)))
            }
            8 => {
                let r = parse_byte(&hex[0..2])?;
                let g = parse_byte(&hex[2..4])?;
                let b = parse_byte(&hex[4..6])?;
                let a = parse_byte(&hex[6..8])?;
                Ok(HexColor(Color32::from_rgba_premultiplied(r, g, b, a)))
            }
            _ => Err(serde::de::Error::custom(
                "hex color must be #RRGGBB or #RRGGBBAA",
            )),
        }
    }
}

/// Overrides for every customizable color: the user's, or a named theme's
/// own. A field left `None` falls back to the preset's color, or for a
/// follower moved with its anchor, to where the anchor took it
/// (`theme::links`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteOverrides {
    // -- UI chrome --
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<HexColor>,
    /// The top bar's and reading panel's fill; unset, `background`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<HexColor>,
    /// The reading and the sub-value readings; unset, `text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weak_text: Option<HexColor>,
    /// Panel headings; unset, `weak_text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<HexColor>,
    // -- Graph colors --
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_line: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_gap: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_mean: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_ref: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_crossing: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_cursor: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_envelope: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_overlay_1: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_overlay_2: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_overlay_3: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plot_background: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_crosshair: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graph_marker: Option<HexColor>,
    // -- Status indicators --
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_ok: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_warning: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_error: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_inactive: Option<HexColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<HexColor>,
    // -- Minimap --
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimap_viewport: Option<HexColor>,
}

/// The user's color overrides: for Dark and for Light, each over its preset,
/// and for each named theme over its own colors. Each is independent — a
/// dark-mode override does not affect light mode, nor Midnight's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorOverrides {
    #[serde(default)]
    pub dark: PaletteOverrides,
    #[serde(default)]
    pub light: PaletteOverrides,
    /// Tweaks to each named theme, by its name, over the theme's own colours.
    /// Kept apart from `dark`/`light` so tuning Midnight leaves Dark alone.
    /// An entry is removed once it holds no tweak.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub named: BTreeMap<String, PaletteOverrides>,
}

impl ColorOverrides {
    pub fn for_mode(&self, dark: bool) -> &PaletteOverrides {
        if dark { &self.dark } else { &self.light }
    }

    /// The user's changes to the named theme `name`, matched as theme names
    /// are (`named::same_name`): a user file spelled "MIDNIGHT" that takes
    /// Midnight's place keeps the changes made to it.
    pub(crate) fn for_theme(&self, name: &str) -> Option<&PaletteOverrides> {
        self.named
            .iter()
            .find(|(key, _)| named::same_name(key, name))
            .map(|(_, tweaks)| tweaks)
    }

    /// Keep `tweaks` as the changes to the named theme `name`, under that
    /// spelling alone; none at all removes the entry.
    pub(crate) fn set_for_theme(&mut self, name: &str, tweaks: PaletteOverrides) {
        self.named.retain(|key, _| !named::same_name(key, name));
        if tweaks != PaletteOverrides::default() {
            self.named.insert(name.to_string(), tweaks);
        }
    }

    pub fn for_mode_mut(&mut self, dark: bool) -> &mut PaletteOverrides {
        if dark {
            &mut self.dark
        } else {
            &mut self.light
        }
    }
}

/// The fields the Specifications panel shows. The one-line layouts carry
/// the resolution and accuracy at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct SpecFields {
    pub resolution: bool,
    pub accuracy: bool,
    pub input_impedance: bool,
    pub notes: bool,
}

impl Default for SpecFields {
    fn default() -> Self {
        Self {
            resolution: true,
            accuracy: true,
            input_impedance: true,
            notes: true,
        }
    }
}

/// Tracks which settings fields are overridden by CLI arguments.
/// Overridden fields are session-only and not persisted to disk.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    /// Original persisted value for device_family (if overridden).
    pub device_family: Option<String>,
    /// Original persisted value for mock_mode (if overridden).
    pub mock_mode: Option<String>,
    /// Original persisted mode and named theme (if `--theme` overrode them).
    pub theme: Option<(ThemeMode, Option<String>)>,
    /// Original persisted value for Bluetooth probing (if overridden).
    pub bluetooth: Option<bool>,
    /// CLI-specified adapter (serial number or HID path).
    pub adapter: Option<String>,
}

impl Overrides {
    /// Returns true if the given field is CLI-overridden.
    pub fn has_device(&self) -> bool {
        self.device_family.is_some()
    }

    pub fn has_mock_mode(&self) -> bool {
        self.mock_mode.is_some()
    }

    pub fn has_theme(&self) -> bool {
        self.theme.is_some()
    }

    pub fn has_bluetooth(&self) -> bool {
        self.bluetooth.is_some()
    }
}

/// One experimental meter's capture ask: asked for once the meter has been in
/// use a few days, until dismissed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureAsk {
    /// When this machine first got a reading from the meter.
    pub first_used: jiff::Timestamp,
    /// The user closed the ask: it never shows for this meter again.
    #[serde(default)]
    pub dismissed: bool,
}

impl CaptureAsk {
    /// How long a meter is in use before its capture is asked for.
    const AFTER: jiff::SignedDuration = jiff::SignedDuration::from_hours(72);

    /// Whether to ask at `now`. A clock set back to before the first use
    /// only delays it.
    pub(crate) fn is_due(&self, now: jiff::Timestamp) -> bool {
        !self.dismissed && now.duration_since(self.first_used) >= Self::AFTER
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Schema shared with `dmm-cli` via the `dmm-shared` crate.
    /// Flattened so the shared fields appear at the top level of the JSON
    /// file, preserving the existing on-disk shape.
    #[serde(flatten)]
    pub shared: SharedSettings,
    pub theme: ThemeMode,
    /// The named theme picked on the Theme row, by its name. It wins over
    /// `theme` while it names a known theme; `theme` is the fallback if its
    /// file goes missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub named_theme: Option<String>,
    /// Where each panel is and which are shown, for each number of columns
    /// the window can have. A file without the key is one an older build
    /// wrote: its panel choices are read from the keys that build kept
    /// (`seed_layouts`).
    #[serde(
        default = "layouts::Layouts::unsaved",
        deserialize_with = "layouts::lenient"
    )]
    pub(crate) layouts: layouts::Layouts,
    /// What the unfolded Specifications panel shows.
    #[serde(default)]
    pub spec_fields: SpecFields,
    /// Query device name on connect (causes a beep on the meter).
    pub query_device_name: bool,
    /// Automatically connect to the meter when the GUI starts.
    pub auto_connect: bool,
    /// Keep the window above all other windows; on Android, have it float
    /// over other applications when the user leaves it (`app/floating.rs`).
    pub always_on_top: bool,
    /// Hide window decorations (title bar, borders).
    #[serde(default)]
    pub hide_decorations: bool,
    /// On Android, hide the system's status and navigation bars.
    #[serde(default)]
    pub full_screen: bool,
    /// UI zoom level as a percentage of the scale of the monitor the window
    /// is on (100 = that monitor's scale).
    pub zoom_pct: u32,
    /// The density the user picked; `None` until they pick one, so the
    /// platform's default still applies (see [`Settings::density`]).
    #[serde(default)]
    pub density: Option<Density>,
    /// Delay between measurement requests in milliseconds (0 = fastest possible).
    pub sample_interval_ms: u32,
    /// Samples to keep, bounding the graph history and the sample buffer
    /// (the samples Export… saves, or a recording) alike —
    /// they hold the same stream, so one number is what the user has to
    /// reason about. Applied live; see `MIN_MAX_SAMPLES` for the floor.
    #[serde(default = "default_max_samples")]
    pub max_samples: usize,
    /// Color palette preset.
    #[serde(default)]
    pub color_preset: ColorPreset,
    /// Per-color overrides (dark and light themes independently).
    #[serde(default)]
    pub color_overrides: ColorOverrides,
    /// How sub-value lines are drawn on the graph.
    #[serde(default)]
    pub graph_lines: GraphLines,
    /// Last version the user has seen the "What's New" dialog for.
    /// `None` means the user has never dismissed it (new install or pre-feature upgrade).
    #[serde(default)]
    pub last_seen_version: Option<String>,
    /// Ask GitHub once a day whether a newer release is out. Only downloaded
    /// builds ask; see `app::update_check`.
    #[serde(default = "default_check_for_updates")]
    pub check_for_updates: bool,
    /// The least time between two screen-reader announcements of the
    /// reading, in seconds: 0 for every reading, `None` (`null`) for none.
    #[serde(default = "default_announce_interval_secs")]
    pub announce_interval_secs: Option<u32>,
    /// Announce the reading only while a screen reader's cursor is on it,
    /// which makes it a Tab stop (`a11y::AnnouncePolicy::focus_only`).
    #[serde(default)]
    pub announce_only_focused: bool,
    /// The folder Import… or Export… last picked a file in; both dialogs open
    /// there. `None` until one does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_folder: Option<PathBuf>,
    /// The window's inner size when last resized, in OS logical points (so
    /// the UI zoom doesn't change it). Not while maximized, fullscreen or in
    /// big meter mode. `None` until the user resizes the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_size: Option<[f32; 2]>,
    /// Whether the window was maximized; it reopens maximized.
    #[serde(default)]
    pub window_maximized: bool,
    /// The graph's histogram strip width and band height, as dragged. The
    /// graph fits each to its room without changing it.
    pub histogram_width: f32,
    pub histogram_height: f32,
    /// Sub-value traces an earlier version hid from the graph, by label,
    /// whatever the meter and the mode. Off until the user chooses for the
    /// mode (`meters`); never changed, and written back for that version.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_series: BTreeSet<String>,
    /// The experimental meters this machine has read, by registry id: what
    /// decides when each one's capture ask shows, and whether it was
    /// dismissed (`App::capture_ask`). Kept here and sent nowhere.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capture_asks: BTreeMap<String, CaptureAsk>,
    /// What the user chose for each meter model in each of its modes: the
    /// sub-values pinned, and the ones the graph draws.
    #[serde(
        default,
        deserialize_with = "meters::lenient",
        skip_serializing_if = "Meters::is_empty"
    )]
    pub(crate) meters: Meters,
    /// The keyboard shortcuts the user changed: an action's id
    /// (`Shortcut::id`) to the keys that trigger it, each as a chord string
    /// (`Chord::parse`). An entry replaces the action's default keys, all of
    /// them, and an empty list leaves it without a key; an action with no
    /// entry keeps its defaults, so a default changed in a later release
    /// reaches only those who saved nothing for that action. An entry under
    /// an id this build has no action for is kept as it is and binds
    /// nothing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) keybindings: BTreeMap<String, Vec<String>>,
    /// CLI overrides (not serialized).
    #[serde(skip)]
    pub overrides: Overrides,
    /// The user's themes folder, as last read (not serialized). Shared
    /// rather than copied: the settings are cloned every frame, to check
    /// for a change to save.
    #[serde(skip)]
    pub(crate) user_themes: Arc<ThemeCatalog>,
    /// The settings file was there but could not be loaded, so these are
    /// the defaults (not serialized). The first frame tells the user.
    #[serde(skip)]
    pub(crate) load_problem: Option<LoadProblem>,
    /// The file names a device no entry answers to, so the session detects
    /// the meter instead (not serialized; the file keeps it until a meter
    /// is detected). The first frame tells the user.
    #[serde(skip)]
    pub(crate) unknown_saved_device: Option<String>,
    /// Keys this build doesn't know, from a newer build or a development
    /// one, kept so a save writes them back rather than deleting them. Last,
    /// so the fields above and the shared ones have taken theirs first. A
    /// newer build's key inside a nested group, such as the colours, is
    /// still lost, and a value this build can't read still fails the file.
    /// Kept as they were: a key a newer build reads alongside a field this
    /// build changed, and a key retired since, which a new key must not
    /// reuse under its old name.
    #[serde(flatten)]
    pub(crate) unknown: serde_json::Map<String, serde_json::Value>,
}

/// A settings file that could not be loaded: where it is, and where a copy
/// of it was kept before the first save writes over it — none when it could
/// not be read at all, or the copy failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadProblem {
    pub(crate) path: PathBuf,
    pub(crate) kept: Option<PathBuf>,
}

/// A settings file that could not be loaded, before anything is done about
/// it. [`Unreadable::keep`] logs it and keeps a copy; `main` calls it once
/// the command line has parsed, so `--help`, `--version` and a refused flag
/// leave no trace.
#[derive(Debug)]
pub(crate) struct Unreadable {
    path: PathBuf,
    error: dmm_shared::LoadError,
}

impl Unreadable {
    /// Log the failure and copy the file to `<file>.bad` beside it, before
    /// the first save writes over it: the problem the first frame reports.
    pub(crate) fn keep(self) -> LoadProblem {
        log::error!("{}; using the default settings", self.error);
        LoadProblem {
            kept: keep_copy(&self.path),
            path: self.path,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shared: SharedSettings {
                // No meter named: a fresh install works out which one is on
                // the cable rather than assuming the one we own.
                device_family: dmm_lib::protocol::registry::AUTO_DEVICE_ID.to_string(),
                ..SharedSettings::default()
            },
            theme: ThemeMode::Dark,
            named_theme: None,
            layouts: layouts::Layouts::default(),
            spec_fields: SpecFields::default(),
            query_device_name: true,
            auto_connect: true,
            always_on_top: false,
            hide_decorations: false,
            full_screen: false,
            zoom_pct: 100,
            density: None,
            sample_interval_ms: 0,
            max_samples: DEFAULT_MAX_SAMPLES,
            color_preset: ColorPreset::Default,
            color_overrides: ColorOverrides::default(),
            graph_lines: GraphLines::Patterned,
            last_seen_version: None,
            check_for_updates: default_check_for_updates(),
            announce_interval_secs: default_announce_interval_secs(),
            announce_only_focused: false,
            last_folder: None,
            window_size: None,
            window_maximized: false,
            histogram_width: histogram::STRIP_WIDTH,
            histogram_height: histogram::BAND_HEIGHT,
            hidden_series: BTreeSet::new(),
            capture_asks: BTreeMap::new(),
            meters: Meters::default(),
            keybindings: BTreeMap::new(),
            overrides: Overrides::default(),
            user_themes: Arc::default(),
            load_problem: None,
            unknown_saved_device: None,
            unknown: serde_json::Map::new(),
        }
    }
}

/// The user's settings file, which the themes folder and the update check's
/// cache sit beside. `None` under test, the one switch that keeps the suite
/// off the files of whoever runs it: a test that picks a setting saves it.
/// The crate's integration tests run no app, so they need no such switch.
pub(crate) fn settings_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    dmm_shared::config_path()
}

impl Settings {
    /// Whether the layout in use shows `panel`. The reading always is.
    pub(crate) fn shows(&self, panel: Panel) -> bool {
        self.layouts.current().shows(panel)
    }

    /// Show or hide `panel` in every layout. The reading stays shown.
    #[cfg(test)]
    pub(crate) fn set_shown(&mut self, panel: Panel, shown: bool) {
        for layout in self.layouts.all_mut() {
            layout.set_shown(panel, shown);
        }
    }

    /// Whether the Specifications panel is unfolded where it has a fold,
    /// in the layout in use.
    pub(crate) fn specs_expanded(&self) -> bool {
        self.layouts.current().specs_expanded
    }

    pub(crate) fn set_specs_expanded(&mut self, expanded: bool) {
        self.layouts.current_mut().specs_expanded = expanded;
    }

    /// The width kept for the first column of the layout in use.
    #[cfg(test)]
    pub(crate) fn side_column_width(&self) -> f32 {
        self.layouts.current().column_widths[0]
    }

    /// Keep `width` for every column of every layout.
    #[cfg(test)]
    pub(crate) fn set_side_column_width(&mut self, width: f32) {
        for layout in self.layouts.all_mut() {
            layout.column_widths.fill(width);
        }
    }

    /// The height kept for the recording panel where it shares a column
    /// with the graph, in the layout in use.
    pub(crate) fn recording_height(&self) -> f32 {
        self.layouts.current().recording_height
    }

    /// The largest the reading is drawn in the layout in use, in percent
    /// of its standard size.
    pub(crate) fn reading_zoom_pct(&self) -> u32 {
        self.layouts.current().reading_zoom_pct
    }

    pub(crate) fn set_recording_height(&mut self, height: f32) {
        self.layouts.current_mut().recording_height = height;
    }

    /// Keep `height` for the recording panel in every layout.
    #[cfg(test)]
    pub(crate) fn set_recording_heights(&mut self, height: f32) {
        for layout in self.layouts.all_mut() {
            layout.recording_height = height;
        }
    }

    /// Read the panel choices an older build kept into every layout: which
    /// panels show, the Specifications fold, the reading panel's width and
    /// the recording panel's height. The keys stay in the file as they
    /// were, among the ones this build does not know, so that build still
    /// finds them.
    fn seed_layouts(&mut self) {
        let old = &self.unknown;
        let flag = |key: &str| old.get(key).and_then(serde_json::Value::as_bool);
        let number = |key: &str| old.get(key).and_then(serde_json::Value::as_f64);
        let shown = [
            (Panel::Graph, flag("show_graph")),
            (Panel::Statistics, flag("show_stats")),
            (Panel::Recording, flag("show_recording")),
            (Panel::Specifications, flag("show_specs")),
        ];
        let expanded = flag("specs_expanded");
        let width = number("reading_panel_width");
        let height = number("recording_height");
        for layout in self.layouts.all_mut() {
            for (panel, shown) in shown {
                if let Some(shown) = shown {
                    layout.set_shown(panel, shown);
                }
            }
            if let Some(expanded) = expanded {
                layout.specs_expanded = expanded;
            }
            // The reading's column, where it has one beside the graph.
            if let Some(width) = width
                && layout.columns() > 1
            {
                layout.column_widths[0] = width as f32;
            }
            if let Some(height) = height {
                layout.recording_height = height as f32;
            }
        }
    }

    /// These settings with `panels` hidden.
    #[cfg(test)]
    pub(crate) fn hiding(mut self, panels: &[Panel]) -> Self {
        for panel in panels {
            self.set_shown(*panel, false);
        }
        self
    }

    /// The density in effect: the user's pick, else Touch on Android, where
    /// a finger is the pointer, and Compact elsewhere.
    pub(crate) fn density(&self) -> Density {
        self.density.unwrap_or(if cfg!(target_os = "android") {
            Density::Touch
        } else {
            Density::Compact
        })
    }

    /// Make `choice` the theme the user picked, for the file too: a mode
    /// sets the named theme aside, and a named theme brings its own mode,
    /// the fallback should its file go. Releases a `--theme` pin.
    pub(crate) fn pick_theme(&mut self, choice: ThemeChoice) {
        match choice {
            ThemeChoice::Mode(mode) => {
                self.theme = mode;
                self.named_theme = None;
            }
            ThemeChoice::Named(name) => {
                if let Some(theme) = named::find(&name, &self.user_themes.themes) {
                    self.theme = if theme.dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                }
                self.named_theme = Some(name);
            }
        }
        self.overrides.theme = None;
    }

    /// The named theme in use: `named_theme`, if it names a known theme.
    pub(crate) fn active_theme(&self) -> Option<&NamedTheme> {
        named::find(self.named_theme.as_deref()?, &self.user_themes.themes)
    }

    /// Build the palette for one theme mode from the preset and that mode's
    /// overrides — or, under a named theme, from its colours over the Default
    /// preset with the user's tweaks to it over those.
    ///
    /// The single place those fields meet: every widget that needs a color
    /// goes through here, so a preset switch or an override edit can't reach
    /// one part of the UI and miss another. A named theme applies only in its
    /// own mode, which is the mode the UI is in while it is active.
    pub(crate) fn theme_colors(&self, dark: bool) -> ThemeColors {
        let base = self.uncustomized_colors(dark);
        match self.color_tweaks(dark) {
            Some(tweaks) if *tweaks != PaletteOverrides::default() => {
                // Followers of a recoloured anchor move with it.
                let colors = links::apply(dark, &base, tweaks);
                ThemeColors::new(dark, base.preset(), &colors)
            }
            _ => base,
        }
    }

    /// The user's own changes to the palette in use: to the named theme, or
    /// to the preset in this mode.
    pub(crate) fn color_tweaks(&self, dark: bool) -> Option<&PaletteOverrides> {
        match self.active_theme() {
            Some(theme) if theme.dark == dark => self.color_overrides.for_theme(&theme.name),
            _ => Some(self.color_overrides.for_mode(dark)),
        }
    }

    /// The palette before the user's own changes: the preset, or the named
    /// theme's colours. What a swatch shows once its override is cleared,
    /// and what a follower keeps its relation to.
    pub(crate) fn uncustomized_colors(&self, dark: bool) -> ThemeColors {
        match self.active_theme() {
            Some(theme) if theme.dark == dark => {
                ThemeColors::new(dark, theme.preset, &theme.colors)
            }
            _ => ThemeColors::new(dark, self.color_preset, &PaletteOverrides::default()),
        }
    }

    /// The settings in the user's file, and what kept it from loading if
    /// it didn't, which [`Unreadable::keep`] then reports.
    pub(crate) fn load() -> (Self, Option<Unreadable>) {
        Self::load_from(settings_file().as_deref())
    }

    /// [`Settings::load`] from the file at `path`, or from none.
    fn load_from(path: Option<&Path>) -> (Self, Option<Unreadable>) {
        let (mut s, unreadable) = path.map(Self::read).unwrap_or_default();
        // A saved id keeps naming its meter, as written, so a save never
        // rewrites one this build doesn't know; an older config or a fresh
        // install falls through to detection instead of to a model the user
        // never picked. `--device` is applied in `App::new`.
        if s.shared.saved_device().is_none() {
            s.shared.device_family = dmm_lib::protocol::registry::AUTO_DEVICE_ID.to_string();
        }
        s.sanitize();
        (s, unreadable)
    }

    /// The settings in the file at `path`: the defaults when there is none,
    /// and when it can't be loaded, with why. One bad value fails the whole
    /// file, and the first save writes over it, so [`Unreadable::keep`]
    /// copies a file that can't be loaded to `<file>.bad` — one that can't
    /// be opened at all fails the copy too.
    fn read(path: &Path) -> (Self, Option<Unreadable>) {
        match dmm_shared::load_json::<Settings>(path) {
            Ok(found) => (found.unwrap_or_default(), None),
            Err(error) => (
                Settings::default(),
                Some(Unreadable {
                    path: path.to_path_buf(),
                    error,
                }),
            ),
        }
    }

    /// Pull values a hand-edited config file could put out of range back in.
    ///
    /// Separate from `load()` so it is testable without a config file on
    /// disk, and so every future clamp has one place to live.
    fn sanitize(&mut self) {
        self.max_samples = self.max_samples.clamp(MIN_MAX_SAMPLES, MAX_MAX_SAMPLES);
        // No ceiling on the window: eframe clamps it to the largest monitor.
        // JSON has no NaN, so these need no finiteness check.
        self.window_size = self
            .window_size
            .filter(|&[w, h]| w >= MIN_WINDOW_SIZE[0] && h >= MIN_WINDOW_SIZE[1]);
        if self.layouts.take_unsaved() {
            self.seed_layouts();
        }
        self.layouts.sanitize();
        self.histogram_width = self.histogram_width.max(histogram::MIN_STRIP_WIDTH);
        self.histogram_height = self.histogram_height.max(histogram::MIN_BAND_HEIGHT);
    }

    /// Write the settings to the user's config file; nowhere under test
    /// ([`settings_file`]).
    pub fn save(&self) {
        if let Some(path) = settings_file() {
            match self.file_contents() {
                Ok(json) => {
                    // Atomic (.tmp + fsync + rename) so a kill or disk-full
                    // mid-write can't corrupt the existing config file.
                    if let Err(e) = dmm_shared::write_atomic(&path, json.as_bytes()) {
                        log::warn!("failed to save settings to {}: {e}", path.display());
                    }
                }
                Err(e) => log::warn!("failed to serialize the settings: {e}"),
            }
        }
    }

    /// What [`Settings::save`] writes: the CLI-overridden fields as they were
    /// before the override, so a flag changes this session, never the file.
    fn file_contents(&self) -> serde_json::Result<String> {
        let mut to_save = self.clone();
        if let Some(ref original) = self.overrides.device_family {
            to_save.shared.device_family = original.clone();
        }
        if let Some(ref original) = self.overrides.mock_mode {
            to_save.shared.mock_mode = original.clone();
        }
        if let Some((mode, ref named)) = self.overrides.theme {
            to_save.theme = mode;
            to_save.named_theme = named.clone();
        }
        if let Some(original) = self.overrides.bluetooth {
            to_save.shared.bluetooth = original;
        }
        serde_json::to_string_pretty(&to_save)
    }
}

/// Copy the settings file at `path` to `<file>.bad` beside it, replacing an
/// older copy: where it went, or `None` if it could not be copied.
fn keep_copy(path: &Path) -> Option<PathBuf> {
    let mut name = path.as_os_str().to_owned();
    name.push(".bad");
    let copy = PathBuf::from(name);
    match std::fs::read(path).and_then(|bytes| dmm_shared::write_atomic(&copy, &bytes)) {
        Ok(()) => {
            log::warn!("kept a copy of the settings file as {}", copy.display());
            Some(copy)
        }
        Err(e) => {
            log::error!(
                "failed to copy the settings file to {}: {e}",
                copy.display()
            );
            None
        }
    }
}

/// How long a deferred save waits after the last change.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// Saves the settings once they stop changing, [`SAVE_DELAY`] after the
/// last change: a colour drag changes them every frame, and each write is an
/// fsync. [`DeferredSave::check`] runs once a frame and compares what the
/// file would hold with the last check, so no control has to ask for its
/// save, and a new one can't forget to.
///
/// Real time, not the session clock: this is UI cadence.
pub(crate) struct DeferredSave {
    due: Option<Instant>,
    /// What [`Settings::save`] would have written at the last check.
    seen: Option<String>,
}

/// What [`DeferredSave::poll`] asks of the caller this frame.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SaveDue {
    /// Nothing is owed.
    Idle,
    /// A save is owed in this long; ask for a frame then.
    Wait(Duration),
    /// Save now.
    Now,
}

impl DeferredSave {
    /// Nothing owed for `settings` as they are: they came from the file, or
    /// from flags the file never takes.
    pub(crate) fn new(settings: &Settings) -> Self {
        Self {
            due: None,
            seen: settings.file_contents().ok(),
        }
    }

    /// Owe a save if `settings` would write something else than at the last
    /// check. It changes the file, not the session alone: a CLI-overridden
    /// field is not saved, and a choice that clears the override is.
    pub(crate) fn check(&mut self, settings: &Settings, now: Instant) {
        let contents = settings.file_contents().ok();
        if contents != self.seen {
            self.seen = contents;
            self.due = Some(now + SAVE_DELAY);
        }
    }

    /// `Now` once, when the delay has run out; the caller saves.
    pub(crate) fn poll(&mut self, now: Instant) -> SaveDue {
        match self.due {
            None => SaveDue::Idle,
            Some(due) if due <= now => {
                self.due = None;
                SaveDue::Now
            }
            // `checked_duration_since`: a backward clock jump must not panic.
            Some(due) => SaveDue::Wait(due.checked_duration_since(now).unwrap_or_default()),
        }
    }

    /// Whether a save is still owed (quit before the delay ran out).
    pub(crate) fn take_pending(&mut self) -> bool {
        self.due.take().is_some()
    }
}

#[cfg(test)]
mod tests;
