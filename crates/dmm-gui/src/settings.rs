pub(crate) mod layouts;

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
/// draws the panel narrower (`column_widths` in `app/layout.rs`).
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

fn default_announce_quiet_below_mv() -> u32 {
    crate::a11y::AnnouncePolicy::DEFAULT_QUIET_BELOW_MV
}

fn default_announce_smaller_units() -> bool {
    true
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
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Keep the window above all other windows.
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
    /// Volts under this, in millivolts, are what open leads pick up: a
    /// change among them is not announced. 0 announces them.
    #[serde(default = "default_announce_quiet_below_mv")]
    pub announce_quiet_below_mv: u32,
    /// Say a value below 1 in the next smaller unit, 0.105 V as 105 mV.
    #[serde(default = "default_announce_smaller_units")]
    pub announce_smaller_units: bool,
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
    /// Sub-value traces switched off with the graph's **Show:** chips, by
    /// label. Remembered, unlike the plotted series: hiding a trace loses no
    /// reading, and its chip still lists it, unlit.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden_series: BTreeSet<String>,
    /// The experimental meters this machine has read, by registry id: what
    /// decides when each one's capture ask shows, and whether it was
    /// dismissed (`App::show_capture_ask`). Kept here and sent nowhere.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capture_asks: BTreeMap<String, CaptureAsk>,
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
            announce_quiet_below_mv: default_announce_quiet_below_mv(),
            announce_smaller_units: default_announce_smaller_units(),
            last_folder: None,
            window_size: None,
            window_maximized: false,
            histogram_width: histogram::STRIP_WIDTH,
            histogram_height: histogram::BAND_HEIGHT,
            hidden_series: BTreeSet::new(),
            capture_asks: BTreeMap::new(),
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
    pub fn theme_colors(&self, dark: bool) -> ThemeColors {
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
    pub fn load() -> (Self, Option<Unreadable>) {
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
mod tests {
    use super::*;

    /// A key a newer build wrote survives this build's save, written once;
    /// the shared keys and this build's own still land in their fields.
    #[test]
    fn a_save_keeps_the_keys_a_newer_build_wrote() {
        let s: Settings = serde_json::from_str(
            r#"{"theme":"Light","device_family":"ut61eplus","future_key":{"a":1}}"#,
        )
        .unwrap();
        assert_eq!(s.theme, ThemeMode::Light);
        assert_eq!(s.shared.device_family, "ut61eplus");
        assert_eq!(s.unknown.keys().collect::<Vec<_>>(), ["future_key"]);

        let saved = s.file_contents().unwrap();
        let back: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(back["future_key"], serde_json::json!({"a": 1}));
        assert_eq!(saved.matches("\"theme\"").count(), 1, "{saved}");
        assert_eq!(saved.matches("\"device_family\"").count(), 1, "{saved}");
    }

    /// A file that can't be parsed, as JSON or as these settings, loads as
    /// the defaults with the problem reported, and once kept is copied to
    /// `.bad` beside itself, byte for byte, over an older copy, the original
    /// left in place.
    #[test]
    fn a_broken_settings_file_is_kept_as_bad() {
        for (name, contents) in [
            ("json", r#"{"theme": "Light","#),
            ("enum", r#"{"theme": "Sepia", "show_graph": false}"#),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            let bad = dir.path().join("settings.json.bad");
            std::fs::write(&bad, "an older copy").unwrap();
            std::fs::write(&path, contents).unwrap();
            let (s, unreadable) = Settings::read(&path);
            assert_eq!(
                std::fs::read_to_string(&bad).unwrap(),
                "an older copy",
                "{name}: copied before it was kept"
            );
            assert_eq!(
                unreadable.map(Unreadable::keep),
                Some(LoadProblem {
                    path: path.clone(),
                    kept: Some(bad.clone()),
                }),
                "{name}"
            );
            assert_eq!(s.theme, ThemeMode::Dark, "{name}: not the defaults");
            assert!(s.shows(Panel::Graph), "{name}: not the defaults");
            assert_eq!(std::fs::read_to_string(&bad).unwrap(), contents, "{name}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), contents, "{name}");
        }
    }

    /// A file that isn't UTF-8 fails to read as text, and is kept as `.bad`
    /// all the same, byte for byte, the original left in place.
    #[test]
    fn a_settings_file_that_is_not_text_is_kept_as_bad() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let bad = dir.path().join("settings.json.bad");
        let contents = b"{\"theme\": \"\xff\"}";
        std::fs::write(&path, contents).unwrap();
        let (s, unreadable) = Settings::read(&path);
        assert!(!bad.exists(), "copied before it was kept");
        assert_eq!(
            unreadable.map(Unreadable::keep),
            Some(LoadProblem {
                path: path.clone(),
                kept: Some(bad.clone()),
            })
        );
        assert_eq!(s.theme, ThemeMode::Dark, "not the defaults");
        assert_eq!(std::fs::read(&bad).unwrap(), contents);
        assert_eq!(std::fs::read(&path).unwrap(), contents);
    }

    /// A file that is there but can't be read is reported, with no copy.
    #[test]
    fn an_unreadable_settings_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in the file's place: it exists, and reading it fails.
        let path = dir.path().join("settings.json");
        std::fs::create_dir(&path).unwrap();
        let (_, unreadable) = Settings::read(&path);
        assert_eq!(
            unreadable.map(Unreadable::keep),
            Some(LoadProblem {
                path: path.clone(),
                kept: None,
            })
        );
        assert!(!dir.path().join("settings.json.bad").exists());
    }

    /// A good file, or none, is no problem and leaves no copy.
    #[test]
    fn a_good_or_missing_settings_file_is_no_problem() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (s, unreadable) = Settings::read(&path);
        assert!(unreadable.is_none(), "missing");
        assert_eq!(s.theme, ThemeMode::Dark, "missing: not the defaults");
        std::fs::write(&path, r#"{"theme": "Light"}"#).unwrap();
        let (s, unreadable) = Settings::read(&path);
        assert!(unreadable.is_none(), "valid");
        assert_eq!(s.theme, ThemeMode::Light, "valid: not read");
        assert!(!dir.path().join("settings.json.bad").exists());
    }

    /// What loading adds to the file's values: a file that saved no meter
    /// detects one, an id saved stays as written even where this build
    /// knows no such meter, and a value out of range is pulled back in.
    #[test]
    fn loading_detects_an_unsaved_meter_and_pulls_values_in_range() {
        use dmm_lib::protocol::registry::AUTO_DEVICE_ID;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"max_samples": 5, "device_family": ""}"#).unwrap();
        let (s, unreadable) = Settings::load_from(Some(&path));
        assert!(unreadable.is_none());
        assert_eq!(s.max_samples, MIN_MAX_SAMPLES);
        assert_eq!(s.shared.device_family, AUTO_DEVICE_ID);

        for saved in ["ut61eplus", "a-meter-from-a-later-build"] {
            let contents = format!(r#"{{"device_family": "{saved}"}}"#);
            std::fs::write(&path, contents).unwrap();
            let (s, _) = Settings::load_from(Some(&path));
            assert_eq!(s.shared.device_family, saved);
        }

        let (s, unreadable) = Settings::load_from(None);
        assert!(unreadable.is_none());
        assert_eq!(s.shared.device_family, AUTO_DEVICE_ID, "no file");
        assert_eq!(s.max_samples, DEFAULT_MAX_SAMPLES);
    }

    /// The suite never reads or writes the settings file of whoever runs it,
    /// nor the files beside it, which are found from it.
    #[test]
    fn the_suite_never_reaches_the_users_files() {
        assert_eq!(settings_file(), None);
        assert_eq!(crate::theme::named::user_dir(), None);
    }

    /// A drag that keeps changing the colour saves once, half a second
    /// after it stops. Explicit instants: nothing here touches the real
    /// settings file.
    #[test]
    fn a_colour_drag_saves_once_after_it_settles() {
        let ms = Duration::from_millis;
        let t0 = Instant::now();
        let mut s = Settings::default();
        let mut save = DeferredSave::new(&s);
        save.check(&s, t0);
        assert_eq!(save.poll(t0), SaveDue::Idle, "nothing changed");
        s.color_overrides.dark.accent = Some(HexColor(Color32::from_rgb(1, 2, 3)));
        save.check(&s, t0);
        assert_eq!(save.poll(t0 + ms(200)), SaveDue::Wait(ms(300)));
        save.check(&s, t0 + ms(300));
        assert_eq!(save.poll(t0 + ms(300)), SaveDue::Wait(ms(200)), "unchanged");
        s.color_overrides.dark.accent = Some(HexColor(Color32::from_rgb(4, 5, 6)));
        save.check(&s, t0 + ms(400));
        assert_eq!(save.poll(t0 + ms(600)), SaveDue::Wait(ms(300)));
        assert_eq!(save.poll(t0 + ms(900)), SaveDue::Now, "exactly due");
        save.check(&s, t0 + ms(1000));
        assert_eq!(save.poll(t0 + ms(1000)), SaveDue::Idle);
    }

    /// Quitting mid-delay still owes the save, once.
    #[test]
    fn a_pending_save_is_taken_once() {
        let mut s = Settings::default();
        let mut save = DeferredSave::new(&s);
        assert!(!save.take_pending());
        s.zoom_pct = 150;
        save.check(&s, Instant::now());
        assert!(save.take_pending());
        assert!(!save.take_pending());
    }

    /// Any field the file holds is saved when it changes, with no call
    /// from the control that changed it; a CLI override is not, until a
    /// choice clears it.
    #[test]
    fn a_change_to_the_file_is_owed_a_save() {
        let owed = |save: &mut DeferredSave, s: &Settings| {
            save.check(s, Instant::now());
            save.take_pending()
        };
        let mut s = Settings::default();
        let mut save = DeferredSave::new(&s);
        s.set_shown(Panel::Statistics, false);
        assert!(owed(&mut save, &s), "a top-level field");
        s.shared.language = "fr".to_string();
        assert!(owed(&mut save, &s), "a shared field");
        s.hidden_series.insert("Max".to_string());
        assert!(owed(&mut save, &s), "a collection");
        assert!(!owed(&mut save, &s), "saved, then unchanged");

        s.overrides.mock_mode = Some(s.shared.mock_mode.clone());
        s.shared.mock_mode = "dcv".to_string();
        assert!(!owed(&mut save, &s), "under a flag: the file keeps its own");
        s.overrides.mock_mode = None;
        assert!(owed(&mut save, &s), "picked: the file takes it");
        s.load_problem = Some(LoadProblem {
            path: PathBuf::new(),
            kept: None,
        });
        assert!(!owed(&mut save, &s), "not in the file");
    }

    /// Every field is on unless the user turned it off, including one a
    /// later release adds to the panel.
    #[test]
    fn a_missing_spec_field_is_shown() {
        let s: Settings = serde_json::from_str(r#"{"spec_fields":{"notes":false}}"#).unwrap();
        assert_eq!(
            s.spec_fields,
            SpecFields {
                notes: false,
                ..SpecFields::default()
            }
        );
    }

    /// A capture is asked for three days after the meter's first reading,
    /// never once dismissed, and a clock set back only delays it.
    #[test]
    fn a_capture_is_asked_for_after_three_days() {
        let first_used: jiff::Timestamp = "2026-11-01T08:15:02Z".parse().unwrap();
        let after = |hours| first_used + jiff::SignedDuration::from_hours(hours);
        let ask = CaptureAsk {
            first_used,
            dismissed: false,
        };
        assert!(!ask.is_due(after(71)));
        assert!(ask.is_due(after(72)));
        assert!(!ask.is_due(after(-100)), "the clock was set back");
        let dismissed = CaptureAsk {
            dismissed: true,
            ..ask
        };
        assert!(!dismissed.is_due(after(1000)));
    }

    /// The meters read are kept by id with the time of the first reading; a
    /// file from before has none, and none writes nothing.
    #[test]
    fn the_capture_asks_round_trip() {
        let old: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(old.capture_asks.is_empty());
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("capture_asks"), "{json}");

        let json = r#"{"capture_asks":{"ut8803":{"first_used":"2026-11-01T08:15:02Z"}}}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        let ask = &s.capture_asks["ut8803"];
        assert!(!ask.dismissed);
        let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(again.capture_asks, s.capture_asks);
    }

    /// A file from before hidden traces were remembered hides none, and an
    /// empty set writes nothing. Nor did it choose solid lines.
    #[test]
    fn no_hidden_traces_by_default() {
        let s: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(s.hidden_series.is_empty());
        assert_eq!(s.graph_lines, GraphLines::Patterned);
        let json = serde_json::to_string(&Settings::default()).unwrap();
        assert!(!json.contains("hidden_series"), "{json}");
    }

    /// Until the user picks, Touch on Android and Compact elsewhere; a pick
    /// holds on either.
    #[test]
    fn density_follows_the_platform_until_picked() {
        let mut s = Settings::default();
        let platform = if cfg!(target_os = "android") {
            Density::Touch
        } else {
            Density::Compact
        };
        assert_eq!(s.density(), platform);
        for picked in [Density::Compact, Density::Touch] {
            s.density = Some(picked);
            assert_eq!(s.density(), picked);
        }
    }

    #[test]
    fn default_settings() {
        let s = Settings::default();
        assert!(Panel::ALL.into_iter().all(|p| s.shows(p)));
        assert!(s.specs_expanded());
        assert!(s.query_device_name);
        assert_eq!(s.theme, ThemeMode::Dark);
    }

    /// A fresh install names no meter: the device it opens is the one that
    /// answers, not the family whose tables happen to be the fallback.
    #[test]
    fn the_default_device_is_auto_detect() {
        assert_eq!(
            Settings::default().shared.device_family,
            dmm_lib::protocol::registry::AUTO_DEVICE_ID
        );
        // And a config file written before the field existed lands there too,
        // rather than on a model the user never picked.
        let s: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        let pick = dmm_shared::session::resolve_device(None, Some(&s.shared)).unwrap();
        assert_eq!(pick.id(), dmm_lib::protocol::registry::AUTO_DEVICE_ID);
    }

    #[test]
    fn shared_field_serializes_at_top_level() {
        // Guardrail against accidental #[serde(flatten)] removal: the
        // on-disk JSON must keep `device_family` as a top-level field so
        // dmm-cli's SharedSettings deserialize continues to work.
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            json.contains("\"device_family\":"),
            "device_family must be a top-level field, got: {json}"
        );
        assert!(
            !json.contains("\"shared\":"),
            "shared substruct should be flattened away, got: {json}"
        );
    }

    #[test]
    fn shared_settings_crate_can_read_gui_written_json() {
        // The core of the shared-schema contract: a JSON blob written by
        // the GUI must deserialize cleanly into dmm_shared::SharedSettings
        // with the correct device_family. If the contract drifts, this test
        // fails loudly instead of the CLI silently falling through to the
        // default device.
        let s = Settings {
            shared: SharedSettings {
                device_family: "vc880".to_string(),
                ..SharedSettings::default()
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let shared: dmm_shared::SharedSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(shared.device_family, "vc880");
    }

    /// The other way round: a file `dmm-cli config` made, holding only the
    /// shared keys that were set, loads with its values and the defaults.
    #[test]
    fn a_file_dmm_cli_wrote_loads() {
        let json = r#"{
            "device_family": "ut61eplus",
            "bluetooth": false,
            "bluetooth_device": {
                "selector": "12:34:56:78:9A:BC",
                "name": "12:34:56:78:9A:BC",
                "report_asked": false
            }
        }"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.shared.device_family, "ut61eplus");
        assert!(!s.shared.bluetooth);
        let device = s.shared.bluetooth_device.expect("the device chosen");
        assert_eq!(device.selector, "12:34:56:78:9A:BC");
        assert_eq!(s.theme, Settings::default().theme);
    }

    /// A file written before shortcuts could be changed has no
    /// `keybindings`, and one that never changed a key gets none written.
    #[test]
    fn keybindings_are_only_in_a_file_that_changed_one() {
        let old: Settings = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(old.keybindings.is_empty());
        let saved = old.file_contents().unwrap();
        assert!(!saved.contains("keybindings"), "{saved}");

        // An empty list is a choice — no key — and is kept as one.
        let unbound: Settings = serde_json::from_str(r#"{"keybindings":{"connect":[]}}"#).unwrap();
        assert_eq!(unbound.keybindings["connect"], Vec::<String>::new());
        let saved: serde_json::Value =
            serde_json::from_str(&unbound.file_contents().unwrap()).unwrap();
        assert_eq!(saved["keybindings"], serde_json::json!({"connect": []}));
    }

    #[test]
    fn settings_roundtrip() {
        let mut s = Settings {
            shared: SharedSettings {
                device_family: "ut8803".to_string(),
                bluetooth: false,
                mock_mode: "dcv".to_string(),
                language: "fr".to_string(),
                bluetooth_device: Some(dmm_shared::BluetoothDevice {
                    selector: "12:34:56:78:9A:BC".to_string(),
                    name: "CM2100B".to_string(),
                    report_asked: true,
                }),
            },
            theme: ThemeMode::Light,
            named_theme: Some("Desert".to_string()),
            spec_fields: SpecFields {
                notes: false,
                ..SpecFields::default()
            },
            query_device_name: false,
            auto_connect: false,
            always_on_top: true,
            hide_decorations: true,
            full_screen: true,
            zoom_pct: 150,
            density: Some(Density::Touch),
            sample_interval_ms: 500,
            max_samples: 2_000_000,
            color_preset: ColorPreset::HighContrast,
            color_overrides: ColorOverrides::default(),
            graph_lines: GraphLines::Solid,
            layouts: layouts::Layouts::default(),
            last_seen_version: Some("0.3.0".to_string()),
            check_for_updates: false,
            announce_interval_secs: None,
            announce_only_focused: true,
            announce_quiet_below_mv: 10,
            announce_smaller_units: false,
            last_folder: Some(PathBuf::from("/data/bench")),
            window_size: Some([1300.0, 900.0]),
            window_maximized: true,
            histogram_width: 120.0,
            histogram_height: 70.0,
            hidden_series: BTreeSet::from(["Period".to_string()]),
            capture_asks: BTreeMap::from([(
                "ut8803".to_string(),
                CaptureAsk {
                    first_used: jiff::Timestamp::UNIX_EPOCH,
                    dismissed: true,
                },
            )]),
            keybindings: BTreeMap::from([
                ("pause".to_string(), vec!["F14".to_string()]),
                ("connect".to_string(), Vec::new()),
            ]),
            overrides: Overrides::default(),
            user_themes: Arc::default(),
            load_problem: None,
            unknown_saved_device: None,
            unknown: serde_json::Map::from_iter([("future".to_string(), serde_json::json!(1))]),
        };
        for panel in [Panel::Graph, Panel::Recording, Panel::Specifications] {
            s.set_shown(panel, false);
        }
        s.set_specs_expanded(false);
        s.set_side_column_width(300.0);
        s.set_recording_heights(200.0);
        let json = serde_json::to_string(&s).unwrap();
        let deserialized: Settings = serde_json::from_str(&json).unwrap();
        // Every field this build writes is one it reads back as its own.
        assert_eq!(deserialized.unknown, s.unknown);
        assert_eq!(deserialized.hidden_series, s.hidden_series);
        assert_eq!(deserialized.capture_asks, s.capture_asks);
        assert_eq!(deserialized.keybindings, s.keybindings);
        assert_eq!(deserialized.graph_lines, GraphLines::Solid);
        assert_eq!(deserialized.density, Some(Density::Touch));
        assert_eq!(deserialized.theme, ThemeMode::Light);
        assert_eq!(deserialized.named_theme.as_deref(), Some("Desert"));
        assert!(!deserialized.shows(Panel::Graph));
        assert!(deserialized.shows(Panel::Statistics));
        assert!(!deserialized.shows(Panel::Recording));
        assert!(!deserialized.shows(Panel::Specifications));
        assert!(!deserialized.specs_expanded());
        assert!(!deserialized.spec_fields.notes);
        assert!(deserialized.spec_fields.input_impedance);
        assert_eq!(
            deserialized.shared.bluetooth_device,
            s.shared.bluetooth_device
        );
        // A choice written by hand with a key missing still loads.
        let partial: Settings =
            serde_json::from_str(r#"{"bluetooth_device": {"selector": "12:34:56:78:9A:BC"}}"#)
                .unwrap();
        assert_eq!(partial.shared.bluetooth_device.unwrap().name, "");
        assert!(deserialized.shared.bluetooth_device.is_some());
        assert!(deserialized.always_on_top);
        assert!(deserialized.hide_decorations);
        assert!(deserialized.full_screen);
        assert_eq!(deserialized.zoom_pct, 150);
        assert_eq!(deserialized.sample_interval_ms, 500);
        assert_eq!(deserialized.max_samples, 2_000_000);
        assert_eq!(deserialized.color_preset, ColorPreset::HighContrast);
        assert_eq!(deserialized.shared.device_family, "ut8803");
        assert!(!deserialized.shared.bluetooth);
        assert_eq!(deserialized.shared.language, "fr");
        assert!(!deserialized.check_for_updates);
        assert_eq!(deserialized.announce_interval_secs, None, "Never survives");
        assert!(deserialized.announce_only_focused);
        assert_eq!(deserialized.announce_quiet_below_mv, 10);
        assert!(!deserialized.announce_smaller_units);
        assert_eq!(
            deserialized.last_folder.as_deref(),
            Some(std::path::Path::new("/data/bench"))
        );
        assert_eq!(deserialized.window_size, Some([1300.0, 900.0]));
        assert!(deserialized.window_maximized);
        assert_eq!(deserialized.side_column_width(), 300.0);
        assert_eq!(deserialized.recording_height(), 200.0);
        assert_eq!(deserialized.layouts, s.layouts);
        assert_eq!(deserialized.histogram_width, 120.0);
        assert_eq!(deserialized.histogram_height, 70.0);
    }

    #[test]
    fn settings_deserialize_from_partial_json() {
        // Missing fields should get defaults via #[serde(default)]
        let json = r#"{"theme":"Light"}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.theme, ThemeMode::Light);
        // All other fields should have default values
        assert!(s.shows(Panel::Graph));
        assert!(s.auto_connect);
        // A config file written before the Specifications panel could fold
        // opens it unfolded, as it always showed.
        assert!(s.specs_expanded());
        assert_eq!(s.spec_fields, SpecFields::default());
        assert_eq!(s.zoom_pct, 100);
        // One written before Density existed never picked one: the
        // platform's default applies.
        assert_eq!(s.density, None);
        assert_eq!(s.sample_interval_ms, 0);
        // One written before readings were paced announces every 5 s, not
        // never (a missing field is not a `null`).
        assert_eq!(s.announce_interval_secs, Some(5));
        assert!(!s.announce_only_focused);
        assert_eq!(s.announce_quiet_below_mv, 100);
        assert!(s.announce_smaller_units);
        // A config file written before the buffer became configurable must
        // land on the default bound, not on zero.
        assert_eq!(s.max_samples, DEFAULT_MAX_SAMPLES);
        // Color fields default correctly
        assert_eq!(s.named_theme, None);
        assert_eq!(s.color_preset, ColorPreset::Default);
        assert_eq!(s.color_overrides, ColorOverrides::default());
        // New optional fields default to None
        assert!(s.last_seen_version.is_none());
        assert!(s.last_folder.is_none());
        // A config file written before update checks existed has them on,
        // as a fresh install does.
        assert!(s.check_for_updates);
        // A config file written before the layout was kept opens at the
        // default layout, not at zero-sized panels.
        assert_eq!(s.window_size, None);
        assert!(!s.window_maximized);
        assert_eq!(s.layouts, layouts::Layouts::default());
    }

    /// A file an older build wrote has no layouts: its panel choices carry
    /// over to every layout, and its keys stay in the file for that build.
    #[test]
    fn an_older_files_panel_choices_seed_the_layouts() {
        let json = r#"{"show_graph": false, "show_stats": false, "specs_expanded": false,
            "reading_panel_width": 320, "recording_height": 200}"#;
        let mut s: Settings = serde_json::from_str(json).unwrap();
        s.sanitize();
        for layout in s.layouts.all() {
            assert!(!layout.shows(Panel::Graph));
            assert!(!layout.shows(Panel::Statistics));
            assert!(layout.shows(Panel::Recording), "not in the file");
            assert!(!layout.specs_expanded);
            // The reading's column where it has one, and no other.
            let default = layouts::Layout::default_for(layout.columns());
            assert_eq!(layout.column_widths[1..], default.column_widths[1..]);
            let reading = if layout.columns() > 1 {
                320.0
            } else {
                default.column_widths[0]
            };
            assert_eq!(layout.column_widths[0], reading);
            assert_eq!(layout.recording_height, 200.0);
        }
        let written = serde_json::to_value(&s).unwrap();
        assert_eq!(written["show_graph"], false);
        assert_eq!(written["reading_panel_width"], 320);
        assert_eq!(written["layouts"]["columns"][1]["hidden"][0], "statistics");
        assert!(written["layouts"]["columns"][1].get("panels").is_none());

        // Once the file has layouts, the old keys beside them say nothing:
        // the panel shown again since stays shown.
        s.set_shown(Panel::Graph, true);
        let json = serde_json::to_string(&s).unwrap();
        let mut again: Settings = serde_json::from_str(&json).unwrap();
        again.sanitize();
        assert!(again.shows(Panel::Graph));
        assert_eq!(again.layouts, s.layouts);
    }

    /// Layouts that cannot be read at all cost the layouts, not the file.
    #[test]
    fn unreadable_layouts_fall_back_to_the_defaults() {
        for layouts in [
            r#""wide""#,
            "7",
            r#"{"columns": 3}"#,
            r#"{"two_from": "x"}"#,
        ] {
            let json =
                format!(r#"{{"theme": "Light", "show_stats": false, "layouts": {layouts}}}"#);
            let mut s: Settings = serde_json::from_str(&json).unwrap();
            s.sanitize();
            assert_eq!(s.theme, ThemeMode::Light, "{layouts}");
            assert!(!s.shows(Panel::Statistics), "{layouts}: from the old key");
            assert!(s.shows(Panel::Graph), "{layouts}");
        }
    }

    /// A hand-edited layout lands on sizes the window and panels can take.
    #[test]
    fn a_hand_edited_layout_is_pulled_back_in() {
        let mut s: Settings = serde_json::from_str(
            r#"{"window_size":[50,40],"reading_panel_width":9000,"recording_height":-5}"#,
        )
        .unwrap();
        s.sanitize();
        assert_eq!(s.window_size, None, "below the smallest window");
        assert_eq!(s.side_column_width(), SIDE_PANEL_MAX_WIDTH);
        assert_eq!(s.recording_height(), MIN_RECORDING_HEIGHT);
        let mut s: Settings =
            serde_json::from_str(r#"{"window_size":[5000,3000],"reading_panel_width":10}"#)
                .unwrap();
        s.sanitize();
        assert_eq!(s.window_size, Some([5000.0, 3000.0]), "eframe clamps it");
        assert_eq!(s.side_column_width(), SIDE_PANEL_MIN_WIDTH);
        let mut s: Settings =
            serde_json::from_str(r#"{"histogram_width":0,"histogram_height":-5}"#).unwrap();
        s.sanitize();
        assert_eq!(s.histogram_width, histogram::MIN_STRIP_WIDTH);
        assert_eq!(s.histogram_height, histogram::MIN_BAND_HEIGHT);
    }

    /// The settings row only offers sane sizes, but the file is editable by
    /// hand and a two-digit bound would look like a broken graph.
    #[test]
    fn a_hand_edited_buffer_size_is_floored() {
        let mut s: Settings = serde_json::from_str(r#"{"max_samples":5}"#).unwrap();
        assert_eq!(s.max_samples, 5, "serde takes the file at its word");
        s.sanitize();
        assert_eq!(s.max_samples, MIN_MAX_SAMPLES);
    }

    /// The other end of the same problem: a slipped digit asking for a buffer
    /// no machine holds would fill memory until the process is killed.
    #[test]
    fn a_hand_edited_buffer_size_is_capped() {
        let mut s: Settings = serde_json::from_str(r#"{"max_samples":100000000000}"#).unwrap();
        s.sanitize();
        assert_eq!(s.max_samples, MAX_MAX_SAMPLES);
        // A size beyond the chips but within reason is left alone.
        let mut s: Settings = serde_json::from_str(r#"{"max_samples":8000000}"#).unwrap();
        s.sanitize();
        assert_eq!(s.max_samples, 8_000_000);
    }

    #[test]
    fn sample_counts_read_as_the_chips_label_them() {
        assert_eq!(format_sample_count(999), "999");
        assert_eq!(format_sample_count(1_000), "1K");
        assert_eq!(format_sample_count(100_000), "100K");
        assert_eq!(format_sample_count(500_000), "500K");
        assert_eq!(format_sample_count(1_000_000), "1M");
        assert_eq!(format_sample_count(1_500_000), "1.5M");
        assert_eq!(format_sample_count(5_000_000), "5M");
    }

    /// Both copies of the stream are counted, and the recording's share grows
    /// with the meter's sub-values: 500K × (48 + 340 + 4 × 140) bytes.
    #[test]
    fn memory_estimate_counts_graph_and_recording() {
        assert_eq!(buffer_memory_estimate(500_000, 0, 4), "\u{2248}474 MB");
    }

    #[test]
    fn hex_color_roundtrip_rgb() {
        let color = HexColor(Color32::from_rgb(0xFF, 0x88, 0x00));
        let json = serde_json::to_string(&color).unwrap();
        assert_eq!(json, r##""#FF8800""##);
        let parsed: HexColor = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, color);
    }

    #[test]
    fn hex_color_roundtrip_rgba() {
        let color = HexColor(Color32::from_rgba_premultiplied(0x64, 0xC8, 0xFF, 0x80));
        let json = serde_json::to_string(&color).unwrap();
        assert_eq!(json, r##""#64C8FF80""##);
        let parsed: HexColor = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, color);
    }

    #[test]
    fn hex_color_lowercase_accepted() {
        let parsed: HexColor = serde_json::from_str(r##""#ff8800""##).unwrap();
        assert_eq!(parsed.0, Color32::from_rgb(0xFF, 0x88, 0x00));
    }

    #[test]
    fn hex_color_invalid_no_hash() {
        let result: Result<HexColor, _> = serde_json::from_str(r#""FF8800""#);
        assert!(result.is_err());
    }

    #[test]
    fn hex_color_invalid_length() {
        let result: Result<HexColor, _> = serde_json::from_str(r##""#FFF""##);
        assert!(result.is_err());
    }

    /// A multi-byte character can make the string six *bytes* long while being
    /// shorter in characters; slicing it by byte index used to panic.
    #[test]
    fn hex_color_non_ascii_errors_instead_of_panicking() {
        for json in [r##""#€345""##, r##""#€€""##, r##""#ÿÿÿÿ""##] {
            let result: Result<HexColor, _> = serde_json::from_str(json);
            assert!(result.is_err(), "{json} should be rejected");
        }
    }

    #[test]
    fn hex_color_rejects_signed_digits() {
        let result: Result<HexColor, _> = serde_json::from_str(r##""#+1+2+3""##);
        assert!(result.is_err());
    }

    /// A bad color value must surface as a deserialization error so `load()`
    /// can fall back to defaults, rather than unwinding out of serde.
    #[test]
    fn settings_with_invalid_color_errors_rather_than_panicking() {
        let json = r##"{"color_overrides":{"dark":{"graph_line":"#€345"}}}"##;
        let parsed: Result<Settings, _> = serde_json::from_str(json);
        assert!(parsed.is_err());
    }

    #[test]
    fn color_overrides_json_roundtrip() {
        let mut overrides = ColorOverrides::default();
        overrides.dark.graph_line = Some(HexColor(Color32::from_rgb(100, 200, 255)));
        overrides.light.status_ok = Some(HexColor(Color32::from_rgb(0, 150, 50)));
        // Nothing written for the named themes until one is tweaked.
        assert!(!serde_json::to_string(&overrides).unwrap().contains("named"));
        overrides.named.insert(
            "Midnight".to_string(),
            PaletteOverrides {
                accent: Some(HexColor(Color32::from_rgb(1, 2, 3))),
                ..Default::default()
            },
        );

        let json = serde_json::to_string_pretty(&overrides).unwrap();
        let parsed: ColorOverrides = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, overrides);
        assert_eq!(
            parsed.dark.graph_line,
            Some(HexColor(Color32::from_rgb(100, 200, 255)))
        );
        assert!(parsed.dark.graph_gap.is_none());
        assert_eq!(
            parsed.light.status_ok,
            Some(HexColor(Color32::from_rgb(0, 150, 50)))
        );
    }

    /// A named theme brings its own mode, the fallback should its file go;
    /// a mode sets the named theme aside; either releases a `--theme` pin.
    #[test]
    fn a_picked_theme_brings_its_mode_and_releases_the_flag() {
        let mut s = Settings::default();
        s.overrides.theme = Some((ThemeMode::Dark, None));
        // A light built-in, picked while the file's mode is Dark.
        let light = named::builtin()
            .iter()
            .find(|t| !t.dark)
            .expect("a light built-in")
            .name
            .clone();
        s.pick_theme(ThemeChoice::Named(light.clone()));
        assert_eq!(s.theme, ThemeMode::Light);
        assert_eq!(s.named_theme.as_deref(), Some(light.as_str()));
        assert!(!s.overrides.has_theme());
        // A mode sets the named theme aside.
        s.overrides.theme = Some((ThemeMode::Light, Some(light)));
        s.pick_theme(ThemeChoice::Mode(ThemeMode::System));
        assert_eq!(
            (s.theme, s.named_theme.as_deref()),
            (ThemeMode::System, None)
        );
        assert!(!s.overrides.has_theme());
    }

    /// A named theme draws over the Default preset whatever the Colors row
    /// says, with the user's tweaks to it on top; the dark/light overrides
    /// are the presets' and stay out of it. A name no theme answers to
    /// falls back to the mode and preset.
    #[test]
    fn a_named_theme_draws_its_colours_with_its_tweaks_over_them() {
        let midnight = crate::theme::named::find("Midnight", &[]).unwrap();
        let tweak = Color32::from_rgb(0x12, 0x34, 0x56);
        let mut s = Settings {
            theme: ThemeMode::Light,
            named_theme: Some("Midnight".to_string()),
            color_preset: ColorPreset::HighContrast,
            ..Settings::default()
        };
        s.color_overrides.dark.text = Some(HexColor(Color32::RED));
        s.color_overrides.named.insert(
            "Midnight".to_string(),
            PaletteOverrides {
                accent: Some(HexColor(tweak)),
                ..Default::default()
            },
        );

        assert!(midnight.dark);
        let tc = s.theme_colors(true);
        assert_eq!(Some(HexColor(tc.background())), midnight.colors.background);
        assert_eq!(Some(HexColor(tc.text())), midnight.colors.text);
        assert_eq!(tc.accent(), tweak);
        let plain = s.uncustomized_colors(true);
        assert_eq!(Some(HexColor(plain.accent())), midnight.colors.accent);

        s.named_theme = Some("Gone".to_string());
        assert_eq!(s.active_theme(), None);
        let tc = s.theme_colors(false);
        let preset = ThemeColors::new(
            false,
            ColorPreset::HighContrast,
            &PaletteOverrides::default(),
        );
        assert_eq!(tc.background(), preset.background());
    }

    /// Changes kept for a theme stay with it whichever spelling of its name
    /// is in use: a user file "MIDNIGHT" that takes Midnight's place keeps
    /// what was changed on Midnight, and storing them again leaves one entry.
    #[test]
    fn a_themes_changes_follow_it_across_spellings_of_its_name() {
        let tweak = PaletteOverrides {
            accent: Some(HexColor(Color32::from_rgb(1, 2, 3))),
            ..Default::default()
        };
        let mut overrides = ColorOverrides::default();
        overrides.set_for_theme("Midnight", tweak.clone());
        assert_eq!(overrides.for_theme("MIDNIGHT"), Some(&tweak));
        overrides.set_for_theme("MIDNIGHT", tweak.clone());
        assert_eq!(overrides.named.len(), 1);
        overrides.set_for_theme("midnight", PaletteOverrides::default());
        assert!(overrides.named.is_empty());
    }

    #[test]
    fn settings_with_color_preset_json() {
        let json = r#"{"color_preset":"HighContrast"}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.color_preset, ColorPreset::HighContrast);
        assert_eq!(s.color_overrides, ColorOverrides::default());
    }
}
