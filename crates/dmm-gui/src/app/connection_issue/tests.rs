use super::*;
use crate::app::connection::ConnectedMeter;
use crate::settings::Settings;
use dmm_lib::error::Error;

/// An app whose settings name `family`.
fn app(family: &str) -> App {
    let mut settings = Settings::default();
    settings.shared.device_family = family.to_string();
    App::from_settings(settings, dmm_lib::Clock::real())
}

/// The notice the app would draw, with `issue` as the failure on record.
fn notice_for(app: &mut App, issue: ConnectionIssue) -> ConnectionNotice {
    app.connection.last_error = Some(issue);
    app.connection_notice()
        .expect("a failure is always a notice")
}

/// Nothing answered, on the USB bus alone or on both links.
fn not_found(bluetooth_searched: bool) -> ConnectionIssue {
    ConnectionIssue::of(Error::NoTransportFound {
        cables: Vec::new(),
        bluetooth_searched,
    })
}

/// A CP2110 cable that nothing on answered the probe.
fn cp2110_silent() -> ConnectionIssue {
    ConnectionIssue::of(Error::DeviceNotIdentified {
        bridge: "CP2110",
        built_in_radio: false,
    })
}

/// A frame whose checksum did not match.
fn checksum_mismatch() -> ConnectionIssue {
    ConnectionIssue::of(Error::ChecksumMismatch {
        expected: 0x01a3,
        actual: 0x0003,
    })
}

const INSTRUMENT: &str = "1234:5678 — Example Instruments DMM-1";

/// The unsupported instruments go above the steps under Auto-detect, and
/// below them with a meter picked, whose cable is the likelier trouble;
/// a Connect that saw none has nothing of them.
#[test]
fn unsupported_instruments_lead_only_under_auto_detect() {
    let found = || not_found(true).with_instruments(vec![INSTRUMENT.to_string()]);
    let l10n = crate::l10n::english();
    for (family, leads) in [(registry::AUTO_DEVICE_ID, true), ("ut61eplus", false)] {
        let mut app = app(family);
        let notice = notice_for(&mut app, found());
        assert_eq!(notice.unsupported.as_ref().unwrap().leads, leads);
        let text = notice.help_text(&l10n);
        assert!(text.contains(INSTRUMENT), "{text}");
        assert_eq!(text.starts_with("Found on USB"), leads, "{text}");
        assert_eq!(text.ends_with("support it."), !leads, "{text}");
        assert!(notice_for(&mut app, not_found(true)).unsupported.is_none());
    }
    // Looked for over Bluetooth alone, the bus has no say.
    let ut60bt = registry::find_device("ut60bt").unwrap();
    let error = Error::BluetoothOnly {
        model: ut60bt.display_name(),
        activation: ut60bt.activation_instructions,
        miss: dmm_lib::error::BluetoothOnlyMiss::NotInRange,
    };
    let issue = ConnectionIssue::of(error).with_instruments(vec![INSTRUMENT.to_string()]);
    assert!(notice_for(&mut app("ut60bt"), issue).unsupported.is_none());
}

/// The link carries the instrument and what runs, encoded whole: text
/// from a device can't add a field to the address, nor mention anyone in
/// the issue, where its line stands indented as code.
#[test]
fn the_report_link_opens_a_filled_in_issue() {
    let hostile = "1234:5678 — A&labels=x#@name";
    let found = Unsupported {
        instruments: vec![hostile.to_string()],
        leads: true,
    };
    let url = found.report_url();
    let (page, query) = url.split_once('?').unwrap();
    assert!(page.ends_with("/issues/new"), "{url}");
    let fields: Vec<(&str, String)> = query
        .split('&')
        .map(|field| {
            let (name, value) = field.split_once('=').unwrap();
            let value = percent_encoding::percent_decode_str(value);
            (name, value.decode_utf8().unwrap().into_owned())
        })
        .collect();
    assert_eq!(fields.len(), 2, "{url}");
    assert_eq!(fields[0].0, "title");
    assert!(fields[0].1.ends_with(hostile), "{url}");
    assert_eq!(fields[1].0, "body");
    let body = &fields[1].1;
    assert!(body.starts_with("Which model is it?"), "{body}");
    assert!(body.contains(&format!("\n\n    {hostile}\n")), "{body}");
    assert!(body.contains(&crate::version_label()), "{body}");
}

