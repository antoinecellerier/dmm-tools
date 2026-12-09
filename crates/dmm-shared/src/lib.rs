//! What `dmm-cli` and `dmm-gui` must agree on and `dmm-lib` must not carry.
//!
//! The layering is `dmm-lib` ← `dmm-shared` ← `dmm-cli`, `dmm-gui`. The meter
//! library stays self-contained — devices, protocols and transports, and no
//! opinion about config files, platform directories or what an export is
//! called — so the contracts the two binaries share sit here instead, one
//! layer below them, enforced by the Rust compiler rather than by two files
//! that happen to spell `"device_family"` the same way.
//!
//! What belongs here: the on-disk settings contract ([`SharedSettings`],
//! [`config_path`], [`load_json`], which tells a broken file from a
//! missing one, and [`load_raw`] and [`save_raw`], which change a shared key
//! and keep the rest of the file); [`session`], the meter `--device` and the settings file
//! pick; durable writes ([`write_atomic`], since settings, capture reports
//! and exports are all user data that must survive a crash mid-write); [`export`], the shape and file name of what the two write
//! out, so a reading saved from the GUI and one written by the CLI read the
//! same; [`replay`], what `--replay` opens, a golden fixture included;
//! [`help`], the help and version text both print; [`l10n`], the
//! [`Localizer`](l10n::Localizer) and resources both speak; [`input`], why a
//! typed number was refused; [`logging`], the log
//! levels both start with; [`RECONNECT_INTERVAL`] and [`RECONNECT_LIMIT`],
//! how often and how long both retry a lost link, and [`reopen`], what it may come back on; and [`stat_figure`], how both write a figure of the
//! statistics and the integral. The canonical settings location is
//! `<XDG_CONFIG_HOME>/dmm-tools/settings.json` on Linux and the equivalent
//! platform path on macOS and Windows (computed via `directories`, or from
//! `%APPDATA%` when set).
//!
//! What does not: device, protocol and transport code stays in `dmm-lib`, and
//! anything one binary alone needs stays in that binary — GUI-only settings
//! (color overrides, panel visibility, theme, …) live in `dmm-gui` and merge
//! into the same flat JSON on disk via `#[serde(flatten)]`.

// `pub` only on what the binaries can reach; the rest is `pub(crate)`.
#![warn(unreachable_pub)]

pub mod export;
pub mod help;
pub mod input;
pub mod l10n;
pub mod logging;
pub mod reopen;
pub mod replay;
pub mod session;
pub mod wall_time;

use dmm_lib::stats::ShownDigits;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a lost link waits before each attempt to reopen it, in dmm-gui
/// and in `dmm-cli read`.
pub const RECONNECT_INTERVAL: Duration = Duration::from_secs(2);

/// How long after the link drops dmm-gui and `dmm-cli read` stop trying to
/// reopen it. A cable plugged back in, an adapter switched off and on or a
/// battery swapped comes back well within it; a meter that switched itself
/// off or was carried away doesn't come back on its own, and retrying for
/// hours only keeps the radio or the bus busy.
pub const RECONNECT_LIMIT: Duration = Duration::from_secs(10 * 60);

/// A figure of the statistics or the integral as `dmm-cli read`'s summary
/// and dmm-gui's statistics write it, number and unit apart.
///
/// With the series' [`ShownDigits`], it keeps to what the meter showed: in
/// one of the prefixes the meter used, the largest the figure reaches 1 in
/// (else the smallest), to the most decimals the meter showed in it. A run
/// carried from 1.2341 MΩ down to 0.05 Ω writes its Max as 1.2341 MΩ and
/// its Min as 0.05 Ω, and one that stays on a range writes every figure to
/// that range's resolution. Rounded in the prefix picked, and left there:
/// 999.996 Ω at two decimals is 1000.00 Ω, a digit more than the range
/// shows, rather than a prefix picked again for the rounded figure.
///
/// Without them — nothing shown yet, a series of another quantity, the
/// integral — the figure takes five significant digits, about what a
/// 22 000- to 60 000-count meter shows, in the prefix of `unit` that puts
/// one to three digits before the point, picked for this figure alone. A
/// unit no prefix goes on (°C, %, "") keeps its own; zero is written
/// in `unit`; and a figure that is only rounding noise stays short, at
/// twelve decimals at most.
pub fn stat_figure<'a>(
    value: f64,
    unit: &'a str,
    shown: Option<&ShownDigits>,
) -> (String, Cow<'a, str>) {
    if !value.is_finite() {
        return (value.to_string(), unit.into());
    }
    if let Some((unit, ratio, decimals)) = shown.and_then(|s| s.layout(value, unit)) {
        let mut number = format!("{:.decimals$}", ratio.apply(value));
        // A small negative figure rounded to nothing is written as zero.
        if number.starts_with('-') && number[1..].chars().all(|c| matches!(c, '0' | '.')) {
            number.remove(0);
        }
        return (number, unit.into());
    }
    if value == 0.0 {
        return ("0.0000".into(), unit.into());
    }
    // Rounded to five significant digits once, before the prefix is picked,
    // so 999.996 V is written 1.0000 kV rather than 1000.00 V.
    let (rounded, exponent) = significant(value);
    let (value, unit) = match dmm_lib::transform::prefix_for(unit, exponent) {
        Some((unit, ratio)) => (ratio.apply(rounded), Cow::Owned(unit)),
        None => (rounded, Cow::Borrowed(unit)),
    };
    // The exponent again, of the figure as now written: 10⁻² V re-expressed
    // may land a hair under 10 mV.
    let (_, exponent) = significant(value);
    let decimals = (4 - exponent).clamp(0, 12) as usize;
    (format!("{value:.decimals$}"), unit)
}

