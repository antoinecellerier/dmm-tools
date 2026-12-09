//! `dmm-cli config`: what it writes to the settings file, what it refuses,
//! and that the commands that read the file follow it.
//!
//! Each test has a settings folder of its own, since these write one. The
//! file's place under it differs by platform, so the tests ask `config
//! show` where it is.

mod common;

use common::dmm_cli;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A run of `dmm-cli` whose settings file is `name`'s own.
struct Settings {
    folder: PathBuf,
}

impl Settings {
    /// An empty settings folder for the test `name`.
    fn empty(name: &str) -> Self {
        let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        // A run before this one left its file.
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("settings folder");
        Self { folder }
    }

    fn cli(&self) -> Command {
        let mut cmd = dmm_cli();
        cmd.env("XDG_CONFIG_HOME", &self.folder)
            .env("HOME", &self.folder)
            .env("APPDATA", &self.folder);
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.cli().args(args).output().expect("run dmm-cli")
    }

    /// `args` run, which must succeed: its standard output.
    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    }

    /// Where the settings file is, as `config show` says.
    fn path(&self) -> PathBuf {
        // In English whatever language a test saved.
        let shown = self.ok(&["--lang", "en-US", "config", "show"]);
        let first = shown.lines().next().expect("a first line");
        let path = first
            .strip_prefix("Settings file: ")
            .unwrap_or_else(|| panic!("no path in {first:?}"));
        PathBuf::from(path.strip_suffix(" (not there yet)").unwrap_or(path))
    }

    /// The settings file, parsed; `None` when there is none.
    fn file(&self) -> Option<serde_json::Value> {
        let contents = std::fs::read_to_string(self.path()).ok()?;
        Some(serde_json::from_str(&contents).expect("the settings file is JSON"))
    }

    /// Put `contents` where the settings file goes.
    fn write(&self, contents: &str) {
        let path = self.path();
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("settings folder");
        std::fs::write(path, contents).expect("settings file");
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("utf-8")
}

/// What was set is what `get` prints, `show` lists and the file holds, as
/// dmm-gui stores each: an alias under the device's id, the system's
/// language as no key.
#[test]
fn set_saves_each_setting_as_the_gui_stores_it() {
    let s = Settings::empty("dmm-cli-config-set");
    assert_eq!(s.file(), None);

    s.ok(&["config", "set", "device_family", "ut61e+"]);
    s.ok(&["config", "set", "bluetooth", "off"]);
    s.ok(&["config", "set", "mock_mode", "ohm"]);
    s.ok(&["config", "set", "language", "fr_FR"]);
    // English from here on, whatever was just saved.
    let get = |key: &str| s.ok(&["--lang", "en-US", "config", "get", key]);
    assert_eq!(get("device_family"), "ut61eplus\n");
    assert_eq!(get("bluetooth"), "off\n");
    assert_eq!(get("mock_mode"), "ohm\n");
    assert_eq!(get("language"), "fr\n");
    assert_eq!(
        s.file(),
        Some(serde_json::json!({
            "device_family": "ut61eplus",
            "bluetooth": false,
            "mock_mode": "ohm",
            "language": "fr",
        }))
    );

    let shown = s.ok(&["--lang", "en-US", "config", "show"]);
    for line in [
        "device_family = ut61eplus",
        "bluetooth = off",
        "mock_mode = ohm",
        "language = fr",
        "# bluetooth_device is not set: the first Bluetooth device found by name is opened",
    ] {
        assert!(shown.lines().any(|l| l == line), "no {line:?} in:\n{shown}");
    }

    s.ok(&["--lang", "en-US", "config", "set", "language", "system"]);
    s.ok(&["config", "set", "device_family", "auto"]);
    s.ok(&["config", "unset", "mock_mode"]);
    assert_eq!(
        s.file(),
        Some(serde_json::json!({"device_family": "auto", "bluetooth": false}))
    );
    // Removing what is not there changes nothing and is no failure.
    s.ok(&["config", "unset", "mock_mode"]);
    let fresh = Settings::empty("dmm-cli-config-set-nothing");
    fresh.ok(&["config", "set", "language", "system"]);
    assert_eq!(fresh.file(), None);
}

