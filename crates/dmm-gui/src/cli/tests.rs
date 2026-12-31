use super::*;

/// The device and clock for `typed` (`--device`) over `saved` (the
/// settings file's `device_family`), with `--mock-mode` given or not.
fn resolve_with(
    typed: Option<&str>,
    saved: &str,
    mock_mode: bool,
    scale: Option<f64>,
    preseed: Option<f64>,
) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
    let l = crate::l10n::english();
    let file = dmm_shared::SharedSettings {
        device_family: saved.to_string(),
        ..Default::default()
    };
    let pick = session::resolve_device(typed, Some(&file)).expect("a known device");
    let typed = typed.map(|_| pick.id().to_string());
    resolve_device_and_clock(&l, typed, pick.selection(), None, mock_mode, scale, preseed)
}

fn resolve(
    device: Option<&str>,
    scale: Option<f64>,
    preseed: Option<f64>,
) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
    resolve_with(device, "", false, scale, preseed)
}

/// As [`resolve`], for a session playing back a recording of `device`.
fn resolve_replay(
    device: &'static str,
    preseed: Option<f64>,
) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
    let l = crate::l10n::english();
    let auto = registry::Selection::Auto;
    resolve_device_and_clock(&l, None, auto, Some(device), false, None, preseed)
}

/// The refusal of a mock-only flag, against the flag `id`.
fn mock_only(id: &'static str, flag: MockOnly) -> Refusal {
    Refusal {
        id,
        reason: crate::l10n::english().help().mock_only(flag).into_owned(),
    }
}

#[test]
fn without_the_clock_flags_the_session_runs_on_wall_time() {
    let (device, clock) = resolve(None, None, None).expect("no flags");
    assert_eq!(device, None, "no flag implies no device");
    assert!(clock.is_real());
}

/// Nothing implies the mock: a mock-only flag with nothing named is
/// refused against that flag, as under Auto-detect.
#[test]
fn a_mock_only_flag_alone_is_refused() {
    assert_eq!(
        resolve(None, Some(30.0), None).unwrap_err(),
        mock_only("mock_clock_scale", MockOnly::Clock)
    );
    assert_eq!(
        resolve(None, None, Some(90.0)).unwrap_err(),
        mock_only("mock_clock_preseed", MockOnly::Clock)
    );
    assert_eq!(
        resolve_with(None, "", true, None, None).unwrap_err(),
        mock_only("mock_mode", MockOnly::MockMode)
    );
}

/// A saved mock is the session's device as a typed one is, and pins
/// nothing for the session: the Settings row keeps naming it.
#[test]
fn a_saved_mock_takes_the_mock_only_flags() {
    let (device, clock) = resolve_with(None, "mock", true, None, Some(90.0)).expect("saved mock");
    assert_eq!(device, None);
    assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
    // Another simulated meter takes the clock flags, not --mock-mode.
    assert!(resolve_with(None, "mock-zt5b", false, Some(5.0), None).is_ok());
    assert_eq!(
        resolve_with(None, "mock-zt5b", true, None, None).unwrap_err(),
        mock_only("mock_mode", MockOnly::MockMode)
    );
    // A saved meter on a cable refuses them, unless --device names the mock.
    assert_eq!(
        resolve_with(None, "ut61eplus", true, None, None).unwrap_err(),
        mock_only("mock_mode", MockOnly::MockMode)
    );
    assert!(resolve_with(Some("mock"), "ut61eplus", true, Some(5.0), None).is_ok());
}

#[test]
fn an_explicit_mock_device_takes_the_clock_flags() {
    let (device, clock) = resolve(Some("mock"), None, Some(90.0)).expect("mock device");
    assert_eq!(device.as_deref(), Some("mock"));
    assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
}