/// `value` rounded to five significant digits, and its power of ten.
fn significant(value: f64) -> (f64, i32) {
    let written = format!("{value:.4e}");
    let exponent = written
        .split_once('e')
        .and_then(|(_, e)| e.parse().ok())
        .unwrap_or(0);
    (written.parse().unwrap_or(value), exponent)
}

/// Settings fields shared between `dmm-cli` and `dmm-gui`.
///
/// Kept deliberately small. New shared fields go here; GUI-only or CLI-only
/// fields stay in their respective crates and are merged onto this struct via
/// `#[serde(flatten)]` at the call site, while `dmm-cli` reads the file
/// straight into this struct and ignores the GUI's fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedSettings {
    /// Device family ID from the registry (e.g. `"ut61eplus"`, `"ut8803"`), or
    /// `"auto"` to ask the binary to work out which meter is on the cable
    /// instead of naming one.
    /// Empty string means "not set" ([`SharedSettings::saved_device`]).
    pub device_family: String,
    /// Whether an open with no cable on it may go on to look for a Bluetooth
    /// adapter. On by default; off, nothing scans the radio and no help offers
    /// it. An address named on `--adapter` is still opened.
    #[serde(default = "bluetooth_default")]
    pub bluetooth: bool,
    /// The mock scenario to pin the simulated meter to (e.g. `"dcv"`), as
    /// the GUI's Mock mode row picks it and a `--mock-mode` flag would name
    /// it. Empty means cycle through every scenario.
    #[serde(default)]
    pub mock_mode: String,
    /// The language the apps speak, as a locale id from
    /// [`l10n::languages`] (e.g. `"fr"`). Empty means follow the system; an
    /// id the running build doesn't have is followed the same way
    /// ([`l10n::resolve`]).
    #[serde(default)]
    pub language: String,
    /// The Bluetooth device dmm-gui's **Bluetooth device** row or `dmm-cli
    /// config` names, which both apps open on the radio's turn; `None` for Auto, which finds one
    /// by name ([`SharedSettings::bluetooth_peer`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_device: Option<BluetoothDevice>,
}

/// A Bluetooth device chosen in dmm-gui's Settings or with `dmm-cli
/// config`, opened by address in place of the first one found by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BluetoothDevice {
    /// Its address, or the platform's identifier where there is none.
    /// Empty, as a hand-edited file may leave it, chooses nothing.
    pub selector: String,
    /// The name it was chosen by, which the apps show.
    pub name: String,
    /// Whether dmm-gui has asked for its name to be reported, for a meter
    /// that goes by one its entry does not list: asked once, not at every
    /// start.
    pub report_asked: bool,
}

/// Why the chosen Bluetooth device is not what an open takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceSetAside {
    /// `--adapter` names what the session opens.
    Adapter,
    /// The meter picked is on no Bluetooth link.
    NoBluetoothLink,
    /// Bluetooth is not searched.
    BluetoothOff,
}

impl ChoiceSetAside {
    /// What sets a chosen Bluetooth device aside, if anything does, for a
    /// session given `adapter` on `--adapter`, opening `device` (`None`
    /// under Auto-detect) and searching the radio or not (`bluetooth`).
    pub fn of(
        adapter: Option<&str>,
        device: Option<&dmm_lib::protocol::registry::SelectableDevice>,
        bluetooth: bool,
    ) -> Option<Self> {
        let on_bluetooth = |d: &dmm_lib::protocol::registry::SelectableDevice| {
            d.bluetooth_only() || dmm_lib::searches_bluetooth(Some(d))
        };
        if adapter.is_some() {
            Some(Self::Adapter)
        } else if !device.is_none_or(on_bluetooth) {
            Some(Self::NoBluetoothLink)
        } else if !bluetooth {
            Some(Self::BluetoothOff)
        } else {
            None
        }
    }
}

/// Bluetooth probing is on unless it was turned off: a settings file written
/// before the field existed comes from a version that always probed.
fn bluetooth_default() -> bool {
    true
}

impl SharedSettings {
    /// The Bluetooth device an open takes on the radio's turn
    /// ([`dmm_lib::OpenOptions::bluetooth_peer`]): the one chosen, unless
    /// something sets it aside ([`ChoiceSetAside::of`], with its
    /// arguments). `None` finds one by name.
    pub fn bluetooth_peer(
        &self,
        adapter: Option<&str>,
        device: Option<&dmm_lib::protocol::registry::SelectableDevice>,
        bluetooth: bool,
    ) -> Option<&BluetoothDevice> {
        // Only an address or a peripheral identifier names a Bluetooth
        // device: anything else a hand edit left chooses nothing.
        self.bluetooth_device.as_ref().filter(|d| {
            dmm_lib::is_bluetooth_selector(&d.selector)
                && ChoiceSetAside::of(adapter, device, bluetooth).is_none()
        })
    }