/// Under Auto-detect the probe says so while it runs; a picked meter
/// opening has the top bar's Connecting… alone.
#[test]
fn auto_detect_shows_detecting_while_connecting() {
    let mut auto = app(registry::AUTO_DEVICE_ID);
    auto.connection.state = ConnectionState::Connecting;
    auto.connection.detecting = true;
    assert_eq!(
        auto.connection_notice().map(|n| n.kind),
        Some(NoticeKind::Detecting)
    );
    let mut picked = app("ut61eplus");
    picked.connection.state = ConnectionState::Connecting;
    assert!(picked.connection_notice().is_none());

    // A replay names its meter, whatever Settings says: nothing is
    // detected, so it is only connecting.
    let mut replay = app(registry::AUTO_DEVICE_ID);
    replay.source.replay = Some(crate::ReplaySource::fixture());
    replay.connect(&crate::app::styled_context());
    assert_eq!(replay.connection.state, ConnectionState::Connecting);
    assert!(replay.connection_notice().is_none());
    replay.disconnect_and_wait();
}

/// A session with nothing wrong has nothing to say: the reading column
/// draws the reading and stops there.
#[test]
fn a_quiet_session_has_no_notice() {
    let app = app("ut61eplus");
    assert!(app.connection_notice().is_none());
}

/// Every failure splits into a title that names the problem and a body
/// that says what to do about it — the split the big meter needs, which
/// has room for the title only and hands the body to a tooltip.
#[test]
fn each_connection_issue_gets_its_own_notice() {
    let mut app = app("ut61eplus");

    let n = notice_for(&mut app, not_found(false));
    assert_eq!(n.kind, NoticeKind::UsbNotFound);
    assert_eq!(n.title, "No USB cable found");
    assert!(n.body.contains("Connect"), "got {:?}", n.body);

    let n = notice_for(
        &mut app,
        ConnectionIssue::of(Error::AdapterNotFound("ABC123".to_string())),
    );
    assert_eq!(n.kind, NoticeKind::AdapterNotFound);
    assert_eq!(n.title, "Adapter not found");
    assert!(n.body.contains("ABC123"), "{}", n.body);

    let n = notice_for(&mut app, cp2110_silent());
    assert_eq!(n.kind, NoticeKind::NotIdentified);
    assert_eq!(n.title, "No meter answered");
    assert!(
        n.body.contains("Long press the USB/Hz button"),
        "{}",
        n.body
    );

    let n = notice_for(&mut app, ConnectionIssue::of(Error::Timeout));
    assert_eq!(n.kind, NoticeKind::NoResponse);
    assert_eq!(n.title, "No response from meter");
    assert!(
        n.body.contains("enable data transmission"),
        "the selected meter's steps belong in the body, got {:?}",
        n.body
    );
}

/// The title says which links were looked at, and the sections say what
/// to do on each — the cable steps and the radio steps never run into one
/// another.
#[test]
fn the_not_found_notice_is_grouped_by_link() {
    let mut app = app("ut61eplus");

    let n = notice_for(&mut app, not_found(true));
    assert_eq!(n.kind, NoticeKind::NoMeterFound);
    assert_eq!(n.title, "No meter found over USB or Bluetooth");
    let links: Vec<&str> = n.sections.iter().map(|s| s.link.as_str()).collect();
    assert_eq!(links, ["USB cable", "Bluetooth"]);
    // The big meter shows the title alone and hands the rest to a
    // tooltip, so every step has to reach that one string.
    let help = n.help_text(&crate::l10n::english());
    assert!(help.contains("USB cable: check it is plugged in"), "{help}");
    assert!(help.contains("Bluetooth: turn on Bluetooth"), "{help}");
    assert!(help.ends_with("Resolve the issue, then \"Connect\" again."));
}

/// An address nothing answered is about that link alone: no cable steps,
/// and no USB bus listing — nothing on the bus could have answered it.
#[test]
fn a_bluetooth_address_is_answered_on_its_own_link() {
    let mut app = app("ut61eplus");
    let issue = ConnectionIssue::of(Error::AdapterNotFound("12:34:56:78:9A:BC".to_string()));
    if !dmm_lib::is_bluetooth_selector("12:34:56:78:9A:BC") {
        // A build without the radio has no link that value could name.
        return;
    }
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BluetoothNotFound);
    assert_eq!(n.title, "No Bluetooth device found at 12:34:56:78:9A:BC");
    let links: Vec<&str> = n.sections.iter().map(|s| s.link.as_str()).collect();
    assert_eq!(links, ["Bluetooth"]);
    assert!(
        n.help_text(&crate::l10n::english())
            .contains("dmm-cli list"),
        "{}",
        n.help_text(&crate::l10n::english())
    );
    assert_eq!(
        n.body,
        "Restart with --adapter set to the address it prints."
    );
}