/// Virtual time on a USB-paced meter would stamp readings with instants it
/// never produced, so the flags are refused rather than ignored.
#[test]
fn a_hardware_device_refuses_the_clock_flags() {
    assert_eq!(
        resolve(Some("ut61eplus"), None, Some(90.0)).unwrap_err(),
        mock_only("mock_clock_preseed", MockOnly::Clock)
    );
    assert_eq!(
        resolve(Some("ut61eplus"), Some(30.0), None).unwrap_err(),
        mock_only("mock_clock_scale", MockOnly::Clock)
    );
    // Without the flags the same device is of course fine.
    assert!(resolve(Some("ut61eplus"), None, None).is_ok());
}

/// `auto` names no meter, but the one it finds is real hardware — so it
/// takes the refusal, and is not mistaken for an unknown device that
/// silently leaves the flags alone.
#[test]
fn auto_detect_is_hardware_for_the_clock_flags() {
    assert_eq!(
        resolve(Some("auto"), None, Some(90.0)).unwrap_err(),
        mock_only("mock_clock_preseed", MockOnly::Clock)
    );
    let (device, clock) = resolve(Some("auto"), None, None).expect("no clock flags");
    assert_eq!(device.as_deref(), Some("auto"));
    assert!(clock.is_real());
}

/// A recording is a hardware meter's frames, but no meter is on the cable
/// and the file paces its own playback — so the clock flags apply, and a
/// preseed can put a whole recording on screen at launch.
#[test]
fn a_replay_takes_the_clock_flags() {
    let (device, clock) = resolve_replay("ut61eplus", Some(90.0)).expect("replay");
    assert_eq!(device.as_deref(), Some("ut61eplus"));
    assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
}

/// The file says which meter it was recorded from, so that is the meter
/// the session runs as — clap refuses a `--device` that would disagree.
#[test]
fn a_replay_names_its_own_device() {
    let (device, clock) = resolve_replay("ut181a", None).expect("replay");
    assert_eq!(device.as_deref(), Some("ut181a"));
    assert!(clock.is_real());
}

/// An import is loaded whole, not paced on the session clock, so the
/// clock flags have nothing to bend: clap refuses them, as dmm-cli does.
#[test]
fn an_import_refuses_the_clock_flags() {
    for extra in [["--mock-clock-scale", "5"], ["--mock-clock-preseed", "5"]] {
        let err = Args::try_parse_from(
            ["dmm-gui", "--import", "readings.csv"]
                .into_iter()
                .chain(extra),
        )
        .err()
        .expect("an import is not paced");
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::ArgumentConflict,
            "{err}"
        );
    }
}

/// And the refusal is clap's, so it is spelled out before anything opens.
#[test]
fn a_replay_refuses_a_second_answer_to_which_meter() {
    for extra in [["--device", "mock"], ["--mock-mode", "dcv"]] {
        let err = Args::try_parse_from(
            ["dmm-gui", "--replay", "session.replay"]
                .into_iter()
                .chain(extra),
        )
        // `.err()`, not `expect_err`: `Args` is not `Debug`.
        .err()
        .expect("the recording already names the meter");
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::ArgumentConflict,
            "{err}"
        );
    }
}

#[test]
fn the_args_are_well_formed() {
    Args::command().debug_assert();
}

/// `--completions` prints a script and exits, so a flag given with it
/// would be silently dropped; clap refuses the pair instead.
#[test]
fn completions_take_no_other_flag() {
    let err = Args::try_parse_from(["dmm-gui", "--completions", "zsh", "--device", "mock"])
        .err()
        .expect("--completions stands alone");
    assert_eq!(
        err.kind(),
        clap::error::ErrorKind::ArgumentConflict,
        "{err}"
    );
}

/// The values are keyed on the flags' ids; a renamed field would drop
/// them from the script without an error.
#[test]
fn completions_offer_devices_and_mock_modes() {
    let mut script = Vec::new();
    clap_complete::generate(
        clap_complete::Shell::Bash,
        &mut completion_command(),
        "dmm-gui",
        &mut script,
    );
    let script = String::from_utf8(script).unwrap();
    assert!(script.contains("auto ut61eplus"), "no device ids");
    assert!(script.contains("dcv acv"), "no mock modes");
}

