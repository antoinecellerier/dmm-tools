mod capture;
mod choice;
mod cli;
mod cmd;
mod format;
mod l10n;
mod open;
mod output;
#[cfg(test)]
mod test_fixtures;

use clap::FromArgMatches;
use clap_complete::Shell;
use cli::{CaptureArgs, Cli, ClockScale, Cmd};
use cmd::command::cmd_command;
use cmd::config::cmd_config;
use cmd::debug::cmd_debug;
use cmd::info::cmd_info;
use cmd::list::cmd_list;
use cmd::read::ReadPlan;
use cmd::settings::{cmd_get, cmd_set};
use console::style;
use dmm_lib::protocol::registry::{SelectableDevice, Selection};
use dmm_shared::help::{Diagnosis, LinksSearched};
use dmm_shared::l10n::{Localizer, arg_errors, help_layout};
use dmm_shared::session::{self, MockOnly, UnknownDevice};
use dmm_shared::tr;
use l10n::{Localized, error_label, warning_label};
use log::debug;
use open::{
    device_for_listing, open_recording_with_help, opened_device, pinned_mock_mode,
    print_no_response_help, print_setup_sections, requires_hardware, selection_id,
};

fn main() {
    // First: the language decides every line printed from here on, `--help`
    // included, so `--lang` and the settings file are read before the
    // command line is parsed. Chinese prints right on Windows 11, in Windows
    // Terminal and in the old console (cmd.exe) alike.
    let (settings, unreadable) = match dmm_shared::SharedSettings::load_if_exists() {
        Ok(settings) => (settings, None),
        Err(e) => (None, Some(e)),
    };
    let lang = cli::lang_from_argv(std::env::args_os().skip(1));
    l10n::init(lang, settings.as_ref().map_or("", |s| s.language.as_str()));
    let l = l10n::get();
    // A broken file runs as if there were none, but says so: no command
    // rewrites one it can't read, so the user is the one to fix it.
    let warn_unreadable = || {
        if let Some(e) = &unreadable {
            eprintln!(
                "{} {}",
                l10n::warning_label(),
                tr!(l, "connect-settings-unreadable", error = e.to_string()),
            );
        }
    };
    let cli = cli::command(l)
        .try_get_matches()
        .and_then(|mut m| Cli::from_arg_matches_mut(&mut m))
        .unwrap_or_else(|e| {
            warn_unreadable();
            // `--help`, `--version` and a refused command line end here,
            // before the logger below: a translator trying a broken file
            // with `--help` would otherwise never hear what loading it found.
            dmm_shared::logging::init();
            l10n::get().log_load_report();
            arg_errors::exit(e, l10n::get(), &cli::hidden_subcommands())
        });
    debug_assert_eq!(cli.lang, lang, "the pre-scan read --lang as clap does");
    // `config` reads the file again and says what it found itself.
    if !matches!(cli.command, Cmd::Config { .. }) {
        warn_unreadable();
    }
    // Before the settings file's meter applies: a report names its own meter,
    // and `--device` as typed overrides it, never the settings file's
    // choice, which a newer build may have written. Its logger keeps what
    // the library logs beside the frame that caused it, so it is installed
    // after parsing, which logs nothing.
    if let Cmd::Triage(args) = &cli.command {
        capture::install_triage_logger();
        if let Err(e) = capture::cmd_triage(args, cli.device.as_deref()) {
            // English, like everything triage prints.
            eprintln!("{} {e}", style("Error:").red().bold());
            std::process::exit(1);
        }
        return;
    }
    dmm_shared::logging::init();
    // Built before the logger, so what loading it found waits until now.
    l10n::get().log_load_report();

    // Whether the meter was named on the command line, as opposed to coming
    // from the settings file or from detection. `read --replay` and
    // `--import` ask, and the Selected line says which.
    let device_named = cli.device.is_some();

    // Nothing named a meter, so none is assumed: detection is the fallback,
    // and `--device` or the settings file pins a model when the user wants
    // one. A typed name nothing answers to is refused as clap refuses a
    // value, pointing at the list, as dmm-gui does.
    let pick = dmm_shared::session::resolve_device(cli.device.as_deref(), settings.as_ref())
        .unwrap_or_else(|UnknownDevice(raw)| {
            let mut cmd = cli::command(l);
            cmd.build();
            let reason = l.help().unknown_device().into_owned();
            let refused = arg_errors::refused(&cmd, "device", &raw, reason);
            arg_errors::exit(refused, l, &cli::hidden_subcommands())
        });
    // A replay or an import names its own meter; a saved pick is not it.
    // Before any note about the pick: a refused run opens nothing.
    refuse_mock_only_flags(l, &cli.command, pick.selection());
    let opens_the_pick = opens_the_pick(&cli.command);
    // An id a newer build saved, or a hand edit: detection stands in for
    // it, said where a meter is opened, as dmm-gui says it.
    if let Some(saved) = pick.unknown_saved.as_deref().filter(|_| opens_the_pick) {
        eprintln!(
            "{} {}",
            warning_label(),
            l.help().sentences(
                &l.help().saved_device_unknown(saved),
                &tr!(l, "connect-saved-device-unknown-fix")
            )
        );
    }
    if opens_the_pick && let Some(listing) = pick.listing {
        let by = if device_named {
            open::PickedBy::Flag
        } else {
            open::PickedBy::Settings
        };
        open::note_picked(listing, by);
    }
    let selection = pick.selection();

    let bluetooth = bluetooth_probing(cli.bluetooth, cli.no_bluetooth, settings.as_ref());
    open::note_no_bluetooth_flag(cli.no_bluetooth);
    // The saved Bluetooth device, as dmm-gui opens it.
    let chosen = settings.as_ref().filter(|_| opens_the_pick).and_then(|s| {
        let device = match selection {
            Selection::Device(device) => Some(device),
            Selection::Auto => None,
        };
        s.bluetooth_peer(cli.adapter.as_deref(), device, bluetooth)
    });
    if let Some(chosen) = chosen {
        open::note_bluetooth_device(chosen);
    }
    let opts = dmm_lib::OpenOptions {
        adapter: cli.adapter.as_deref(),
        bluetooth,
        bluetooth_peer: chosen.map(|d| d.selector.as_str()),
        stop: None,
        heard: None,
    };

    // Device-independent commands — handle before mock/real split
    let result = match cli.command {
        Cmd::List => {
            if !cmd_list(bluetooth) {
                std::process::exit(1);
            }
            Ok(())
        }
        // Run and returned from before the settings file was read.
        Cmd::Triage(_) => Ok(()),
        Cmd::Completions { shell } => {
            print_completions(l, shell);
            Ok(())
        }
        Cmd::Config { action } => cmd_config(l, action, bluetooth),

        // The mock is a registry device with nothing to open, so only the
        // commands that have no meaning without hardware branch on it here —
        // `read`, `command`, `get` and `set` pick the mock transport
        // themselves and take the same arm as every other device. Auto never
        // lands here: detecting a meter means opening a cable.
        Cmd::Info | Cmd::Debug { .. } if !requires_hardware(selection) => fail(tr!(
            l,
            "connect-needs-hardware",
            device = selection_id(selection)
        )),

        Cmd::Info => cmd_info(selection, opts),
        Cmd::Read(args) => match ReadPlan::new(l, args, selection, device_named) {
            Ok(plan) => plan.run(opts, settings.as_ref()),
            Err(refused) => fail(refused.text(l)),
        },
        Cmd::Command { action } => cmd_command(selection, opts, action),
        Cmd::Get {
            setting,
            format,
            mock_mode,
        } => cmd_get(
            selection,
            opts,
            setting,
            format,
            pinned_mock_mode(selection, mock_mode, settings.as_ref()),
        ),
        Cmd::Set {
            setting,
            choice,
            mock_mode,
        } => cmd_set(
            selection,
            opts,
            setting,
            choice,
            pinned_mock_mode(selection, mock_mode, settings.as_ref()),
        ),
        Cmd::Debug { count, interval_ms } => cmd_debug(selection, opts, count, interval_ms),
        Cmd::Capture(args) => run_capture(args, selection, opts),
    };

    open::warn_unrecognised();
    if let Err(e) = result {
        let peer = chosen.map(|d| d.selector.as_str());
        report_failure(l, &e, selection, cli.adapter.as_deref(), peer);
    }
}

