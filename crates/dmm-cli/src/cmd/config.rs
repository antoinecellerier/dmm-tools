//! `config`: the settings file both binaries read, shown, and one of its
//! shared settings saved or removed.
//!
//! The file is edited as it is on disk ([`dmm_shared::RawSettings`]), so
//! dmm-gui's own keys come through untouched. Each value is checked as the
//! flag that overrides it checks one, and stored as dmm-gui stores it. The
//! keys and values stay as typed; the prose is in the run's language
//! (`cli/config.ftl`).

use crate::cli::{self, ConfigAction, ConfigKey, ConfigSet, Lang, OnOff};
use crate::l10n::{Failure, error_label, note_label, warning_label};
use console::style;
use dmm_shared::l10n::{Localizer, arg_errors};
use dmm_shared::{BluetoothDevice, RawSettings, tr};
use serde_json::Value;
use std::borrow::Cow;
use std::path::Path;

const ON: &str = "on";
const OFF: &str = "off";

/// The exit status when the settings file can't be read.
const UNREADABLE: i32 = 2;

/// Run `config`'s `action` on the settings file. `bluetooth` is whether
/// this run searches the radio, which `set bluetooth_device` does for the
/// device's name.
pub(crate) fn cmd_config(
    l: &Localizer,
    action: ConfigAction,
    bluetooth: bool,
) -> Result<(), Failure> {
    let Some(path) = dmm_shared::config_path() else {
        return Err(tr!(l, "config-no-path").into_owned().into());
    };
    let mut raw = match dmm_shared::load_raw(&path) {
        Ok(raw) => raw,
        Err(e) => {
            let message = tr!(l, "config-unreadable", error = e.to_string());
            eprintln!("{} {message}", error_label());
            // Not 1, which `get` keeps for a setting that is not saved.
            std::process::exit(UNREADABLE);
        }
    };
    let shown = path.display().to_string();
    // A setting of the wrong kind: `show` and `get` print what the file
    // holds, which the other commands are not following. `set` and `unset`
    // may be mending it, and say so themselves if the save is refused.
    if matches!(action, ConfigAction::Show { .. } | ConfigAction::Get { .. })
        && let Err(source) = dmm_shared::check_raw(&raw)
    {
        let e = dmm_shared::LoadError::Parse {
            path: path.clone(),
            source,
        };
        eprintln!(
            "{} {}",
            warning_label(),
            tr!(l, "connect-settings-unreadable", error = e.to_string())
        );
    }
    match action {
        ConfigAction::Show { all } => {
            show(l, &path, &raw, all)?;
            Ok(())
        }
        ConfigAction::Get { key } => {
            match saved(&raw, key) {
                Some(value) => println!("{value}"),
                // Quiet, as `git config --get` is: the status says it.
                None => std::process::exit(1),
            }
            Ok(())
        }
        ConfigAction::Unset { key } => unset(l, &path, &mut raw, key),
        ConfigAction::Set { setting } => {
            let (key, value) = stored(l, setting, &raw, bluetooth)?;
            let Some(value) = value else {
                // `language system`: the default, which is no key.
                return unset(l, &path, &mut raw, key);
            };
            raw.insert(key.name().to_string(), value);
            save(l, &path, &raw)?;
            let value = saved(&raw, key).unwrap_or_default();
            eprintln!(
                "{}",
                tr!(
                    l,
                    "config-saved",
                    key = key.name(),
                    value = value,
                    path = shown
                )
            );
            Ok(())
        }
    }
}

/// Take `key` out of the file, which is left alone when it holds none.
fn unset(l: &Localizer, path: &Path, raw: &mut RawSettings, key: ConfigKey) -> Result<(), Failure> {
    let shown = path.display().to_string();
    // Not `remove`, which moves the file's last key into the gap.
    if raw.shift_remove(key.name()).is_none() {
        eprintln!(
            "{}",
            tr!(l, "config-already-unset", key = key.name(), path = shown)
        );
        return Ok(());
    }
    save(l, path, raw)?;
    eprintln!(
        "{}",
        tr!(l, "config-removed", key = key.name(), path = shown)
    );
    Ok(())
}

/// Write `raw` back, or say why it was not.
fn save(l: &Localizer, path: &Path, raw: &RawSettings) -> Result<(), Failure> {
    dmm_shared::save_raw(path, raw).map_err(|e| {
        tr!(
            l,
            "config-save-failed",
            path = path.display().to_string(),
            error = e.to_string()
        )
        .into_owned()
        .into()
    })
}