/// A setting the file doesn't hold prints nothing, and the status says so.
#[test]
fn get_of_an_unset_setting_exits_1_with_no_output() {
    let s = Settings::empty("dmm-cli-config-get");
    let out = s.run(&["config", "get", "device_family"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "");
    assert_eq!(text(&out.stderr), "");
    // What dmm-gui writes for a setting not chosen is not set either.
    s.write(r#"{"device_family": "", "mock_mode": ""}"#);
    assert_eq!(
        s.run(&["config", "get", "mock_mode"]).status.code(),
        Some(1)
    );
}

/// A value its flag would refuse is refused the same way, and nothing is
/// written.
#[test]
fn a_bad_value_is_refused_and_nothing_is_written() {
    let s = Settings::empty("dmm-cli-config-refused");
    for (args, wanted) in [
        (
            ["device_family", "ut999"],
            "invalid value 'ut999' for '<DEVICE>': no such device",
        ),
        (["mock_mode", "sideways"], "invalid value 'sideways'"),
        (["language", "tlh"], "invalid value 'tlh'"),
        (["bluetooth", "maybe"], "invalid value 'maybe'"),
        (
            ["bluetooth_device", "the-blue-one"],
            "invalid value 'the-blue-one' for '<ADDRESS>'",
        ),
    ] {
        let out = s.run(&["config", "set", args[0], args[1]]);
        let stderr = text(&out.stderr);
        // A build without Bluetooth says that before it reads the address.
        if args[0] == "bluetooth_device" && stderr.contains("no Bluetooth support") {
            assert_eq!(out.status.code(), Some(1), "{stderr}");
        } else {
            assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
            assert!(stderr.contains(wanted), "{args:?}: {stderr}");
        }
    }
    assert_eq!(s.file(), None);
}

/// The keys dmm-gui alone reads, and one no build here knows, come through
/// a change, and `show` prints them.
#[test]
fn the_rest_of_the_file_is_kept() {
    let s = Settings::empty("dmm-cli-config-kept");
    s.write(
        r#"{"device_family": "ut8803", "theme": "Dark", "zoom_pct": 125, "from_a_newer_build": [1, 2]}"#,
    );
    s.ok(&["config", "set", "device_family", "ut181a"]);
    s.ok(&["config", "unset", "bluetooth"]);
    // A key taken out leaves the others in their order.
    s.write(
        r#"{"mock_mode": "ohm", "device_family": "ut181a", "theme": "Dark", "zoom_pct": 125, "from_a_newer_build": [1, 2]}"#,
    );
    s.ok(&["config", "unset", "mock_mode"]);
    let order = std::fs::read_to_string(s.path()).unwrap();
    let at = |key: &str| order.find(key).unwrap_or_else(|| panic!("no {key}"));
    let keys = ["device_family", "theme", "zoom_pct", "from_a_newer_build"];
    assert!(
        keys.windows(2).all(|pair| at(pair[0]) < at(pair[1])),
        "{order}"
    );
    assert_eq!(
        s.file(),
        Some(serde_json::json!({
            "device_family": "ut181a",
            "theme": "Dark",
            "zoom_pct": 125,
            "from_a_newer_build": [1, 2],
        }))
    );
    // `show` counts them, and `--all` prints them.
    let shown = s.ok(&["config", "show"]);
    assert!(shown.contains("device_family = ut181a"), "{shown}");
    // The first line is the file's path, which may contain any word.
    let mut settings = shown.lines().skip(1);
    assert!(
        shown.contains("# dmm-gui's own settings: 3 (--all shows them)")
            && settings.all(|line| !line.contains("theme")),
        "{shown}"
    );
    let all = s.ok(&["config", "show", "--all"]);
    assert!(
        all.contains("device_family = ut181a") && all.contains(r#""theme": "Dark""#),
        "{all}"
    );
}

/// A file that is no JSON object is said to be, and left byte for byte.
#[test]
fn a_broken_file_is_left_as_it_is() {
    let s = Settings::empty("dmm-cli-config-broken");
    s.write("{}");
    let path = s.path();
    for contents in [r#"{"device_family": "ut88"#, r#"["ut8803"]"#] {
        std::fs::write(&path, contents).expect("settings file");
        for args in [
            &["config", "set", "bluetooth", "off"][..],
            &["config", "unset", "bluetooth"],
            &["config", "get", "bluetooth"],
            &["config", "show"],
        ] {
            let out = s.run(args);
            let stderr = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{args:?}: {stderr}");
            assert!(
                stderr.contains("The settings file was left as it is"),
                "{args:?}: {stderr}"
            );
            // The reason once, not under a warning as well.
            assert_eq!(stderr.matches("cannot parse").count(), 1, "{stderr}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
        }
    }
}

/// A broken file doesn't stop the other commands: each runs as if there
/// were none, after one warning, and so does a run refused for its
/// arguments.
#[test]
fn a_broken_file_is_warned_of_and_the_run_goes_on() {
    let s = Settings::empty("dmm-cli-main-broken");
    s.write("{}");
    std::fs::write(s.path(), r#"{"device_family": "ut88"#).expect("settings file");
    let warning = "Warning: saved settings ignored until the settings file is fixed or deleted";

    let out = s.run(&["--device", "mock", "read", "--count", "1"]);
    let stderr = text(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert_eq!(stderr.matches(warning).count(), 1, "{stderr}");
    assert_eq!(text(&out.stdout).lines().count(), 1);

    let out = s.run(&["--bogus"]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(stderr.starts_with(warning), "{stderr}");
    assert!(stderr.contains("unexpected argument '--bogus'"), "{stderr}");
}

/// A shared setting of the wrong kind stops a save of another, and is
/// mended by setting it.
#[test]
fn a_setting_of_the_wrong_kind_is_mended_by_setting_it() {
    let s = Settings::empty("dmm-cli-config-mended");
    s.write(r#"{"bluetooth": "yes", "theme": "Dark"}"#);
    let out = s.run(&["config", "set", "mock_mode", "ohm"]);
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(
        stderr.contains("Could not save") && stderr.contains("bluetooth: invalid type"),
        "{stderr}"
    );
    // `show` and `get` print the file, and say no command follows it.
    for args in [&["config", "show"][..], &["config", "get", "bluetooth"]] {
        let out = s.run(args);
        assert!(out.status.success(), "{out:?}");
        let stderr = text(&out.stderr);
        assert!(
            stderr.contains("Warning: saved settings ignored") && stderr.contains("bluetooth:"),
            "{stderr}"
        );
    }

    let out = s.run(&["config", "set", "bluetooth", "on"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        s.file(),
        Some(serde_json::json!({"bluetooth": true, "theme": "Dark"}))
    );
}

/// What `config` saved is what the other commands open.
#[test]
fn read_follows_what_config_saved() {
    let s = Settings::empty("dmm-cli-config-followed");
    s.ok(&["config", "set", "device_family", "mock"]);
    s.ok(&["config", "set", "mock_mode", "ohm"]);
    let csv = s.ok(&["read", "--count", "1", "--format", "csv"]);
    assert!(csv.contains(",k\u{3a9},"), "pinned to ohm: {csv}");
}

/// A Bluetooth device set with the radio's search off is saved without a
/// scan, under its address, and is what `get` prints.
#[test]
fn a_bluetooth_device_is_saved_by_address() {
    let s = Settings::empty("dmm-cli-config-bluetooth");
    let address = "12:34:56:78:9A:BC";
    let out = s.run(&[
        "--no-bluetooth",
        "config",
        "set",
        "bluetooth_device",
        address,
    ]);
    if text(&out.stderr).contains("no Bluetooth support") {
        return;
    }
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        s.ok(&["config", "get", "bluetooth_device"]),
        format!("{address}\n")
    );
    assert_eq!(
        s.file(),
        Some(serde_json::json!({
            "bluetooth_device": {"selector": address, "name": address, "report_asked": false},
        }))
    );
}

/// With no action, `config` lists its actions; the help of a setting lists
/// its values.
#[test]
fn help_lists_the_actions_and_the_values() {
    let s = Settings::empty("dmm-cli-config-help");
    let out = s.run(&["config"]);
    assert_eq!(out.status.code(), Some(2));
    let usage = text(&out.stderr);
    for action in ["show", "get", "set", "unset"] {
        assert!(usage.contains(&format!("\n  {action} ")), "{usage}");
    }
    let devices = s.ok(&["config", "set", "device_family", "--help"]);
    assert!(
        devices.contains("ut61eplus") && devices.contains("auto"),
        "{devices}"
    );
    let modes = s.ok(&["config", "set", "mock_mode", "--help"]);
    assert!(modes.contains("Modes: dcv, acv, ohm"), "{modes}");
    let languages = s.ok(&["config", "set", "language", "--help"]);
    assert!(
        languages.contains("pt-BR") && languages.contains("system"),
        "{languages}"
    );
}

/// A bash completion script offers each setting's values after its name;
/// zsh's does too. fish's generator stops at the settings' names.
#[test]
fn completions_offer_the_values() {
    let s = Settings::empty("dmm-cli-config-completions");
    let bash = s.ok(&["completions", "bash"]);
    let offered = |setting: &str, value: &str| {
        let case = format!("config__subcmd__set__subcmd__{setting})\n");
        let words = bash
            .split(&case)
            .nth(1)
            .and_then(|after| after.lines().next())
            .unwrap_or_else(|| panic!("no case for {setting}"));
        words.split([' ', '"']).any(|word| word == value)
    };
    assert!(offered("device_family", "ut61eplus"));
    assert!(offered("device_family", "auto"));
    assert!(offered("mock_mode", "ohm"));
    assert!(offered("language", "pt-BR"));
    assert!(offered("bluetooth", "off"));
}