/// End the run, as clap ends one, when `command` carries a mock-only flag
/// its session device can't take ([`session::mock_flags_fit`]): checked
/// before anything opens, so a meter on a cable is never opened for one.
/// A replay or an import names its own device.
fn refuse_mock_only_flags(l: &Localizer, command: &Cmd, selection: Selection) {
    let (subcommand, mock_mode, clock) = match command {
        Cmd::Read(a) if a.replay.is_none() && a.import.is_none() => {
            // `max` is for a replay alone, which `read` says itself.
            let clock = match (a.mock_clock_scale, a.mock_clock_preseed) {
                (Some(ClockScale::Factor(f)), _) => Some(("mock_clock_scale", f.to_string())),
                (Some(ClockScale::Max), _) => None,
                (None, Some(secs)) => Some(("mock_clock_preseed", secs.to_string())),
                (None, None) => None,
            };
            ("read", a.mock_mode, clock)
        }
        Cmd::Get { mock_mode, .. } => ("get", *mock_mode, None),
        Cmd::Set { mock_mode, .. } => ("set", *mock_mode, None),
        _ => return,
    };
    let Err(flag) = session::mock_flags_fit(selection, mock_mode.is_some(), clock.is_some()) else {
        return;
    };
    // The flag refused, as it was given: `mock_flags_fit` names only one.
    let given = match flag {
        MockOnly::MockMode => mock_mode.map(|mode| ("mock_mode", mode.label().to_string())),
        MockOnly::Clock => clock,
    };
    let (id, value) = given.unwrap_or_default();
    let mut cmd = cli::command(l);
    cmd.build();
    let reason = l.help().mock_only(flag).into_owned();
    let refused = match cmd.find_subcommand(subcommand) {
        Some(subcommand) => arg_errors::refused(subcommand, id, &value, reason),
        None => arg_errors::refused(&cmd, id, &value, reason),
    };
    arg_errors::exit(refused, l, &cli::hidden_subcommands())
}