/// `max` converts a replay in `dmm-cli read`; the GUI says so rather
/// than calling it a bad number.
#[test]
fn the_max_clock_scale_is_refused_by_name() {
    let err = Args::try_parse_from(["dmm-gui", "--mock-clock-scale", "max"])
        .err()
        .expect("the GUI takes a factor");
    assert!(err.to_string().contains("dmm-cli read"), "{err}");
    assert!(Args::try_parse_from(["dmm-gui", "--mock-clock-scale", "20"]).is_ok());
}

/// The message clap prints has to say which flag was wrong; the reason
/// comes from the shared validator.
#[test]
fn a_bad_value_is_reported_against_its_flag() {
    let err = resolve(None, Some(0.0), None).unwrap_err();
    assert_eq!(err.id, "mock_clock_scale");
    assert!(err.reason.contains("got '0'"), "{err:?}");
    let err = resolve(None, Some(2.0), Some(-1.0)).unwrap_err();
    assert_eq!(err.id, "mock_clock_preseed");
    assert!(err.reason.contains("got '-1'"), "{err:?}");
}

const GUI_HELP_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../i18n/en-US/gui-help.ftl");

const GUI_HELP_HEADER: &str = "\
dmm-gui's --help: what the program and each option do.

Generated from the doc comments in crates/dmm-gui/src/cli.rs by
`UPDATE_L10N=1 cargo test -p dmm-gui gui_help_ftl`: edit those, not this
file. The run names each ID whose English changed. When the meaning changed
too, delete that message from every language's gui-help.ftl, so it shows in
English until it is translated again.

IDs follow the options: dmm-gui--replay.help is what --replay does. clap
wraps each paragraph to the terminal's width: keep a paragraph on one line.
Option names (--device), values (auto, mock) and command lines ('dmm-cli
list') stay as they are. The help built as the program runs is in
gui/command-line.ftl, and clap's own words around these texts (Usage:,
Options:, [possible values: …]) are in shared.ftl.";

/// `gui-help.ftl` holds the doc comments as they are now.
#[test]
fn gui_help_ftl_follows_the_doc_comments() {
    use std::io::Write;
    let path = std::path::Path::new(GUI_HELP_PATH);
    let current = std::fs::read_to_string(path).unwrap_or_default();
    let rendered = clap_help::render(&Args::command(), GUI_HELP_HEADER);
    if rendered == current {
        return;
    }
    let changes = clap_help::changes(&current, &rendered);
    let summary = format!(
        "English changed: {:?}\nadded: {:?}\nremoved: {:?}",
        changes.changed, changes.added, changes.removed
    );
    if std::env::var_os("UPDATE_L10N").is_some() {
        dmm_shared::write_atomic(path, rendered.as_bytes()).expect("write gui-help.ftl");
        // Past the test harness's capture, so a passing run shows it.
        let _ = writeln!(
            std::io::stderr(),
            "i18n/en-US/gui-help.ftl regenerated.\n{summary}"
        );
    } else {
        panic!(
            "i18n/en-US/gui-help.ftl is out of date; run \
             `UPDATE_L10N=1 cargo test -p dmm-gui gui_help_ftl` and commit it.\n{summary}"
        );
    }
}

/// No option's values say what they do, so none needs a parser of its
/// own to carry their translated help.
#[test]
fn no_value_is_described() {
    let unmapped = clap_help::unmapped_values(Args::command(), &no_described_values);
    assert!(unmapped.is_empty(), "{unmapped:?}");
}

/// `-h` or `--help`, as `cmd` prints it.
fn page(cmd: clap::Command, flag: &str) -> String {
    match cmd.try_get_matches_from(["dmm-gui", flag]) {
        Ok(_) => panic!("{flag} printed no help"),
        Err(e) => e.render().to_string(),
    }
}

/// Walked in English, the help reads as the doc comments and the run
/// time's help alone write it, byte for byte.
#[test]
fn the_english_walk_leaves_the_help_as_it_was() {
    let l = crate::l10n::english();
    for flag in ["-h", "--help"] {
        assert_eq!(
            page(command(&l), flag),
            page(with_run_time_help(Args::command(), &l), flag),
            "{flag}"
        );
    }
}