/// A named adapter the stack could not reach — paired but asleep — gets
/// the stack's own words as the title and the same Bluetooth steps as an
/// address nothing answered, not a silent-meter notice.
#[test]
fn an_unreachable_named_adapter_gets_the_bluetooth_steps() {
    let stack = || {
        Error::Bluetooth(dmm_lib::error::BluetoothIssue::Stack(
            "Timed out after 10s".to_string(),
        ))
    };
    let issue = ConnectionIssue::from_error(stack(), Some("12:34:56:78:9A:BC"), None);
    if !dmm_lib::is_bluetooth_selector("12:34:56:78:9A:BC") {
        // A build without the radio has no address to explain it by.
        assert_eq!(issue.diagnosis(), Some(&Diagnosis::Other));
        return;
    }
    let mut app = app("ut61eplus");
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BluetoothUnreachable);
    assert_eq!(n.title, "Bluetooth: Timed out after 10s");
    assert_eq!(
        n.sections,
        crate::l10n::english()
            .help()
            .sections(&LinksSearched::BluetoothAt("12:34:56:78:9A:BC"))
    );
    assert_eq!(n.body, "Resolve the issue, then \"Connect\" again.");

    // Without an address, or with a USB one, it stays the bare error.
    for adapter in [None, Some("00C5B27A")] {
        let issue = ConnectionIssue::from_error(stack(), adapter, None);
        assert_eq!(issue.diagnosis(), Some(&Diagnosis::Other), "{adapter:?}");
    }
}

/// The help names the meter asked for, not the maker's entry it opens as.
#[test]
fn a_bluetooth_only_notice_names_the_picked_meter() {
    use dmm_lib::error::BluetoothOnlyMiss;
    let cms061 = registry::find_device("cms061").expect("registry entry");
    let pick = registry::resolve_listing("ut217a").expect("a sold-as row");
    let issue = ConnectionIssue::from_error(
        Error::BluetoothOnly {
            model: cms061.display_name(),
            activation: cms061.activation_instructions,
            miss: BluetoothOnlyMiss::NotInRange,
        },
        None,
        Some(pick),
    );
    let n = notice_for(&mut app("ut217a"), issue);
    assert_eq!(n.title, "No UNI-T UT217A found over Bluetooth");

    // Not looked for, the same: the error's sentence names the pick.
    let issue = ConnectionIssue::from_error(
        Error::BluetoothOnly {
            model: cms061.display_name(),
            activation: cms061.activation_instructions,
            miss: BluetoothOnlyMiss::SwitchedOff,
        },
        None,
        Some(pick),
    );
    let n = notice_for(&mut app("ut217a"), issue);
    assert_eq!(n.kind, NoticeKind::BluetoothNotSearched);
    assert!(
        n.body
            .starts_with("UNI-T UT217A connects over Bluetooth only"),
        "{}",
        n.body
    );
}