/// `key`'s value in the file as `config set` takes it back, `None` when
/// the file doesn't hold one: no key, or the empty value dmm-gui writes for
/// one not chosen. A value of a kind the key never has, which only a hand
/// edit leaves, prints as the JSON it is.
fn saved(raw: &RawSettings, key: ConfigKey) -> Option<String> {
    let value = raw.get(key.name())?;
    match (key, value) {
        (_, Value::Null) => None,
        (ConfigKey::Bluetooth, Value::Bool(on)) => Some(if *on { ON } else { OFF }.to_string()),
        (ConfigKey::BluetoothDevice, Value::Object(device)) => device
            .get("selector")
            .and_then(Value::as_str)
            .filter(|selector| !selector.is_empty())
            .map(str::to_string),
        (
            ConfigKey::DeviceFamily | ConfigKey::MockMode | ConfigKey::Language,
            Value::String(text),
        ) => Some(text.clone()).filter(|text| !text.is_empty()),
        (_, other) => Some(other.to_string()),
    }
}

/// What applies when `key` is not set.
fn default_text(l: &Localizer, key: ConfigKey) -> Cow<'_, str> {
    match key {
        ConfigKey::DeviceFamily => tr!(l, "config-default-device-family"),
        ConfigKey::Bluetooth => tr!(l, "config-default-bluetooth"),
        ConfigKey::MockMode => tr!(l, "config-default-mock-mode"),
        ConfigKey::Language => tr!(l, "config-default-language"),
        ConfigKey::BluetoothDevice => tr!(l, "config-default-bluetooth-device"),
    }
}