/// Laid out by the shared help layout in English, the help reads
/// exactly as clap's own.
#[test]
fn english_layout_is_claps() {
    let l = crate::l10n::english();
    let differences = help_layout::english_layout_differences(command(&l), &l);
    assert!(differences.is_empty(), "{}", differences.join("\n\n"));
}

/// Under the pseudo-locale, which marks every translated word, no
/// heading or note of clap's is left in English.
#[test]
fn no_english_layout_is_left() {
    use dmm_shared::l10n::{EN_US, Options};
    let options = Options {
        pseudo: true,
        ..Options::default()
    };
    let l = Localizer::new(&EN_US, &crate::l10n::resources(), &options);
    let left = help_layout::english_left(command(&l), &l);
    assert!(left.is_empty(), "{}", left.join("\n\n"));
}

/// What clap prints for `args`, and what the shared renderer makes of
/// the same error in English.
fn both(args: &[&str]) -> (String, String) {
    let l = crate::l10n::english();
    let e = command(&l)
        .try_get_matches_from(args)
        .expect_err("an error");
    let ours = arg_errors::render(&e, &l, &[]).to_string();
    (e.render().to_string(), ours)
}

/// Mistakes users make on dmm-gui read as clap words them.
#[test]
fn errors_match_clap() {
    for args in [
        &["dmm-gui", "--renderer", "vulkan"][..],
        &["dmm-gui", "--rendrer", "glow"],
        &["dmm-gui", "--renderer"],
        &["dmm-gui", "--mock-mode", "volts"],
        &["dmm-gui", "--replay", "a.replay", "--device", "mock"],
        &["dmm-gui", "--completions", "fish", "--no-bluetooth"],
        &["dmm-gui", "--mock-clock-scale", "max"],
        &["dmm-gui", "--update-notice", "nonsense"],
        &["dmm-gui", "extra"],
    ] {
        let (clap, ours) = both(args);
        assert_eq!(ours, clap, "{args:?}");
    }
}

/// A value refused after parsing reads as one clap's own parser
/// refuses, and in English as clap words it.
#[test]
fn a_value_refused_after_parsing_reads_as_claps() {
    let l = crate::l10n::english();
    let mut cmd = command(&l);
    cmd.build();
    for (e, first) in [
        (
            arg_errors::refused(&cmd, "device", "ut62", "why".to_string()),
            "error: invalid value 'ut62' for '--device <DEVICE>': why",
        ),
        (
            not_one_of(&cmd, "theme", "sepia", theme_values(&[])),
            "error: invalid value 'sepia' for '--theme <THEME>'",
        ),
    ] {
        let ours = arg_errors::render(&e, &l, &[]).to_string();
        assert_eq!(ours, e.render().to_string());
        assert!(ours.starts_with(first), "{ours}");
    }
}

/// A replay file holding [`ReplaySource::fixture`]'s recording, with
/// `recorded` as its `# recorded:` line.
fn replay_file(dir: &std::path::Path, recorded: &str) -> PathBuf {
    let path = dir.join("bench.replay");
    let text = format!(
        "# dmm-replay 1\n# device: ut61eplus\n# recorded: {recorded}\n\
         0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n"
    );
    std::fs::write(&path, text).unwrap();
    path
}

/// `args` after `dmm-gui`, parsed in English against a settings file
/// that names no meter.
fn parse(args: &[&str]) -> Result<Parsed, clap::Error> {
    let l = crate::l10n::english();
    let saved = dmm_shared::SharedSettings::default();
    parse_from(
        &l,
        &saved,
        std::iter::once("dmm-gui").chain(args.iter().copied()),
    )
}

fn session(args: &[&str]) -> CliOverrides {
    match parse(args) {
        Ok(Parsed::Run(overrides)) => *overrides,
        Ok(Parsed::Completions(shell)) => panic!("{args:?}: completions for {shell}"),
        Err(e) => panic!("{args:?}: {}", e.render()),
    }
}

fn refusal(args: &[&str]) -> String {
    match parse(args) {
        Err(e) => e.render().to_string(),
        Ok(_) => panic!("{args:?} was taken"),
    }
}