/// A meter with the radio built in is answered on the radio alone, with
/// its own steps, whichever way the open failed — never with the cable
/// help. A meter behind an adapter keeps the bare stack error.
#[test]
fn a_bluetooth_only_meter_gets_its_own_notice() {
    use dmm_lib::error::BluetoothOnlyMiss;
    let ut60bt = registry::find_device("ut60bt").expect("registry entry");
    let own_steps = LinksSearched::BluetoothOnly {
        model: ut60bt.display_name(),
        activation: ut60bt.activation_instructions,
    };
    let missed = |miss| Error::BluetoothOnly {
        model: ut60bt.display_name(),
        activation: ut60bt.activation_instructions,
        miss,
    };
    let mut app = app("ut60bt");

    let issue = ConnectionIssue::of(missed(BluetoothOnlyMiss::NotInRange));
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BluetoothOnlyNotFound);
    assert_eq!(n.title, "No UNI-T UT60BT found over Bluetooth");
    assert_eq!(
        n.sections,
        crate::l10n::english().help().sections(&own_steps)
    );
    assert!(
        n.help_text(&crate::l10n::english())
            .contains("Long press SEL"),
        "{}",
        n.help_text(&crate::l10n::english())
    );
    // The support-level line is for a meter short of verified.
    assert!(n.feedback_link.is_none());
    let ut202bt = registry::find_device("ut202bt").expect("registry entry");
    let issue = ConnectionIssue::of(Error::BluetoothOnly {
        model: ut202bt.display_name(),
        activation: ut202bt.activation_instructions,
        miss: BluetoothOnlyMiss::NotInRange,
    });
    assert!(
        notice_for(&mut self::app("ut202bt"), issue)
            .feedback_link
            .is_some()
    );

    let stack = || Error::Bluetooth(dmm_lib::error::BluetoothIssue::PoweredOff);
    let n = notice_for(
        &mut app,
        ConnectionIssue::from_error(stack(), None, Some(ut60bt.listing())),
    );
    assert_eq!(n.kind, NoticeKind::BluetoothUnreachable);
    assert_eq!(n.title, "Bluetooth: turned off");
    assert_eq!(
        n.sections,
        crate::l10n::english().help().sections(&own_steps)
    );

    let issue = ConnectionIssue::of(missed(BluetoothOnlyMiss::SwitchedOff));
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BluetoothNotSearched);
    assert_eq!(n.title, "Bluetooth not searched");
    assert_eq!(
        n.body,
        "UNI-T UT60BT connects over Bluetooth only, and Bluetooth is switched off. \
         Tick \"Look for Bluetooth devices\" in Settings (\u{2699})."
    );
    assert!(n.sections.is_empty());

    let ut61eplus = registry::find_device("ut61eplus").expect("registry entry");
    let issue = ConnectionIssue::from_error(stack(), None, Some(ut61eplus.listing()));
    assert_eq!(issue.diagnosis(), Some(&Diagnosis::Other));
}

/// A meter with the radio built in and a link besides it — the DM40 has
/// USB too — is answered on both links with its own steps in the
/// Bluetooth section, where an unnamed meter gets the catalog.
#[test]
fn a_two_link_meter_gets_its_own_steps_when_not_found() {
    let mut app = app("opendm40");
    let n = notice_for(&mut app, not_found(true));
    assert_eq!(n.kind, NoticeKind::NoMeterFound);
    let device = registry::find_device("opendm40").expect("registry entry");
    let links = LinksSearched::UsbAndBluetooth {
        own: Some(device.activation_instructions),
    };
    let english = crate::l10n::english();
    assert_eq!(n.title, english.help().not_found_title(&links));
    assert_eq!(n.sections, english.help().sections(&links));
    assert!(
        n.help_text(&english).contains("Alientek phone app"),
        "{}",
        n.help_text(&english)
    );
}

/// A failure on record is worded on every frame, so a language switch
/// reaches the notice's body and the reconnect hover, not only the parts
/// around them.
#[test]
fn a_notice_follows_a_language_switch() {
    let options = dmm_shared::l10n::Options {
        pseudo: true,
        ..Default::default()
    };
    let pseudo = std::sync::Arc::new(Localizer::new(
        &dmm_shared::l10n::EN_US,
        &crate::l10n::resources(),
        &options,
    ));
    let mut app = app("ut61eplus");
    for issue in [cp2110_silent, || {
        ConnectionIssue::of(Error::AdapterNotFound("ABC123".to_string()))
    }] {
        app.l10n = crate::l10n::english();
        let english = notice_for(&mut app, issue()).body;
        assert!(!english.starts_with('['), "{english}");
        app.l10n = pseudo.clone();
        let body = app.connection_notice().expect("still on record").body;
        assert!(body.starts_with('['), "{body}");
    }

    app.l10n = crate::l10n::english();
    app.connection.reconnect_last_error = Some(Error::LinkLost);
    let english = app.reconnecting_hover();
    app.l10n = pseudo;
    let hover = app.reconnecting_hover();
    assert_ne!(hover, english);
    // The error itself is worded again too, not only the sentence around it.
    let quoted = crate::l10n::english().error(&Error::LinkLost);
    assert!(!hover.contains(&quoted), "{hover}");
}