/// Whether `command` opens the meter `--device` or the settings file
/// picks: not one that opens nothing, nor a replay or an import, which name
/// their own.
fn opens_the_pick(command: &Cmd) -> bool {
    match command {
        Cmd::List | Cmd::Completions { .. } | Cmd::Config { .. } | Cmd::Triage(_) => false,
        Cmd::Read(a) => a.replay.is_none() && a.import.is_none(),
        Cmd::Info
        | Cmd::Command { .. }
        | Cmd::Get { .. }
        | Cmd::Set { .. }
        | Cmd::Debug { .. }
        | Cmd::Capture(_) => true,
    }
}

/// Print `message` after the error label and end the run: a command line
/// refused before anything opened, said once, as clap says its own. A
/// command that ran and failed goes through [`report_failure`].
fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("{} {message}", error_label());
    std::process::exit(1);
}

/// `completions`: the script for `shell`, or with none named, the
/// command's own help.
fn print_completions(l: &Localizer, shell: Option<Shell>) {
    match shell {
        Some(shell) => {
            clap_complete::generate(
                shell,
                &mut cli::completion_command(),
                "dmm-cli",
                &mut std::io::stdout(),
            );
        }
        None => {
            // Built, so the usage line names the whole command as the
            // translated layout's does, in English too.
            let mut cmd = help_layout::invoked_as(cli::command(l));
            cmd.build();
            if let Some(completions) = cmd.find_subcommand_mut("completions") {
                let _ = completions.print_long_help();
            }
        }
    }
}