/// The flags a session takes, each as it overrides the settings.
#[test]
fn the_command_line_sets_the_sessions_overrides() {
    let none = session(&[]);
    assert_eq!(none.device, None);
    assert_eq!(none.theme, None);

    let typed = session(&["--device", "ut61eplus", "--theme", "light"]);
    assert_eq!(typed.device.as_deref(), Some("ut61eplus"));
    assert_eq!(
        typed.theme,
        Some(settings::ThemeChoice::Mode(settings::ThemeMode::Light))
    );
    assert!(typed.user_themes.is_none(), "a mode reads no folder");

    let builtin = &theme::named::builtin()[0];
    let named = session(&["--theme", &theme::named::flag_name(&builtin.name)]);
    assert_eq!(
        named.theme,
        Some(settings::ThemeChoice::Named(builtin.name.clone()))
    );
    assert!(named.user_themes.is_some(), "a theme reads the folder");

    let notice = session(&["--update-notice", "v0.8.0"]);
    assert_eq!(
        notice.update_notice,
        app::update_check::Tag::parse("v0.8.0")
    );

    let dir = tempfile::tempdir().unwrap();
    let path = replay_file(dir.path(), "2026-09-02T10:00:00Z");
    let path = path.to_str().unwrap();
    let replay = session(&["--replay", path, "--replay-capture-ask"]);
    assert_eq!(
        replay.device.as_deref(),
        Some("ut61eplus"),
        "the file's meter"
    );
    let source = replay.replay.expect("the replay");
    assert!(source.asks_capture);
    assert!(!source.draws_keys);
    assert!(!session(&["--replay", path]).replay.unwrap().asks_capture);

    assert!(matches!(
        parse(&["--completions", "bash"]),
        Ok(Parsed::Completions(clap_complete::Shell::Bash))
    ));
}

/// A value refused after parsing names its flag and the value typed.
#[test]
fn the_command_line_refuses_what_no_session_takes() {
    let device = refusal(&["--device", "ut62"]);
    assert!(
        device.starts_with("error: invalid value 'ut62' for '--device <DEVICE>'"),
        "{device}"
    );
    let theme = refusal(&["--theme", "sepia"]);
    assert!(
        theme.starts_with("error: invalid value 'sepia' for '--theme <THEME>'"),
        "{theme}"
    );
    let builtin = theme::named::flag_name(&theme::named::builtin()[0].name);
    assert!(theme.contains(&builtin), "the themes listed: {theme}");
    let scale = refusal(&["--device", "ut61eplus", "--mock-clock-scale", "5"]);
    assert!(
        scale.starts_with("error: invalid value '5' for '--mock-clock-scale <FACTOR>'"),
        "{scale}"
    );
    let notice = refusal(&["--update-notice", "nonsense"]);
    assert!(notice.contains("'nonsense'"), "{notice}");

    let dir = tempfile::tempdir().unwrap();
    let path = replay_file(dir.path(), "yesterday");
    let path = path.to_str().unwrap();
    let replay = refusal(&["--replay", path]);
    assert!(
        replay.starts_with(&format!("error: invalid value '{path}' for '--replay")),
        "{replay}"
    );
}

/// A replay starts at the wall time its header gives; a header that
/// gives none is refused.
#[test]
fn a_replay_starts_at_its_recorded_time() {
    let l = crate::l10n::english();
    let dir = tempfile::tempdir().unwrap();
    let path = replay_file(dir.path(), "2026-10-14T08:30:05Z");
    let source = load_replay(path.clone(), true, &l).unwrap();
    assert_eq!(
        source.recorded,
        dmm_shared::replay::recorded_at(&source.replay).unwrap()
    );
    assert_eq!(
        source.recorded,
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_791_966_605)
    );
    assert_eq!(source.path, path);
    assert!(source.draws_keys);

    let bad = replay_file(dir.path(), "yesterday");
    assert!(load_replay(bad, false, &l).is_err());
    assert!(load_replay(dir.path().join("none.replay"), false, &l).is_err());
}