/// A meter that says which it is gets the way out under its words:
/// pick that one.
#[test]
fn another_meter_names_the_one_to_pick() {
    let mut app = app("b35t+");
    app.connection.state = ConnectionState::Disconnected;
    let issue = ConnectionIssue::of(Error::WrongMeter {
        reason: dmm_lib::error::WrongMeter::OtherFrame {
            code: 87,
            model: "Voltcraft VC871",
            frame: 15,
            opened: "OWON B35T+",
            id: "vc871",
        },
        raw: Vec::new(),
    });
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BadData);
    assert_eq!(n.title, "Meter sent data that could not be read");
    assert!(
        n.body.contains(
            "not the OWON B35T+ it was opened as\n\nPick Voltcraft VC871 or Auto-detect in \
             Settings (\u{2699})."
        ),
        "{}",
        n.body
    );
    assert!(
        n.body
            .ends_with("Resolve the issue, then \"Connect\" again.")
    );
    // The meter named the way out: no second line about the pick.
    assert!(!n.body.contains("selected in Settings"), "{}", n.body);
}

/// A meter picked in Settings, which a detected connect may have saved,
/// is named under a "not found" notice and under data that wouldn't read
/// before any reading, with the way out; under Auto-detect, or once
/// readings came in, there is no pick to blame.
#[test]
fn a_failure_a_wrong_pick_explains_names_the_pick() {
    let selected = "UNI-T UT61E+ is selected in Settings (\u{2699}).";
    let mut picked = app("ut61eplus");
    let n = notice_for(&mut picked, not_found(false));
    assert!(n.body.starts_with(selected), "{}", n.body);
    assert!(
        n.body
            .ends_with("Resolve the issue, then \"Connect\" again.")
    );
    picked.connection.state = ConnectionState::Connected;
    let n = notice_for(&mut picked, checksum_mismatch());
    assert!(n.body.contains(selected), "{}", n.body);
    picked.connection.has_read = true;
    let n = notice_for(&mut picked, checksum_mismatch());
    assert!(!n.body.contains("selected"), "{}", n.body);

    let mut auto = app(registry::AUTO_DEVICE_ID);
    let n = notice_for(&mut auto, not_found(false));
    assert_eq!(n.body, "Resolve the issue, then \"Connect\" again.");

    // The title names a radio meter already: only the way out follows.
    let ut60bt = registry::find_device("ut60bt").expect("registry entry");
    let n = notice_for(
        &mut app("ut60bt"),
        ConnectionIssue::of(Error::BluetoothOnly {
            model: ut60bt.display_name(),
            activation: ut60bt.activation_instructions,
            miss: dmm_lib::error::BluetoothOnlyMiss::NotInRange,
        }),
    );
    assert!(
        n.body
            .starts_with("If your meter is another, pick it in Settings (\u{2699})"),
        "{}",
        n.body
    );
}

/// With searching the radio off, a meter that could be behind a
/// Bluetooth adapter gets the switch under the cable help.
#[test]
fn a_switched_off_search_names_the_settings_checkbox() {
    let mut app = app("ut61eplus");
    app.settings.shared.bluetooth = false;
    let n = notice_for(&mut app, not_found(false));
    assert_eq!(n.kind, NoticeKind::UsbNotFound);
    let links: Vec<&str> = n.sections.iter().map(|s| s.link.as_str()).collect();
    if !dmm_lib::BLUETOOTH_SUPPORTED {
        assert_eq!(links, ["USB cable"]);
        return;
    }
    assert_eq!(links, ["USB cable", "Bluetooth"]);
    assert_eq!(
        n.sections[1].steps,
        ["Tick \"Look for Bluetooth devices\" in Settings (\u{2699})."]
    );
    // Searching on, the cable help stands alone as before.
    app.settings.shared.bluetooth = true;
    let n = notice_for(&mut app, not_found(false));
    assert_eq!(n.sections.len(), 1);
}

/// The big meter sizes its reading around the waiting notice, so the notice's
/// animated dots must not change its width: the reading would otherwise
/// change size at every timeout.
#[test]
fn the_waiting_title_keeps_one_width() {
    let mut app = app("ut61eplus");
    let titles: Vec<String> = (1..=9)
        .map(|timeouts| {
            app.connection.waiting_timeouts = timeouts;
            let n = app.connection_notice().expect("waiting is a notice");
            assert_eq!(n.kind, NoticeKind::Waiting);
            n.title
        })
        .collect();
    let widths: Vec<usize> = titles.iter().map(|t| t.chars().count()).collect();
    assert!(
        widths.windows(2).all(|w| w[0] == w[1]),
        "the title changes width as the dots cycle: {titles:?}"
    );
    // The dots are still animating — a fixed width must not have been
    // bought by dropping them.
    assert!(
        titles
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            >= 4,
        "the dots stopped cycling: {titles:?}"
    );
}