/// `config show`: where the file is, a `key = value` line per shared
/// setting it holds and a comment line per one it doesn't, then how many
/// settings of dmm-gui's the file has, or with `all` those settings as they
/// are.
fn show(l: &Localizer, path: &Path, raw: &RawSettings, all: bool) -> Result<(), Failure> {
    use clap::ValueEnum as _;

    let shown = path.display().to_string();
    let file = if path.exists() {
        tr!(l, "config-file", path = shown)
    } else {
        tr!(l, "config-file-missing", path = shown)
    };
    println!("{file}\n");
    for &key in ConfigKey::value_variants() {
        match saved(raw, key) {
            Some(value) => println!("{} = {value}{}", key.name(), device_name(raw, key)),
            None => {
                let default = default_text(l, key);
                let line = tr!(l, "config-not-set", key = key.name(), default = default);
                println!("{}", style(line).dim());
            }
        }
    }
    let rest: RawSettings = raw
        .iter()
        .filter(|(key, _)| !dmm_shared::SHARED_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if rest.is_empty() {
        return Ok(());
    }
    if all {
        println!("\n{}", tr!(l, "config-gui-settings"));
        println!("{}", serde_json::to_string_pretty(&rest)?);
    } else {
        let count = tr!(l, "config-gui-settings-count", count = rest.len());
        println!("\n{}", style(count).dim());
    }
    Ok(())
}

/// After the Bluetooth device's address on its `config show` line: the name
/// it was saved under, when that says more than the address.
fn device_name(raw: &RawSettings, key: ConfigKey) -> String {
    if key != ConfigKey::BluetoothDevice {
        return String::new();
    }
    match saved_device(raw) {
        Some(device) if !device.name.is_empty() && device.name != device.selector => {
            format!(" ({})", device.name)
        }
        _ => String::new(),
    }
}

/// The Bluetooth device the file holds, if it holds one that reads as one.
fn saved_device(raw: &RawSettings) -> Option<BluetoothDevice> {
    serde_json::from_value(raw.get(ConfigKey::BluetoothDevice.name())?.clone()).ok()
}

/// The key `setting` names and the value to store under it as dmm-gui
/// stores one, `None` for the default, which is stored as no key. A value
/// no parser could check on the command line is refused here, as clap
/// refuses one.
fn stored(
    l: &Localizer,
    setting: ConfigSet,
    raw: &RawSettings,
    bluetooth: bool,
) -> Result<(ConfigKey, Option<Value>), Failure> {
    Ok(match setting {
        ConfigSet::DeviceFamily { device } => {
            let Ok(pick) = dmm_shared::session::resolve_device(Some(&device), None) else {
                let reason = l.help().unknown_device().into_owned();
                refuse(l, "device_family", "device", &device, reason)
            };
            (ConfigKey::DeviceFamily, Some(pick.id().into()))
        }
        ConfigSet::Bluetooth { search } => {
            (ConfigKey::Bluetooth, Some((search == OnOff::On).into()))
        }
        ConfigSet::MockMode { mock_mode } => (ConfigKey::MockMode, Some(mock_mode.label().into())),
        ConfigSet::Language { language } => (
            ConfigKey::Language,
            match language {
                Lang::System => None,
                Lang::Language(language) => Some(language.id.into()),
            },
        ),
        ConfigSet::BluetoothDevice { address } => {
            if !dmm_lib::BLUETOOTH_SUPPORTED {
                return Err(tr!(l, "config-no-bluetooth-build").into_owned().into());
            }
            if !dmm_lib::is_bluetooth_selector(&address) {
                let reason = tr!(l, "config-not-an-address").into_owned();
                refuse(l, "bluetooth_device", "address", &address, reason)
            }
            let heard = bluetooth.then(|| heard_device(l, &address)).flatten();
            let device = bluetooth_device(address, saved_device(raw), heard);
            (
                ConfigKey::BluetoothDevice,
                Some(serde_json::to_value(device)?),
            )
        }
    })
}

/// Scan for the Bluetooth device at `address`, saying when it went unheard.
fn heard_device(l: &Localizer, address: &str) -> Option<dmm_lib::DeviceInfo> {
    // The scan takes seconds, so say what the wait is for.
    eprintln!("{}", style(tr!(l, "list-scanning")).dim());
    let listing = dmm_lib::list_bluetooth_devices().unwrap_or_else(|e| {
        // A stack that is off or missing: the address is saved all the
        // same, for when it is back.
        eprintln!("{}", style(l.error(&e)).dim());
        dmm_lib::BluetoothListing::default()
    });
    let heard = listing
        .devices
        .into_iter()
        .filter(|d| !d.not_heard)
        .chain(listing.unrecognised)
        .find(|d| d.path.eq_ignore_ascii_case(address));
    if heard.is_none() {
        eprintln!(
            "{} {}",
            note_label(),
            tr!(l, "config-bluetooth-not-heard", address = address)
        );
    }
    heard
}

/// The Bluetooth device at `address` as the file keeps it: under the name a
/// scan `heard` it by, as dmm-gui's list names it, else the name it was
/// saved under `before`, else its address. Never an empty name: both
/// binaries show it.
fn bluetooth_device(
    address: String,
    before: Option<BluetoothDevice>,
    heard: Option<dmm_lib::DeviceInfo>,
) -> BluetoothDevice {
    let before = before.filter(|d| d.selector.eq_ignore_ascii_case(&address));
    match (heard, before) {
        // As the scan spells the address, which is how dmm-gui saves it.
        (Some(heard), before) => BluetoothDevice {
            name: heard.product.unwrap_or_else(|| heard.path.clone()),
            selector: heard.path,
            report_asked: before.is_some_and(|d| d.report_asked),
        },
        (None, Some(before)) => before,
        (None, None) => {
            // As a scan spells an address, which dmm-gui matches to the
            // letter; an identifier has no colons and stays as typed.
            let address = if address.contains(':') {
                address.to_ascii_uppercase()
            } else {
                address
            };
            BluetoothDevice {
                name: address.clone(),
                selector: address,
                report_asked: false,
            }
        }
    }
}

/// End the run on `value` of `config set <setting>`'s argument `id`,
/// refused for `reason`, as clap ends one on a value its parser refuses.
fn refuse(l: &Localizer, setting: &str, id: &str, value: &str, reason: String) -> ! {
    let mut cmd = cli::command(l);
    cmd.build();
    let set = ["config", "set", setting]
        .iter()
        .try_fold(&cmd, |cmd, name| cmd.find_subcommand(name))
        .unwrap_or(&cmd);
    let refused = arg_errors::refused(set, id, value, reason);
    arg_errors::exit(refused, l, &cli::hidden_subcommands())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ValueEnum as _;
    use serde_json::json;

    fn raw(value: Value) -> RawSettings {
        match value {
            Value::Object(map) => map,
            other => panic!("not an object: {other}"),
        }
    }

    /// `config get` and `set` name the keys the settings file has.
    #[test]
    fn the_keys_are_the_shared_settings() {
        let named: Vec<&str> = ConfigKey::value_variants()
            .iter()
            .map(|key| key.name())
            .collect();
        assert_eq!(named, dmm_shared::SHARED_KEYS);
        for key in ConfigKey::value_variants() {
            let typed = key.to_possible_value().expect("no key is skipped");
            assert_eq!(typed.get_name(), key.name());
        }
    }

    /// A saved value prints as `config set` takes it; what dmm-gui writes
    /// for a setting not chosen reads as not set.
    #[test]
    fn a_saved_value_reads_as_it_is_typed() {
        let file = raw(json!({
            "device_family": "ut61eplus",
            "bluetooth": false,
            "mock_mode": "",
            "bluetooth_device": {"selector": "12:34:56:78:9A:BC", "name": "UT-D07B"},
        }));
        let get = |key| saved(&file, key);
        assert_eq!(get(ConfigKey::DeviceFamily).as_deref(), Some("ut61eplus"));
        assert_eq!(get(ConfigKey::Bluetooth).as_deref(), Some("off"));
        assert_eq!(get(ConfigKey::MockMode), None);
        assert_eq!(get(ConfigKey::Language), None);
        assert_eq!(
            get(ConfigKey::BluetoothDevice).as_deref(),
            Some("12:34:56:78:9A:BC")
        );
        assert_eq!(device_name(&file, ConfigKey::BluetoothDevice), " (UT-D07B)");
        // A hand edit's wrong kind of value is shown, not hidden.
        let odd = raw(json!({"bluetooth": "yes"}));
        assert_eq!(
            saved(&odd, ConfigKey::Bluetooth).as_deref(),
            Some("\"yes\"")
        );
    }

    /// With no scan, a device keeps the name it was saved under, and a new
    /// one goes by its address until a scan hears it.
    #[test]
    fn an_unheard_bluetooth_device_is_never_nameless() {
        let address = "12:34:56:78:9A:BC".to_string();
        let new = bluetooth_device(address.clone(), None, None);
        assert_eq!(new.name, address);
        assert_eq!(new.selector, address);

        let before = BluetoothDevice {
            selector: address.clone(),
            name: "UT-D07B".to_string(),
            report_asked: true,
        };
        let kept = bluetooth_device(address.to_lowercase(), Some(before.clone()), None);
        assert_eq!(kept, before);

        let other = bluetooth_device("12:34:56:78:9a:bd".to_string(), Some(before), None);
        assert_eq!(other.selector, "12:34:56:78:9A:BD");
        assert_eq!(other.name, "12:34:56:78:9A:BD");
        assert!(!other.report_asked);
    }

    /// A device a scan heard is saved as the scan spells it, under the name
    /// it goes by, else its address, keeping whether its report was asked
    /// for; an identifier with no colons, as macOS gives, stays as typed.
    #[test]
    fn a_heard_bluetooth_device_is_saved_as_the_scan_spells_it() {
        let heard = |product: Option<&str>| dmm_lib::DeviceInfo {
            path: "12:34:56:78:9A:BC".to_string(),
            product: product.map(str::to_string),
            serial: None,
            transport: dmm_lib::BLUETOOTH,
            not_heard: false,
        };
        let typed = "12:34:56:78:9a:bc".to_string();
        let named = bluetooth_device(typed.clone(), None, Some(heard(Some("UT-D07B"))));
        assert_eq!(
            named,
            BluetoothDevice {
                selector: "12:34:56:78:9A:BC".to_string(),
                name: "UT-D07B".to_string(),
                report_asked: false,
            }
        );
        let nameless = bluetooth_device(typed.clone(), None, Some(heard(None)));
        assert_eq!(nameless.name, "12:34:56:78:9A:BC");
        let before = BluetoothDevice {
            selector: "12:34:56:78:9A:BC".to_string(),
            name: "Old name".to_string(),
            report_asked: true,
        };
        let renamed = bluetooth_device(typed, Some(before), Some(heard(Some("UT-D07B"))));
        assert_eq!(renamed.name, "UT-D07B");
        assert!(renamed.report_asked, "asked once, not again");

        let uuid = "0a1B2c3D-0000-1000-8000-00805F9B34FB".to_string();
        let kept = bluetooth_device(uuid.clone(), None, None);
        assert_eq!(kept.selector, uuid);
        assert_eq!(kept.name, uuid);
    }
}