/// `capture`: its instructions exported or its steps listed, without
/// opening a named meter, or the guided run itself.
fn run_capture(
    args: CaptureArgs,
    selection: Selection,
    opts: dmm_lib::OpenOptions<'_>,
) -> Result<(), crate::l10n::Failure> {
    if let Some(path) = &args.export_instructions {
        // Like --list-steps: the run's steps, without opening the meter when it
        // is named.
        device_for_listing(selection, opts)
            .and_then(|device| capture::export_instructions(device, args.plan.as_deref(), path))
    } else if args.list_steps {
        // Device-scoped: the steps come from the selected device's protocol, so
        // what's listed is what `--steps` will match. With nothing selected,
        // that means asking the cable first.
        device_for_listing(selection, opts).map(|device| {
            capture::list_steps(device, args.format);
        })
    } else {
        open_recording_with_help(selection, opts).and_then(|(dmm, recorder, device, detected)| {
            // The capture's own bridge first: `auto` alone could open another
            // cable, or USB before a meter's radio.
            let reopen: capture::Reopen<'_> = Box::new(move |bridge| match bridge {
                dmm_lib::BLUETOOTH => dmm_lib::open_bluetooth_transport(opts),
                cable => dmm_lib::open_transport(&[cable], opts),
            });
            capture::cmd_capture(args, dmm, recorder, device, detected.as_ref(), reopen)
        })
    }
}

/// Report a failed command and end the run: the error, then whatever
/// help answers it. `peer` is the chosen Bluetooth device the run opened.
fn report_failure(
    l: &Localizer,
    e: &l10n::Failure,
    selection: Selection,
    adapter: Option<&str>,
    peer: Option<&str>,
) -> ! {
    // The terminal gets the error below, in the run's language; the log
    // keeps the English for a trace, without printing it twice by default.
    debug!("{e}");
    let extra = extra_help(e, selection, adapter, peer);
    if let Some(headline) = headline(l, e, &extra) {
        eprintln!("{} {headline}", error_label());
    }
    match &extra {
        Extra::NoResponse(device) => print_no_response_help(device),
        Extra::BluetoothAt(address) => {
            print_setup_sections(LinksSearched::BluetoothAt(address));
        }
        Extra::BluetoothOnly { model, activation } => {
            print_setup_sections(LinksSearched::BluetoothOnly {
                model: &open::prose_name(model),
                activation,
            });
        }
        Extra::NotSearched { .. } | Extra::WrongPick | Extra::None => {}
    }
    let hint = closing_hint(l, e, &extra, open::pick(), open::no_bluetooth_flag());
    if let Some(hint) = hint {
        eprintln!("{}", style(hint).yellow());
    }
    std::process::exit(1);
}

/// The error line's text: `None` for a meter gone quiet, whose activation
/// steps say more than the error. A meter with the radio built in that was
/// not looked for goes by the name it was picked by, which the error doesn't
/// carry.
fn headline(l: &Localizer, e: &l10n::Failure, extra: &Extra) -> Option<String> {
    match *extra {
        Extra::NoResponse(_) => None,
        Extra::NotSearched { model, miss } => Some(l.bluetooth_only(model, miss)),
        _ => Some(e.text(l)),
    }
}

/// The hint [`report_failure`] ends on, for the row `pick` names and
/// whether `--no-bluetooth` was given: how to switch the radio's search back
/// on, which is ours to name, or what data that won't read says about the
/// pick ([`open::pick_hint`]).
fn closing_hint(
    l: &Localizer,
    e: &l10n::Failure,
    extra: &Extra,
    pick: Option<(dmm_lib::protocol::registry::Listing, open::PickedBy)>,
    no_bluetooth: bool,
) -> Option<String> {
    match extra {
        Extra::NotSearched {
            miss: dmm_lib::error::BluetoothOnlyMiss::SwitchedOff,
            ..
        } => Some(l.help().cli_bluetooth_off_hint(no_bluetooth).into_owned()),
        Extra::WrongPick => e.lib().and_then(|lib| open::pick_hint(l, lib, pick)),
        _ => None,
    }
}