/// The adapter case used to be recovered at the render site with
/// `error.contains("adapter not found")`, and "no adapter on the bus"
/// travelled as the sentinel string "__device_not_found__".
#[test]
fn adapter_error_is_classified_with_its_selector() {
    let mut app = app("ut61eplus");
    let n = notice_for(
        &mut app,
        ConnectionIssue::of(Error::AdapterNotFound("ABC123".to_string())),
    );
    assert_eq!(n.kind, NoticeKind::AdapterNotFound);
    assert!(n.body.contains("ABC123"), "got {}", n.body);
    // A USB device that is no cable gets the same help, quoting why.
    let n = notice_for(
        &mut app,
        ConnectionIssue::of(Error::NotAnAdapter("/dev/hidraw3".to_string())),
    );
    assert_eq!(n.kind, NoticeKind::AdapterNotFound);
    assert!(
        n.body
            .contains("'/dev/hidraw3 (device exists but is not a supported USB adapter)'"),
        "got {}",
        n.body
    );
}

/// Only a real list of what the bus held is worth the hint to restart
/// with another selector; "nothing connected" and "couldn't look" are
/// complete on their own.
#[test]
fn only_a_listed_bus_gets_the_restart_hint() {
    let l10n = crate::l10n::english();
    let restart = tr!(l10n, "connection-adapter-restart").into_owned();
    let listed = ConnectedAdapters::Listed(vec!["  [0] a cable".to_string()]);
    let help = adapter_not_found_help(&l10n, "ABC123", &listed);
    assert!(help.contains("[0] a cable"), "{help}");
    assert!(help.contains(&restart), "{help}");
    for adapters in [ConnectedAdapters::None, ConnectedAdapters::Unavailable] {
        let help = adapter_not_found_help(&l10n, "ABC123", &adapters);
        assert!(!help.contains(&restart), "{adapters:?}: {help}");
    }
}

/// `DeviceNotIdentified` is an `ErrorKind::Timeout`, which would land it
/// in `Other` and print the "no response from meter" block naming a
/// device nobody selected. It is matched by variant for that reason.
#[test]
fn nothing_answering_the_probe_is_its_own_case() {
    let issue = ConnectionIssue::of(Error::DeviceNotIdentified {
        bridge: "CP2110",
        built_in_radio: false,
    });
    let n = notice_for(&mut app("ut61eplus"), issue);
    assert_eq!(n.kind, NoticeKind::NotIdentified);
    let help = n.body;
    assert!(help.contains("UT61E+"), "got {help}");
    assert!(help.contains("Long press the USB/Hz button"), "got {help}");
    // gui.md: user-facing text names the cable, never the bridge chip.
    assert!(help.contains("USB cable is connected"), "got {help}");
    for chip in ["CP2110", "CH9329", "CH9325"] {
        assert!(!help.contains(chip), "{chip} leaked into: {help}");
    }
}

/// Nothing answering on Brymen's cable: its help names the Brymen
/// meters and their steps, and the cable as a USB cable. "BU-86X" is
/// the cable's own name, which its steps use.
#[test]
fn nothing_answering_on_the_bu86x_offers_the_brymen_meters() {
    let issue = ConnectionIssue::of(Error::DeviceNotIdentified {
        bridge: "BU-86X",
        built_in_radio: false,
    });
    let n = notice_for(&mut app("ut61eplus"), issue);
    assert_eq!(n.kind, NoticeKind::NotIdentified);
    let help = n.body;
    for model in ["BM869s", "BM829s", "BM525s"] {
        assert!(help.contains(model), "{model}: got {help}");
    }
    assert!(help.contains("USB cable"), "got {help}");
    // The three series share their steps, printed once.
    assert_eq!(
        help.matches("optical PC-Comm port").count(),
        1,
        "got {help}"
    );
    assert!(!help.contains("UT61E+"), "got {help}");
}