    /// The device the file names, `None` when it names none. Empty means not
    /// set: what a file written before the field existed deserializes to,
    /// and what the GUI writes when nothing is picked. Whether any meter
    /// answers to it is [`session::resolve_device`]'s to say.
    pub fn saved_device(&self) -> Option<&str> {
        Some(self.device_family.as_str()).filter(|f| !f.is_empty())
    }

    /// The mock scenario the file pins, `None` when it pins none. A name the
    /// mock doesn't know — only a hand-edited file has one — is refused with
    /// that name, which [`help::Help::saved_mock_mode_unknown`] words.
    pub fn mock_mode(&self) -> Result<Option<dmm_lib::mock::MockMode>, UnknownMockMode> {
        if self.mock_mode.is_empty() {
            return Ok(None);
        }
        self.mock_mode
            .parse()
            .map(Some)
            .map_err(|_| UnknownMockMode {
                given: self.mock_mode.clone(),
            })
    }
}

/// A `mock_mode` in the settings file that names no mock scenario, as the
/// file holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownMockMode {
    pub given: String,
}

impl Default for SharedSettings {
    fn default() -> Self {
        Self {
            device_family: String::new(),
            bluetooth: bluetooth_default(),
            mock_mode: String::new(),
            language: String::new(),
            bluetooth_device: None,
        }
    }
}

/// The folder [`set_config_dir`] named.
static CONFIG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keep the settings file, and what lives beside it, in `dir`: for a
/// platform that hands the application its folder instead of having a home
/// directory to derive one from (Android). Call it before anything reads
/// [`config_path`]; the first call stands.
pub fn set_config_dir(dir: PathBuf) {
    let _ = CONFIG_DIR.set(dir);
}

/// Return the canonical path to the shared settings file.
///
/// On Windows, under `%APPDATA%` when it is set, as most Windows programs
/// read it: the known-folder API behind [`directories`] gives the same folder
/// but no variable moves it, so the integration tests could not keep a
/// developer's own settings out the way `XDG_CONFIG_HOME` does elsewhere.
///
/// `None` if the platform's config dir is unavailable (rare — weird embedded
/// or sandboxed environments).
///
/// A folder given to [`set_config_dir`] comes before all of that.
pub fn config_path() -> Option<PathBuf> {
    if let Some(dir) = CONFIG_DIR.get() {
        return Some(dir.join("settings.json"));
    }
    if cfg!(windows)
        && let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty())
    {
        return Some(appdata_config_path(Path::new(&appdata)));
    }
    directories::ProjectDirs::from("", "", "dmm-tools")
        .map(|dirs| dirs.config_dir().join("settings.json"))
}

/// The settings file under `appdata`, laid out as [`directories`] lays out
/// the roaming application data folder.
fn appdata_config_path(appdata: &Path) -> PathBuf {
    appdata
        .join("dmm-tools")
        .join("config")
        .join("settings.json")
}