/// What [`report_failure`] prints besides the error, or in its place.
#[derive(Debug, PartialEq)]
enum Extra {
    /// The meter went quiet: its activation steps, in place of the error.
    NoResponse(&'static SelectableDevice),
    /// The stack could not reach the Bluetooth adapter at this address.
    BluetoothAt(String),
    /// The stack could not search for this meter with the radio built in.
    BluetoothOnly {
        model: &'static str,
        activation: &'static str,
    },
    /// Data that wouldn't read, which a wrong pick explains: which meter to
    /// pick instead, or the line naming the pick ([`open::wrong_pick_hint`]).
    WrongPick,
    /// A meter with the radio built in, not looked for: the name it was
    /// picked by, and why.
    NotSearched {
        model: &'static str,
        miss: dmm_lib::error::BluetoothOnlyMiss,
    },
    None,
}

/// The help `error` gets from a run on `selection`, given `adapter` and the
/// chosen Bluetooth device `peer`.
///
/// The activation steps belong to one meter, so they are only printed once
/// one is settled on: the one named, or the one detection found before the
/// meter went quiet. A failure the open's own help answered never comes
/// here: it arrives as [`open::OpenFailed`].
fn extra_help(
    error: &l10n::Failure,
    selection: Selection,
    adapter: Option<&str>,
    peer: Option<&str>,
) -> Extra {
    // A meter with the radio built in chosen by its address gets its own
    // activation steps, which say more than an address's, as in dmm-gui.
    let peer = peer.filter(|_| !open::picked(selection).is_some_and(|l| l.device.bluetooth_only()));
    let Some(error) = error.lib() else {
        return Extra::None;
    };
    let named = dmm_shared::help::explaining_address(error, adapter, peer);
    match Diagnosis::of(error, named, open::picked(selection)) {
        Diagnosis::NoResponse => opened_device(selection).map_or(Extra::None, Extra::NoResponse),
        Diagnosis::AdapterUnreachable { address } => Extra::BluetoothAt(address),
        Diagnosis::BluetoothOnlyUnreachable { model, activation } => {
            Extra::BluetoothOnly { model, activation }
        }
        Diagnosis::BluetoothNotSearched { model, miss } => Extra::NotSearched { model, miss },
        Diagnosis::OtherMeter(_) | Diagnosis::BadData => Extra::WrongPick,
        _ => Extra::None,
    }
}

/// Whether this run may look for a Bluetooth adapter.
///
/// The saved setting decides, and `--bluetooth` or `--no-bluetooth`
/// overrides it for one run: a flag never changes the file.
fn bluetooth_probing(
    bluetooth: bool,
    no_bluetooth: bool,
    saved: Option<&dmm_shared::SharedSettings>,
) -> bool {
    bluetooth || (!no_bluetooth && saved.is_none_or(|s| s.bluetooth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::*;
    use dmm_shared::session::resolve_device;

    /// Naming no meter, on the command line or in the settings file, means
    /// detection rather than a model nobody chose.
    #[test]
    fn no_flag_and_no_setting_detects_the_meter() {
        let pick = resolve_device(None, None).expect("nothing named");
        assert!(matches!(pick.selection(), Selection::Auto));
        assert!(requires_hardware(selection("auto")));
    }

    /// The commands that open a meter take the pick, and its notes; a
    /// replay or an import names its own meter, and the rest open none.
    #[test]
    fn only_a_command_that_opens_a_meter_takes_the_pick() {
        let opens = |args: &[&str]| {
            let cli = <cli::Cli as clap::Parser>::try_parse_from(["dmm-cli"].iter().chain(args))
                .unwrap_or_else(|e| panic!("{args:?}: {e}"));
            opens_the_pick(&cli.command)
        };
        for args in [
            &["read"][..],
            &["info"],
            &["get"],
            &["set", "hold", "on"],
            &["command", "hold"],
            &["debug"],
            &["capture"],
        ] {
            assert!(opens(args), "{args:?}");
        }
        for args in [
            &["read", "--replay", "bench.replay"][..],
            &["read", "--import", "readings.csv"],
            &["list"],
            &["config", "show"],
            &["completions", "bash"],
            &["triage", "report.yaml"],
        ] {
            assert!(!opens(args), "{args:?}");
        }
    }

    /// A saved or flagged family still pins one, and skips detection.
    #[test]
    fn a_named_family_still_wins() {
        let saved = dmm_shared::SharedSettings {
            device_family: "ut8803".to_string(),
            ..Default::default()
        };
        let pick = resolve_device(None, Some(&saved)).expect("a saved family");
        let Selection::Device(device) = pick.selection() else {
            panic!("a saved family must resolve to that device");
        };
        assert_eq!(device.id, "ut8803");

        let pick = resolve_device(Some("ut61b+"), Some(&saved)).expect("a typed family");
        assert_eq!(selection_id(pick.selection()), "ut61b+");
    }

    /// `--bluetooth` and `--no-bluetooth` are one run's answer; the setting is
    /// every run's. With neither, the radio is searched — the file a v0.7
    /// install left behind has no such field, and that version always
    /// searched.
    #[test]
    fn the_flag_overrides_the_saved_bluetooth_setting() {
        let saved = |bluetooth| dmm_shared::SharedSettings {
            bluetooth,
            ..Default::default()
        };
        assert!(bluetooth_probing(false, false, None));
        assert!(bluetooth_probing(false, false, Some(&saved(true))));
        assert!(!bluetooth_probing(false, true, Some(&saved(true))));
        assert!(!bluetooth_probing(false, false, Some(&saved(false))));
        assert!(!bluetooth_probing(false, true, Some(&saved(false))));
        // --bluetooth wins over a saved "off".
        assert!(bluetooth_probing(true, false, Some(&saved(false))));
        assert!(bluetooth_probing(true, false, None));
    }

    /// A meter with the radio built in that was not looked for is named as
    /// this run calls it, whatever the error names; only the switch decides
    /// whether the CLI's own hint follows ([`report_failure`]). Out of range
    /// is the open's own help, and never reaches here.
    #[test]
    fn a_radio_meter_not_looked_for_is_named_as_picked() {
        use dmm_lib::error::{BluetoothOnlyMiss, Error};
        let ut60bt = selection("ut60bt");
        let Selection::Device(device) = ut60bt else {
            panic!("a named meter");
        };
        let err = |miss| Error::BluetoothOnly {
            model: device.display_name(),
            activation: "",
            miss,
        };
        for miss in [
            BluetoothOnlyMiss::SwitchedOff,
            BluetoothOnlyMiss::NotBuilt,
            BluetoothOnlyMiss::UsbAdapter,
        ] {
            assert_eq!(
                extra_help(&err(miss).into(), ut60bt, None, None),
                Extra::NotSearched {
                    model: open::meter_name(device),
                    miss
                },
                "{miss:?}"
            );
        }
        assert_eq!(
            extra_help(
                &err(BluetoothOnlyMiss::NotInRange).into(),
                ut60bt,
                None,
                None
            ),
            Extra::None
        );
    }

    /// A meter that says it is another model gets what to pass instead,
    /// after the error.
    #[test]
    fn another_meter_gets_what_to_pass() {
        use dmm_lib::error::{Error, WrongMeter};
        let other = Error::WrongMeter {
            reason: WrongMeter::OtherSeries {
                found: "Brymen BM82x",
                opened: "Brymen BM86x",
                id: "bm82x",
            },
            raw: Vec::new(),
        };
        assert_eq!(
            extra_help(&other.into(), selection("bm86x"), None, None),
            Extra::WrongPick
        );
    }

    /// Data that wouldn't read gets the line naming the pick, which a saved
    /// device makes easy to forget.
    #[test]
    fn unreadable_data_names_the_pick() {
        use dmm_lib::error::Error;
        let mismatch = Error::ChecksumMismatch {
            expected: 1,
            actual: 2,
        };
        assert_eq!(
            extra_help(&mismatch.into(), selection("ut61eplus"), None, None),
            Extra::WrongPick
        );
    }

    /// Only a meter that went quiet gets its activation steps, and only once
    /// there is a meter to name: under Auto-detect, before detection found
    /// one, the error stands alone (no test here runs a detection, so none
    /// is on record). A pulled cable and an argument that happens to say
    /// "timeout" keep the plain error.
    #[test]
    fn only_a_quiet_meter_gets_the_activation_help() {
        use dmm_lib::error::Error;
        let ut61eplus = selection("ut61eplus");
        let Selection::Device(device) = ut61eplus else {
            panic!("a named meter");
        };
        assert_eq!(
            extra_help(&Error::Timeout.into(), ut61eplus, None, None),
            Extra::NoResponse(device)
        );
        assert_eq!(
            extra_help(&Error::Timeout.into(), Selection::Auto, None, None),
            Extra::None
        );
        assert_eq!(
            extra_help(&Error::cable_pulled().into(), ut61eplus, None, None),
            Extra::None
        );
        let echoed = l10n::Failure::Text("unknown range: timeout".to_string());
        assert_eq!(extra_help(&echoed, ut61eplus, None, None), Extra::None);
    }

    /// A named adapter the stack could not reach is explained by its link;
    /// any other failure, or an adapter that is not a Bluetooth address, is
    /// left as the bare error.
    #[test]
    fn a_named_adapter_that_would_not_connect_gets_the_bluetooth_steps() {
        use dmm_lib::error::{BluetoothIssue, Error};
        let address = "12:34:56:78:9A:BC";
        let stack = l10n::Failure::from(Error::Bluetooth(BluetoothIssue::Stack(
            "Timed out after 10s".to_string(),
        )));
        let auto = Selection::Auto;
        assert_eq!(
            extra_help(&stack, auto, Some(address), None),
            Extra::BluetoothAt(address.to_string())
        );
        assert_eq!(extra_help(&stack, auto, None, None), Extra::None);
        assert_eq!(
            extra_help(&stack, auto, Some("00C5B27A"), None),
            Extra::None
        );
        assert_eq!(
            extra_help(&Error::LinkLost.into(), auto, Some(address), None),
            Extra::None
        );
    }

    /// A meter gone quiet has its steps in place of the error line; a meter
    /// with the radio built in, not looked for, goes by the name it was
    /// picked by; any other failure is its own text.
    #[test]
    fn the_error_line_is_the_failure_unless_the_help_says_more() {
        use dmm_lib::error::{BluetoothOnlyMiss, Error};
        let l = l10n::english();
        let e = l10n::Failure::from(Error::Timeout);
        let device = dmm_lib::protocol::registry::find_device("ut61eplus").unwrap();
        assert_eq!(headline(l, &e, &Extra::NoResponse(device)), None);
        let miss = BluetoothOnlyMiss::NotInRange;
        let not_searched = Extra::NotSearched {
            model: "Picked Name",
            miss,
        };
        assert_eq!(
            headline(l, &e, &not_searched),
            Some(l.bluetooth_only("Picked Name", miss))
        );
        assert_eq!(headline(l, &e, &Extra::WrongPick), Some(e.text(l)));
        assert_eq!(headline(l, &e, &Extra::None), Some(e.text(l)));
    }

    /// A radio's search switched off ends on how to switch it back on, by
    /// what switched it off; data that won't read ends on what it says about
    /// the pick; nothing else gets a closing hint.
    #[test]
    fn a_failure_ends_on_the_hint_its_help_calls_for() {
        use dmm_lib::error::{BluetoothOnlyMiss, Error};
        let l = l10n::english();
        let timeout = l10n::Failure::from(Error::Timeout);
        let switched_off = |miss| Extra::NotSearched {
            model: "UT60BT",
            miss,
        };
        for flag in [false, true] {
            assert_eq!(
                closing_hint(
                    l,
                    &timeout,
                    &switched_off(BluetoothOnlyMiss::SwitchedOff),
                    None,
                    flag
                ),
                Some(l.help().cli_bluetooth_off_hint(flag).into_owned())
            );
        }
        assert_ne!(
            l.help().cli_bluetooth_off_hint(false),
            l.help().cli_bluetooth_off_hint(true)
        );
        let in_range = switched_off(BluetoothOnlyMiss::NotInRange);
        assert_eq!(closing_hint(l, &timeout, &in_range, None, true), None);

        let mismatch = || Error::ChecksumMismatch {
            expected: 1,
            actual: 2,
        };
        let listing =
            open::meter_listing(dmm_lib::protocol::registry::find_device("ut61eplus").unwrap());
        let pick = Some((listing, open::PickedBy::Settings));
        let bad_data = l10n::Failure::from(mismatch());
        assert_eq!(
            closing_hint(l, &bad_data, &Extra::WrongPick, pick, false),
            open::pick_hint(l, &mismatch(), pick)
        );
        assert!(closing_hint(l, &bad_data, &Extra::WrongPick, pick, false).is_some());
        assert_eq!(closing_hint(l, &bad_data, &Extra::None, pick, false), None);
        let address = Extra::BluetoothAt("12:34:56:78:9A:BC".into());
        assert_eq!(closing_hint(l, &bad_data, &address, pick, false), None);
    }

    /// The Bluetooth device chosen in dmm-gui that would not connect is
    /// explained as an address on `--adapter` is, unless the radio itself is
    /// off or missing, or the meter has the radio built in and its own steps
    /// say more; `--adapter` names the device when both are given.
    #[test]
    fn a_chosen_bluetooth_device_that_would_not_connect_gets_the_bluetooth_steps() {
        use dmm_lib::error::{BluetoothIssue, Error};
        let chosen = "12:34:56:78:9A:BC";
        let typed = "AB:CD:EF:01:23:45";
        let stack = l10n::Failure::from(Error::Bluetooth(BluetoothIssue::Stack(
            "Timed out after 10s".to_string(),
        )));
        let off = l10n::Failure::from(Error::Bluetooth(BluetoothIssue::PoweredOff));
        let auto = Selection::Auto;
        assert_eq!(
            extra_help(&stack, auto, None, Some(chosen)),
            Extra::BluetoothAt(chosen.to_string())
        );
        assert_eq!(
            extra_help(&stack, auto, Some(typed), Some(chosen)),
            Extra::BluetoothAt(typed.to_string())
        );
        assert_eq!(extra_help(&off, auto, None, Some(chosen)), Extra::None);
        // `--adapter` is named even about the radio, as it always was.
        assert_eq!(
            extra_help(&off, auto, Some(typed), Some(chosen)),
            Extra::BluetoothAt(typed.to_string())
        );
        let ut60bt = selection("ut60bt");
        assert!(matches!(
            extra_help(&stack, ut60bt, None, Some(chosen)),
            Extra::BluetoothOnly { .. }
        ));
        assert_eq!(
            extra_help(&stack, ut60bt, Some(typed), Some(chosen)),
            Extra::BluetoothAt(typed.to_string())
        );
    }

    /// A meter with the radio built in that the stack could not reach gets
    /// its own steps; a meter behind an adapter, or none named, keeps the
    /// bare error, as it always has.
    #[test]
    fn an_unreachable_bluetooth_only_meter_gets_its_own_steps() {
        use dmm_lib::error::{BluetoothIssue, Error};
        let stack = l10n::Failure::from(Error::Bluetooth(BluetoothIssue::PoweredOff));
        let ut60bt = selection("ut60bt");
        let Selection::Device(device) = ut60bt else {
            panic!("a named meter");
        };
        assert_eq!(
            extra_help(&stack, ut60bt, None, None),
            Extra::BluetoothOnly {
                model: open::meter_name(device),
                activation: device.activation_instructions,
            }
        );
        assert_eq!(
            extra_help(&stack, selection("ut61eplus"), None, None),
            Extra::None
        );
        assert_eq!(extra_help(&stack, Selection::Auto, None, None), Extra::None);
        assert_eq!(
            extra_help(&Error::LinkLost.into(), selection("ut60bt"), None, None),
            Extra::None
        );
    }
}