/// The same probe over the radio: the user switched an adapter on, so the
/// help must not send them looking at a cable.
#[test]
fn the_silent_link_is_named_as_the_user_sees_it() {
    let help = not_identified_help(&crate::l10n::english(), dmm_lib::BLUETOOTH, false);
    assert!(
        help.starts_with("The Bluetooth adapter is connected"),
        "got {help}"
    );
    // The meters UNI-T lists on the adapter, with their steps. The steps
    // themselves are the meter's own and name its USB socket, which is
    // where the adapter plugs in.
    assert!(help.contains("UT61E+"), "got {help}");
    // A meter with the radio built in answered the open: no adapter.
    let help = not_identified_help(&crate::l10n::english(), dmm_lib::BLUETOOTH, true);
    assert!(
        help.starts_with("The Bluetooth link is connected but no meter identified itself."),
        "got {help}"
    );
}

/// A quiet meter over the radio: an adapter for a meter behind one, the
/// link for a meter with the radio built in.
#[test]
fn a_quiet_meter_names_its_bluetooth_link() {
    for (id, link) in [("ut61eplus", "adapter"), ("ut60bt", "link")] {
        let mut app = app(id);
        app.connection.meter = Some(ConnectedMeter {
            link: Some(dmm_lib::transport::Link::Bluetooth),
            ..ConnectedMeter::test_fixture(None)
        });
        let n = notice_for(&mut app, ConnectionIssue::of(Error::Timeout));
        assert_eq!(n.kind, NoticeKind::NoResponse);
        assert!(
            n.body
                .starts_with(&format!("The Bluetooth {link} is connected but the meter")),
            "{id}: {:?}",
            n.body
        );
    }
}

/// Six UT61+ models share one four-step instruction. Listing each meter
/// separately would repeat those steps six times in a panel the reading
/// column has to fit.
#[test]
fn meters_sharing_activation_steps_are_listed_together() {
    let help = not_identified_help(&crate::l10n::english(), "CP2110", false);
    assert!(
        help.contains("UNI-T UT61E+, UT61B+, UT61D+, UT161B, UT161D, UT161E"),
        "got {help}"
    );
    assert_eq!(
        help.matches("Long press the USB/Hz button").count(),
        1,
        "the shared steps appear once: {help}"
    );
    // The mock is not on any bridge, so it is never offered as a cure for
    // a silent cable.
    assert!(!help.contains("Mock"), "got {help}");
    assert!(
        help.trim_end()
            .ends_with("Pick its model in Settings (\u{2699}) and please report it."),
        "the help must end with the way out: {help}"
    );
}

/// The help used to be selected on the thread side, before the error
/// crossed the channel; it now falls out of the error, which carries the
/// links the open path searched.
#[test]
fn a_missing_adapter_is_the_device_not_found_case() {
    for bluetooth_searched in [false, true] {
        assert_eq!(
            not_found(bluetooth_searched).diagnosis(),
            Some(&Diagnosis::NotFound { bluetooth_searched })
        );
    }
}

/// A Bluetooth address takes the link's own case, not the bus listing:
/// `connected_adapters()` would walk every HID device for an answer that
/// could not contain the address anyway.
#[test]
fn an_unanswered_address_is_classified_as_a_bluetooth_failure() {
    let issue = ConnectionIssue::of(Error::AdapterNotFound("12:34:56:78:9A:BC".to_string()));
    let ConnectionIssue::Lib {
        diagnosis,
        adapters,
        ..
    } = issue
    else {
        panic!("a library failure");
    };
    if dmm_lib::is_bluetooth_selector("12:34:56:78:9A:BC") {
        assert_eq!(
            diagnosis,
            Diagnosis::NothingAtAddress {
                address: "12:34:56:78:9A:BC".to_string()
            }
        );
        assert!(adapters.is_none(), "the bus was walked for an address");
    } else {
        // A build without the radio has no link that value could name.
        assert_eq!(diagnosis, Diagnosis::AdapterNotFound);
    }
}

/// A timeout is the quiet meter, whatever reported it.
#[test]
fn a_timeout_is_no_response() {
    let issue = ConnectionIssue::of(Error::Timeout);
    assert_eq!(issue.diagnosis(), Some(&Diagnosis::NoResponse));
}