/// Write `bytes` to `path` so that a crash, kill or full disk mid-write leaves
/// either the old file or the new one, never a torn file: the bytes go to
/// `<path>.<pid>.tmp` (same directory, same filesystem), are synced, then
/// renamed over `path`. The pid keeps two processes saving the same file (two
/// dmm-gui windows) off each other's half-written temp file.
///
/// The parent directory is created if missing. If anything fails after the
/// temp file was created it is removed on a best-effort basis, so a failed
/// save doesn't litter the directory with `.tmp` files. A temp file left by a
/// crashed process stays, though: the next write has another pid, so it never
/// looks at that name.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let Some(file_name) = path.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has no file name to write to", path.display()),
        ));
    };

    // Skip the empty parent of a bare file name ("settings.json"), which
    // `create_dir_all` would reject.
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    // `settings.json` -> `settings.json.<pid>.tmp`: append rather than replace
    // the extension, so a name that already has one keeps it (and two
    // different files in the same directory can't collide on a shared temp
    // name).
    let mut tmp_name = file_name.to_os_string();
    tmp_name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);

    fn write_and_sync(tmp: &Path, bytes: &[u8]) -> io::Result<()> {
        // A temp file already there is the leftover of a crashed process that
        // had the same pid, or something planted: a link to another file,
        // which `File::create` would follow and truncate. Remove it (the link,
        // not what it points at) and create the temp file exclusively, which
        // never follows a link and fails if one is put back in between.
        let _ = fs::remove_file(tmp);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(tmp)?;
        file.write_all(bytes)?;
        // sync_all before the rename: without it the rename can land while the
        // new contents are still only in the page cache, so a power loss would
        // leave an empty or truncated file where the old one used to be.
        file.sync_all()
    }

    match write_and_sync(&tmp, bytes).and_then(|()| fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Why a JSON file that exists could not be loaded: [`load_json`]'s error.
/// Its `Display` is English, naming the file and the reason, for a log line
/// or the end of a warning.
#[derive(Debug)]
pub enum LoadError {
    /// The file is there but could not be read.
    Read { path: PathBuf, source: io::Error },
    /// The file was read but is not valid JSON, or not of the expected shape.
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Read { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            LoadError::Parse { path, source } => {
                write!(f, "cannot parse {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// Read `path` as JSON: `Ok(None)` when there is no such file, an error when
/// one is there but can't be read or parsed — so a broken file is reported
/// rather than mistaken for a missing one.
pub fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, LoadError> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(LoadError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    serde_json::from_str(&contents)
        .map(Some)
        .map_err(|source| LoadError::Parse {
            path: path.to_path_buf(),
            source,
        })
}

/// The settings file's keys both binaries read, as the file spells them:
/// [`SharedSettings`]' fields.
pub const SHARED_KEYS: [&str; 5] = [
    "device_family",
    "bluetooth",
    "mock_mode",
    "language",
    "bluetooth_device",
];

/// The settings file as it is on disk, every key of it: what `dmm-cli
/// config` edits, so the keys dmm-gui alone reads, and the ones it keeps
/// for a newer build, come through a change to a shared one untouched.
pub type RawSettings = serde_json::Map<String, serde_json::Value>;

/// Read the settings file at `path` whole. Empty when there is no file; an
/// error when one is there but can't be read, or isn't a JSON object.
pub fn load_raw(path: &Path) -> Result<RawSettings, LoadError> {
    Ok(load_json(path)?.unwrap_or_default())
}

/// Whether `settings`' shared keys load as [`SharedSettings`], which is
/// whether the binaries follow the file or run as if there were none. The
/// error names the first key that does not.
pub fn check_raw(settings: &RawSettings) -> Result<(), serde_json::Error> {
    for key in SHARED_KEYS {
        let Some(value) = settings.get(key) else {
            continue;
        };
        let alone = serde_json::json!({ key: value });
        SharedSettings::deserialize(&alone)
            .map_err(|e| <serde_json::Error as serde::de::Error>::custom(format!("{key}: {e}")))?;
    }
    Ok(())
}

/// Write `settings` to `path` as dmm-gui writes the file, atomically.
/// Refused, with nothing written, unless [`check_raw`] passes it: a file
/// neither binary could read is never saved.
pub fn save_raw(path: &Path, settings: &RawSettings) -> io::Result<()> {
    check_raw(settings)?;
    let json = serde_json::to_string_pretty(settings)?;
    write_atomic(path, json.as_bytes())
}

impl SharedSettings {
    /// Load just the shared fields from the config file.
    ///
    /// `Ok(None)` if there is no config path or no file there; an error if
    /// the file can't be read or isn't valid JSON, for the caller to report.
    /// Any GUI-only fields in the JSON are ignored (they don't appear on
    /// `SharedSettings`, and serde drops unknown fields by default). This is
    /// how `dmm-cli` reads the settings file that `dmm-gui` writes: the CLI
    /// sees only the shared slice of the schema.
    pub fn load_if_exists() -> Result<Option<Self>, LoadError> {
        match config_path() {
            Some(path) => load_json(&path),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::{MeasuredValue, Measurement};
    use dmm_lib::stats::SeriesStats;

    /// `stat_figure` joined as the binaries write it, with nothing shown.
    fn figure(value: f64, unit: &str) -> String {
        let (number, unit) = stat_figure(value, unit, None);
        format!("{number} {unit}")
    }

    /// What a series of readings showed, each its meter text and unit.
    fn shown_by(readings: &[(&str, &'static str)]) -> SeriesStats {
        let mut session = SeriesStats::new(false);
        for &(display, unit) in readings {
            let value = display.replace(' ', "").parse().unwrap();
            let mut m = Measurement::test_fixture(
                MeasuredValue::Normal(value),
                unit,
                StatusFlags::default(),
            );
            m.display_raw = Some(display.to_string());
            session.push(&m);
        }
        session
    }

    /// `stat_figure` joined, after what `session` showed.
    fn shown_figure(session: &SeriesStats, value: f64, unit: &str) -> String {
        let (number, unit) = stat_figure(value, unit, Some(session.shown()));
        format!("{number} {unit}")
    }

    /// A run across the UT61E+'s ranges, held in MΩ: each figure in the
    /// largest range it reaches 1 in, to that range's decimals.
    #[test]
    fn figures_keep_the_ranges_the_meter_showed() {
        let session = shown_by(&[
            (" 31.300", "M\u{3a9}"),
            (" 5.6351", "k\u{3a9}"),
            (" 0.05", "\u{3a9}"),
            (" 2.137", "M\u{3a9}"),
        ]);
        let at = |v: f64| shown_figure(&session, v, "M\u{3a9}");
        assert_eq!(at(0.000_000_04), "0.04 \u{3a9}");
        assert_eq!(at(31.3), "31.300 M\u{3a9}");
        assert_eq!(at(5.6351), "5.635 M\u{3a9}");
        assert_eq!(at(0.012_345_6), "12.3456 k\u{3a9}");
        // Below every range: the smallest, to its decimals.
        assert_eq!(at(0.000_000_000_3), "0.00 \u{3a9}");
        assert_eq!(at(0.0), "0.00 \u{3a9}");
        // Above every range: the largest.
        assert_eq!(at(4_500.0), "4500.000 M\u{3a9}");
    }

    /// A run on one range keeps that range's resolution throughout, below
    /// 1 and in its spread too.
    #[test]
    fn a_run_on_one_range_keeps_its_resolution() {
        let session = shown_by(&[(" 1.6112", "V"), (" 0.0264", "V"), (" 0.4406", "V")]);
        assert_eq!(shown_figure(&session, 0.0264, "V"), "0.0264 V");
        assert_eq!(shown_figure(&session, 0.614_033, "V"), "0.6140 V");
        assert_eq!(shown_figure(&session, -0.868_17, "V"), "-0.8682 V");
        // A negative figure rounded to nothing is zero, not "-0.0000".
        assert_eq!(shown_figure(&session, -0.000_04, "V"), "0.0000 V");
        // Rounding up stays in the prefix picked.
        let session = shown_by(&[("999.99", "\u{3a9}")]);
        assert_eq!(
            shown_figure(&session, 999.996, "\u{3a9}"),
            "1000.00 \u{3a9}"
        );
    }

    /// Another quantity than the one shown — a plotted sub-value — and a
    /// series that showed no digits take the five significant digits.
    #[test]
    fn nothing_shown_falls_back_to_five_digits() {
        let session = shown_by(&[(" 1.6112", "V")]);
        assert_eq!(shown_figure(&session, 50.012, "Hz"), "50.012 Hz");
        let session = SeriesStats::new(false);
        assert_eq!(shown_figure(&session, 0.0264, "V"), "26.400 mV");
    }

    /// A unit no prefix goes on keeps its own, to the decimals shown in it.
    #[test]
    fn a_unit_without_prefixes_keeps_its_shown_decimals() {
        let session = shown_by(&[(" 21.5", "\u{b0}C"), (" 21.7", "\u{b0}C")]);
        assert_eq!(shown_figure(&session, 21.6333, "\u{b0}C"), "21.6 \u{b0}C");
        assert_eq!(shown_figure(&session, 0.115_47, "\u{b0}C"), "0.1 \u{b0}C");
    }

    /// With nothing shown, a run from 1.2345 MΩ down to 219.9 Ω, carried in
    /// Ω: each figure in the prefix its own size calls for, the spread too.
    #[test]
    fn each_figure_takes_its_own_prefix() {
        assert_eq!(figure(219.9, "\u{3a9}"), "219.90 \u{3a9}");
        assert_eq!(figure(1_234_500.0, "\u{3a9}"), "1.2345 M\u{3a9}");
        assert_eq!(figure(617_359.95, "\u{3a9}"), "617.36 k\u{3a9}");
        assert_eq!(figure(872_720.12, "\u{3a9}"), "872.72 k\u{3a9}");
        // The same run carried in MΩ.
        assert_eq!(figure(0.0002199, "M\u{3a9}"), "219.90 \u{3a9}");
        assert_eq!(figure(0.6173599, "M\u{3a9}"), "617.36 k\u{3a9}");
    }

    /// With nothing shown, a run in one prefix gets five significant digits.
    #[test]
    fn one_prefix_runs_keep_five_digits() {
        assert_eq!(figure(5.0, "V"), "5.0000 V");
        assert_eq!(figure(1.61123, "V"), "1.6112 V");
        assert_eq!(figure(0.12345, "V"), "123.45 mV");
        assert_eq!(figure(0.0264, "V"), "26.400 mV");
        assert_eq!(figure(107.95, "mA"), "107.95 mA");
        assert_eq!(figure(49.092, "mA"), "49.092 mA");
        assert_eq!(figure(0.0007071, "V"), "707.10 \u{b5}V");
        assert_eq!(figure(2200.0, "nF"), "2.2000 \u{b5}F");
    }

    /// With nothing shown, rounding that reaches the next prefix moves up
    /// to it.
    #[test]
    fn rounding_up_moves_to_the_next_prefix() {
        assert_eq!(figure(999.996, "V"), "1.0000 kV");
        assert_eq!(figure(0.00999996, "V"), "10.000 mV");
        assert_eq!(figure(9.99996, "V"), "10.000 V");
    }

    #[test]
    fn zero_and_negatives() {
        assert_eq!(figure(0.0, "V"), "0.0000 V");
        assert_eq!(figure(-0.0, "mA"), "0.0000 mA");
        assert_eq!(figure(-0.0123456, "V"), "-12.346 mV");
        assert_eq!(figure(-1_500.0, "\u{3a9}"), "-1.5000 k\u{3a9}");
    }

    /// A figure that is no number, a mean or integral that overflowed, is
    /// written as itself in the unit it came in: never moved to a prefix the
    /// readings showed.
    #[test]
    fn a_figure_that_is_no_number_keeps_its_unit() {
        let session = shown_by(&[(" 512.3", "mV"), (" 1.204", "V")]);
        assert_eq!(shown_figure(&session, f64::NAN, "V"), "NaN V");
        assert_eq!(shown_figure(&session, f64::INFINITY, "mV"), "inf mV");
        assert_eq!(shown_figure(&session, f64::NEG_INFINITY, "mV"), "-inf mV");
        assert_eq!(figure(f64::NAN, "V"), "NaN V");
    }

    /// An integral is written as any figure with nothing shown: in the prefix
    /// that reads best, whichever unit it accumulated in.
    #[test]
    fn an_integral_takes_a_readable_prefix() {
        assert_eq!(figure(0.00001234, "mAh"), "12.340 nAh");
        assert_eq!(figure(12_345.0, "mAh"), "12.345 Ah");
        assert_eq!(figure(0.2925, "mAh"), "292.50 µAh");
        assert_eq!(figure(3000.0, "mV\u{b7}s"), "3.0000 V\u{b7}s");
        assert_eq!(figure(3.0, "V\u{b7}s"), "3.0000 V\u{b7}s");
    }

    /// A `--unit pH` label is acidity, not picohenries.
    #[test]
    fn a_ph_label_stays_ph() {
        assert_eq!(figure(0.5, "pH"), "0.50000 pH");
        assert_eq!(figure(7.012, "pH"), "7.0120 pH");
        assert_eq!(figure(1500.0, "pH"), "1500.0 pH");
    }

    /// With nothing shown, the units the meters prefix take the prefix that
    /// reads best.
    #[test]
    fn a_prefixed_reading_takes_a_readable_prefix() {
        assert_eq!(figure(0.0123, "H"), "12.300 mH");
        assert_eq!(figure(0.0123, "Wh"), "12.300 mWh");
        assert_eq!(figure(1500.0, "W/m²"), "1.5000 kW/m²");
    }

    /// With nothing shown, a unit no prefix goes on keeps its own, at five
    /// significant digits.
    #[test]
    fn units_without_prefixes_keep_theirs() {
        assert_eq!(figure(21.53, "\u{b0}C"), "21.530 \u{b0}C");
        assert_eq!(figure(1234.5, "\u{b0}F"), "1234.5 \u{b0}F");
        assert_eq!(figure(49.9, "%"), "49.900 %");
        assert_eq!(figure(0.0293, "ms"), "0.029300 ms");
        assert_eq!(stat_figure(185.0, "", None), ("185.00".into(), "".into()));
        // Above five digits, whole and still to five significant ones.
        assert_eq!(figure(123_456.0, "hFE"), "123460 hFE");
        // Bounded: a figure that is only rounding noise stays short.
        assert_eq!(figure(1e-17, "%"), "0.000000000000 %");
    }

    /// `%APPDATA%` leads to the file `directories` finds, so setting it
    /// changes nothing for anyone whose variable is the system's.
    #[cfg(windows)]
    #[test]
    fn appdata_leads_where_directories_does() {
        let roaming = directories::BaseDirs::new().expect("base dirs");
        let project = directories::ProjectDirs::from("", "", "dmm-tools").expect("project dirs");
        assert_eq!(
            appdata_config_path(roaming.config_dir()),
            project.config_dir().join("settings.json")
        );
    }

    /// The temp file `write_atomic` uses for `file_name` in this process.
    fn temp_name(file_name: &str) -> String {
        format!("{file_name}.{}.tmp", std::process::id())
    }

    #[test]
    fn write_atomic_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        write_atomic(&path, br#"{"device_family":"ut61eplus"}"#).unwrap();

        assert_eq!(
            fs::read(&path).unwrap(),
            br#"{"device_family":"ut61eplus"}"#
        );
        // The temp file must be gone: the rename consumed it.
        assert!(
            !dir.path().join(temp_name("settings.json")).exists(),
            "temp file should not survive a successful write"
        );
    }

    #[test]
    fn write_atomic_replaces_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.yaml");

        write_atomic(&path, b"old contents, longer than the new ones").unwrap();
        write_atomic(&path, b"new").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(!dir.path().join(temp_name("report.yaml")).exists());
    }

    /// A save that fails at the rename, over a directory here, leaves no
    /// temp file behind.
    #[test]
    fn a_failed_write_atomic_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), b"x").unwrap();

        assert!(write_atomic(&path, b"{}").is_err());

        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["settings.json"]);
    }

    #[test]
    fn write_atomic_refuses_a_path_with_no_file_name() {
        for path in ["/", ".."] {
            let e = write_atomic(Path::new(path), b"{}").unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{path}");
        }
    }

    #[test]
    fn write_atomic_creates_missing_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/deeper/settings.json");

        write_atomic(&path, b"{}").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }

    #[test]
    fn defaults_to_empty_device_family() {
        let s = SharedSettings::default();
        assert_eq!(s.device_family, "");
    }

    #[test]
    fn deserializes_missing_field_as_default() {
        let s: SharedSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.device_family, "");
    }

    /// Bluetooth is probed unless the user turned it off, and a file written
    /// before the field existed came from a version that always probed — so
    /// upgrading must not quietly stop finding adapters.
    #[test]
    fn bluetooth_probing_is_on_by_default() {
        assert!(SharedSettings::default().bluetooth);
        let old: SharedSettings = serde_json::from_str(r#"{"device_family":"ut61eplus"}"#).unwrap();
        assert!(old.bluetooth);
        let off: SharedSettings = serde_json::from_str(r#"{"bluetooth":false}"#).unwrap();
        assert!(!off.bluetooth);
    }

    /// A file written before the language existed follows the system, and
    /// a saved choice comes back as written.
    #[test]
    fn the_language_follows_the_system_unless_set() {
        let old: SharedSettings = serde_json::from_str(r#"{"device_family":"ut61eplus"}"#).unwrap();
        assert_eq!(old.language, "");
        let set: SharedSettings = serde_json::from_str(r#"{"language":"fr"}"#).unwrap();
        assert_eq!(set.language, "fr");
    }

    #[test]
    fn deserializes_device_family() {
        let s: SharedSettings = serde_json::from_str(r#"{"device_family":"ut8803"}"#).unwrap();
        assert_eq!(s.device_family, "ut8803");
    }

    #[test]
    fn ignores_unknown_gui_only_fields() {
        // Simulate a settings.json written by dmm-gui with lots of extra fields.
        // The CLI should deserialize just the shared slice without choking.
        let json = r#"{
            "device_family": "ut181a",
            "theme": "Dark",
            "show_graph": true,
            "show_stats": false,
            "color_preset": "HighContrast",
            "zoom_pct": 125
        }"#;
        let s: SharedSettings = serde_json::from_str(json).unwrap();
        assert_eq!(s.device_family, "ut181a");
    }

    #[test]
    fn load_json_reads_a_missing_file_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load_json::<SharedSettings>(&dir.path().join("settings.json"));
        assert!(matches!(loaded, Ok(None)), "{loaded:?}");
    }

    #[test]
    fn load_json_reads_a_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"device_family":"ut8803","theme":"Dark"}"#).unwrap();
        let loaded = load_json::<SharedSettings>(&path).unwrap();
        assert_eq!(loaded, Some(saved("ut8803")));
    }

    #[test]
    fn load_json_reports_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Cut short mid-write, and a shared field of the wrong type.
        for contents in [r#"{"device_family":"ut88"#, r#"{"bluetooth":"yes"}"#] {
            fs::write(&path, contents).unwrap();
            let loaded = load_json::<SharedSettings>(&path);
            assert!(
                matches!(&loaded, Err(LoadError::Parse { path: p, .. }) if *p == path),
                "{contents}: {loaded:?}"
            );
            let message = loaded.unwrap_err().to_string();
            assert!(message.contains("settings.json"), "{message}");
        }
    }

    #[test]
    fn load_json_reports_a_file_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the file should be: there, but not readable as one.
        let loaded = load_json::<SharedSettings>(dir.path());
        assert!(matches!(loaded, Err(LoadError::Read { .. })), "{loaded:?}");
        let message = loaded.unwrap_err().to_string();
        assert!(
            message.starts_with(&format!("cannot read {}: ", dir.path().display())),
            "{message}"
        );
    }

    /// The keys `dmm-cli config` names are the ones the struct writes.
    #[test]
    fn shared_keys_are_the_struct_fields() {
        let all = SharedSettings {
            bluetooth_device: Some(BluetoothDevice::default()),
            ..Default::default()
        };
        let serde_json::Value::Object(written) = serde_json::to_value(all).unwrap() else {
            panic!("the settings serialize as an object");
        };
        let mut written: Vec<&str> = written.keys().map(String::as_str).collect();
        let mut named = SHARED_KEYS.to_vec();
        written.sort_unstable();
        named.sort_unstable();
        assert_eq!(written, named);
    }

    /// A change to a shared key leaves every other key as it was: dmm-gui's
    /// own, and one neither binary knows.
    #[test]
    fn a_raw_save_keeps_the_keys_it_did_not_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"device_family":"ut8803","theme":"Dark","from_a_newer_build":[1,2]}"#,
        )
        .unwrap();

        let mut raw = load_raw(&path).unwrap();
        raw.insert("device_family".into(), "ut181a".into());
        raw.remove("language");
        save_raw(&path, &raw).unwrap();

        let reread = load_raw(&path).unwrap();
        assert_eq!(reread["device_family"], "ut181a");
        assert_eq!(reread["theme"], "Dark");
        assert_eq!(reread["from_a_newer_build"], serde_json::json!([1, 2]));
        assert_eq!(
            load_json::<SharedSettings>(&path).unwrap(),
            Some(saved("ut181a"))
        );
    }

    /// No file reads as no keys, and the first save creates it; a key taken
    /// out reads as its default.
    #[test]
    fn a_raw_save_creates_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dmm-tools/settings.json");
        let mut raw = load_raw(&path).unwrap();
        assert!(raw.is_empty());
        raw.insert("bluetooth".into(), false.into());
        save_raw(&path, &raw).unwrap();
        let loaded = load_json::<SharedSettings>(&path).unwrap().unwrap();
        assert!(!loaded.bluetooth);

        raw.remove("bluetooth");
        save_raw(&path, &raw).unwrap();
        let loaded = load_json::<SharedSettings>(&path).unwrap().unwrap();
        assert!(loaded.bluetooth);
    }

    /// A file that is cut short, or is JSON but no object, is reported and
    /// left as it was.
    #[test]
    fn load_raw_refuses_what_is_not_an_object() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for contents in [r#"{"device_family":"ut88"#, r#"["ut8803"]"#, "null"] {
            fs::write(&path, contents).unwrap();
            let loaded = load_raw(&path);
            assert!(
                matches!(loaded, Err(LoadError::Parse { .. })),
                "{contents}: {loaded:?}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
    }

    /// A shared key of the wrong type is not saved, and the file stays; once
    /// the key is replaced, the save goes through.
    #[test]
    fn save_raw_refuses_settings_neither_binary_could_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let on_disk = r#"{"bluetooth":"yes","theme":"Dark"}"#;
        fs::write(&path, on_disk).unwrap();

        let mut raw = load_raw(&path).unwrap();
        raw.insert("language".into(), "fr".into());
        let refused = save_raw(&path, &raw).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData, "{refused}");
        assert!(refused.to_string().starts_with("bluetooth: "), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), on_disk);

        raw.insert("bluetooth".into(), true.into());
        save_raw(&path, &raw).unwrap();
        let loaded = load_json::<SharedSettings>(&path).unwrap().unwrap();
        assert_eq!(loaded.language, "fr");
    }

    fn saved(family: &str) -> SharedSettings {
        SharedSettings {
            device_family: family.to_string(),
            ..Default::default()
        }
    }

    /// The chosen Bluetooth device is what the radio's turn opens, under
    /// Auto-detect and for a meter on Bluetooth, and is set aside, not
    /// forgotten, by `--adapter`, a cable-only meter and a radio that is
    /// not searched. A file from before the setting, or with a key missing,
    /// still loads.
    #[test]
    fn the_chosen_bluetooth_device_is_opened_unless_set_aside() {
        use dmm_lib::protocol::registry::find_device;
        let address = "12:34:56:78:9A:BC";
        let saved: SharedSettings = serde_json::from_str(
            r#"{"device_family": "auto", "bluetooth_device": {"selector": "12:34:56:78:9A:BC"}}"#,
        )
        .unwrap();
        let peer = |adapter, device: Option<&str>, bluetooth| {
            saved
                .bluetooth_peer(adapter, device.and_then(find_device), bluetooth)
                .map(|d| d.selector.as_str())
        };
        assert_eq!(peer(None, None, true), Some(address));
        assert_eq!(peer(None, Some("ut61eplus"), true), Some(address));
        assert_eq!(peer(None, Some("cm2100b"), true), Some(address));
        assert_eq!(peer(Some("00C5B27A"), None, true), None);
        assert_eq!(peer(None, Some("ut804"), true), None);
        assert_eq!(peer(None, None, false), None);
        assert_eq!(
            ChoiceSetAside::of(None, find_device("ut804"), true),
            Some(ChoiceSetAside::NoBluetoothLink)
        );

        let before: SharedSettings = serde_json::from_str(r#"{"device_family": "auto"}"#).unwrap();
        assert_eq!(before.bluetooth_device, None);
        let emptied = SharedSettings {
            bluetooth_device: Some(BluetoothDevice::default()),
            ..Default::default()
        };
        assert!(emptied.bluetooth_peer(None, None, true).is_none());
        let not_an_address = SharedSettings {
            bluetooth_device: Some(BluetoothDevice {
                selector: "00C5B27A".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(not_an_address.bluetooth_peer(None, None, true).is_none());
    }

    /// Empty pins nothing; a label or alias pins that scenario; anything
    /// else is the mock's own error, its first line naming the value.
    #[test]
    fn mock_mode_parses_the_saved_name() {
        let with = |mode: &str| SharedSettings {
            mock_mode: mode.to_string(),
            ..Default::default()
        };
        assert_eq!(with("").mock_mode(), Ok(None));
        assert_eq!(
            with("dcv").mock_mode(),
            Ok(Some(dmm_lib::mock::MockMode::DcV))
        );
        assert_eq!(
            with("bogus").mock_mode(),
            Err(UnknownMockMode {
                given: "bogus".to_string()
            })
        );
    }

    #[test]
    fn serializes_to_top_level_field() {
        let s = SharedSettings {
            device_family: "vc880".to_string(),
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(
            json,
            r#"{"device_family":"vc880","bluetooth":true,"mock_mode":"","language":""}"#
        );
    }

    /// A `.tmp` link planted beside the file — by a theme pack unpacked into
    /// the themes folder, say — must not have the write follow it into
    /// another file.
    #[cfg(unix)]
    #[test]
    fn a_planted_temp_link_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        fs::write(&victim, b"keep me").unwrap();
        let path = dir.path().join("theme.json");
        std::os::unix::fs::symlink(&victim, dir.path().join(temp_name("theme.json"))).unwrap();

        write_atomic(&path, b"{}").unwrap();

        assert_eq!(fs::read(&victim).unwrap(), b"keep me");
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        assert!(
            !fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