/// Any other failure shows its own words under a fixed title, never the
/// quiet meter's steps: a cable that cannot carry the meter, or a radio
/// switched off, has nothing to do with data transmission.
#[test]
fn other_errors_show_their_message() {
    let mut app = app("ut61eplus");
    let ut61eplus = registry::find_device("ut61eplus").expect("registry entry");
    for err in [
        Error::WrongCable {
            cable: "BU-86X",
            model: "UNI-T UT61E+",
        },
        Error::Bluetooth(dmm_lib::error::BluetoothIssue::PoweredOff),
    ] {
        let text = crate::l10n::english().error(&err);
        let issue = ConnectionIssue::from_error(err, None, Some(ut61eplus.listing()));
        assert_eq!(issue.diagnosis(), Some(&Diagnosis::Other));
        let n = notice_for(&mut app, issue);
        assert_eq!(n.kind, NoticeKind::Failed);
        assert_eq!(n.title, "Connection failed");
        assert_eq!(
            n.body,
            format!("{text}\n\nResolve the issue, then \"Connect\" again.")
        );
        assert!(!n.body.contains("enable data transmission"), "{}", n.body);
    }
}

/// Data the meter sent that could not be read is said as such: the meter
/// is answering, so there is nothing to switch on, and under a live
/// reading nothing to reconnect.
#[test]
fn unreadable_data_is_not_a_quiet_meter() {
    let mut app = app("ut61eplus");
    let issue = checksum_mismatch();
    assert_eq!(issue.diagnosis(), Some(&Diagnosis::BadData));
    app.connection.state = ConnectionState::Connected;
    app.connection.has_read = true;
    let n = notice_for(&mut app, issue);
    assert_eq!(n.kind, NoticeKind::BadData);
    assert_eq!(n.title, "Meter sent data that could not be read");
    assert_eq!(n.body, "checksum mismatch: expected 0x01a3, got 0x0003");
    assert!(n.sections.is_empty());
}

/// Unreadable data that ended the open leaves no session running, so
/// the notice names the way back in, as every other failure does.
#[test]
fn unreadable_data_at_the_open_says_to_click_connect() {
    let mut app = app("ut61eplus");
    app.connection.state = ConnectionState::Disconnected;
    let n = notice_for(&mut app, checksum_mismatch());
    assert_eq!(n.kind, NoticeKind::BadData);
    assert_eq!(
        n.body,
        "checksum mismatch: expected 0x01a3, got 0x0003\n\nUNI-T UT61E+ is selected in Settings \
         (\u{2699}). If your meter is another, pick it there, or pick Auto-detect.\n\nResolve \
         the issue, then \"Connect\" again."
    );
}

/// The text can carry bytes from the meter or a file: a control
/// character is shown as its escape, not acted on.
#[test]
fn a_control_character_in_the_text_is_escaped() {
    let mut app = app("ut61eplus");
    app.connection.state = ConnectionState::Connected;
    app.connection.has_read = true;
    let n = notice_for(
        &mut app,
        ConnectionIssue::of(Error::InvalidResponse {
            message: "\u{1b}[2J".to_string(),
            raw: Vec::new(),
        }),
    );
    assert_eq!(n.body, "invalid response: \\u{1b}[2J");
}

/// A message that merely mentions the phrase must not be mistaken for
/// the adapter case — the old `contains` probe would have matched it,
/// and the prefix probe that replaced it would have matched the same
/// text arriving with an "adapter not found: " prefix from elsewhere.
#[test]
fn a_mention_of_the_phrase_is_not_the_adapter_case() {
    let issue = ConnectionIssue::of(Error::Replay(
        "meter reports adapter not found somewhere".to_string(),
    ));
    assert_eq!(issue.diagnosis(), Some(&Diagnosis::Other));
}

/// Minimal mode has no top bar to say that the link went down, so a line
/// under the reading does: the reading would pass for live. Elsewhere the
/// bar is enough.
#[test]
fn minimal_mode_says_it_is_reconnecting() {
    use crate::app::BigMeterMode;
    use crate::app::test_support::{AppRun, connected_to};

    for (mode, times) in [(BigMeterMode::Minimal, 1), (BigMeterMode::Full, 2)] {
        let mut app = connected_to("ut61eplus");
        app.big_meter_mode = mode;
        let size = eframe::egui::vec2(900.0, 500.0);
        let mut run = AppRun::new(app, size, |app, ui| {
            let ctx = ui.ctx().clone();
            app.show_window(ui, &ctx);
        });
        run.settle();
        assert!(!run.says("Reconnecting"), "{mode:?}");

        run.app.connection.state = ConnectionState::Reconnecting;
        run.settle();
        let drawn = crate::app::test_support::drawn_texts(&run.out);
        let said = drawn
            .iter()
            .filter(|t| t.galley.text().contains("Reconnecting"));
        assert_eq!(said.count(), times, "{mode:?}");
    }
}
