//! `list`: the USB cables on the bus, and the Bluetooth adapters and meters
//! in range, with the setup help when nothing turned up.
//!
//! The device lines are the system's own and stay as they are; what is
//! printed around them is in the run's language (`cli/list.ftl`).

use crate::l10n::error_label;
use crate::open::{ADAPTER_SELECTOR, print_setup_sections, unsupported_lines};
use console::style;
use dmm_shared::help::LinksSearched;
use dmm_shared::tr;

/// The links a listing looked at, for the help it prints when it found
/// nothing, with `off_hint` the way to switch the radio's search on when it
/// is off. The open path answers this for itself — this is for `list`, which
/// searches whatever it was told to and never opens anything.
fn links_searched(bluetooth: bool, off_hint: &str) -> LinksSearched<'_> {
    if !bluetooth && dmm_lib::BLUETOOTH_SUPPORTED {
        // Nothing is named, so no meter's own steps can apply.
        LinksSearched::UsbBluetoothOff {
            hint: off_hint,
            own: None,
        }
    } else {
        LinksSearched::from_usb_failure(scans_bluetooth(bluetooth))
    }
}

/// Whether `list` scans the radio: only where probing is on and the build
/// has a radio to scan.
fn scans_bluetooth(bluetooth: bool) -> bool {
    bluetooth && dmm_lib::BLUETOOTH_SUPPORTED
}

/// List what is reachable: the cables on the bus, and the adapters and meters
/// in range when `bluetooth` says the radio may be searched. False when the
/// cables could not be listed and nothing else turned up: the error is
/// printed already, and only the exit status is left to say it.
pub(crate) fn cmd_list(bluetooth: bool) -> bool {
    let l = crate::l10n::get();
    // A HID API that cannot enumerate is no reason to skip the radio: the
    // error goes out now and the scan still runs.
    let (cables, cables_failed) = match dmm_lib::list_devices() {
        Ok(cables) => (cables, false),
        Err(e) => {
            eprintln!("{} {}", error_label(), l.error(&e));
            (Vec::new(), true)
        }
    };
    for (i, dev) in cables.iter().enumerate() {
        println!("{} {dev}", style(format!("[{i}]")).cyan());
    }
    // Probing off, or a build with no radio, the scan is skipped whole — and
    // so is the line announcing it, which would promise a wait that never
    // happens.
    let listing = if scans_bluetooth(bluetooth) {
        // The radio scan takes seconds where the bus listing is instant, so
        // say what the wait is for before it starts.
        eprintln!("{}", style(tr!(l, "list-scanning")).dim());
        match dmm_lib::list_bluetooth_devices() {
            Ok(listing) => listing,
            // A stack that is off or missing is not a device fault: the
            // cables above still stand, so the reason goes out dim and the
            // listing ends normally.
            Err(e) => {
                eprintln!("{}", style(l.error(&e)).dim());
                dmm_lib::BluetoothListing::default()
            }
        }
    } else {
        dmm_lib::BluetoothListing::default()
    };
    // Another look at the bus, needless when a cable is there.
    let instruments = if cables.is_empty() {
        dmm_shared::help::unsupported_instruments()
    } else {
        Vec::new()
    };
    let listed = bluetooth_lines(l, cables.len(), cables_failed, &listing, &instruments);
    for line in &listed.devices {
        println!("{line}");
    }
    for line in &listed.notes {
        eprintln!("{line}");
    }
    if listed.setup_help {
        print_setup_sections(links_searched(
            bluetooth,
            &crate::open::bluetooth_off_hint(l),
        ));
    }
    listed.ok
}

/// What `list` prints after its cables, given how many there were.
#[derive(Debug)]
struct Listed {
    /// The Bluetooth devices, numbered on from the cables, for stdout.
    devices: Vec<String>,
    /// What stderr says under them, a blank line as an empty one.
    notes: Vec<String>,
    /// Whether the setup help follows the notes: nothing was found.
    setup_help: bool,
    /// False when the cables could not be listed and nothing else turned up.
    ok: bool,
}

/// [`Listed`] for `listing`, after `cables` cables, or none when
/// `cables_failed`; the unsupported `instruments` on USB are named when
/// nothing was found. In `l`'s language.
fn bluetooth_lines(
    l: &dmm_shared::l10n::Localizer,
    cables: usize,
    cables_failed: bool,
    listing: &dmm_lib::BluetoothListing,
    instruments: &[String],
) -> Listed {
    let adapters = &listing.devices;
    // Shown only when the scan heard nothing we know: a meter going by a
    // name no entry lists is then among them, and whoever's meter was found
    // has no use for the neighbours' devices.
    let unrecognised = if adapters.iter().all(|d| d.not_heard) {
        unrecognised_lines(l, &listing.unrecognised)
    } else {
        Vec::new()
    };
    // Heard ones first, as the library sorts them; the known ones the scan
    // missed keep the numbering, since `--adapter` takes them too.
    let (heard, not_heard): (Vec<_>, Vec<_>) = adapters.iter().partition(|d| !d.not_heard);
    let mut devices = Vec::new();
    for (i, dev) in heard.iter().enumerate() {
        devices.push(format!(
            "{} {dev}",
            style(format!("[{}]", cables + i)).cyan()
        ));
    }
    let found = cables + heard.len();
    // A paired adapter the scan missed is still a device the user may mean,
    // so it is listed with the rest, before any help.
    for (i, dev) in not_heard.iter().enumerate() {
        devices.push(format!(
            "{} {}",
            style(format!("[{}]", found + i)).cyan(),
            style(tr!(l, "list-not-heard", device = dev.to_string())).dim()
        ));
    }
    let mut notes = Vec::new();
    // The doc-screenshot scenes match both headings whole, in English,
    // before picturing the app with no meter, so keep them in step with the
    // script.
    if found == 0 {
        let heading = if not_heard.is_empty() {
            tr!(l, "list-none-found")
        } else {
            tr!(l, "list-none-heard")
        };
        notes.push(style(heading).yellow().to_string());
        if !instruments.is_empty() {
            notes.push(String::new());
            notes.extend(unsupported_lines(l, instruments));
        }
    }
    if !unrecognised.is_empty() {
        notes.push(String::new());
        notes.extend(unrecognised);
    }
    if found > 0 && found + not_heard.len() > 1 {
        let tip = tr!(l, "list-select-tip", selector = ADAPTER_SELECTOR);
        notes.push(String::new());
        notes.push(style(tip).dim().to_string());
    }
    Listed {
        devices,
        notes,
        setup_help: found == 0,
        ok: found > 0 || !cables_failed,
    }
}

/// What `list` says of the named Bluetooth devices the scan heard that no
/// entry's name takes, one line each: a heading, the devices as
/// `--adapter` takes them, and how to open one and report its name. Nothing
/// when there are none.
fn unrecognised_lines(
    l: &dmm_shared::l10n::Localizer,
    others: &[dmm_lib::DeviceInfo],
) -> Vec<String> {
    if others.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![tr!(l, "list-unrecognised-heading").into_owned()];
    lines.extend(others.iter().map(|other| match &other.product {
        Some(name) => format!("  {} — {name}", other.path),
        None => format!("  {}", other.path),
    }));
    let url = dmm_shared::help::issues_url();
    lines.push(tr!(l, "list-unrecognised-open", url = url).into_owned());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Bluetooth device as a scan reports it.
    fn radio(path: &str, not_heard: bool) -> dmm_lib::DeviceInfo {
        dmm_lib::DeviceInfo {
            path: path.to_string(),
            product: Some("UT61E+".to_string()),
            serial: None,
            transport: dmm_lib::BLUETOOTH,
            not_heard,
        }
    }

    /// What `list` prints after `cables` cables, unstyled.
    fn listed(cables: usize, failed: bool, devices: Vec<dmm_lib::DeviceInfo>) -> Listed {
        listed_with(cables, failed, devices, Vec::new())
    }

    fn listed_with(
        cables: usize,
        failed: bool,
        devices: Vec<dmm_lib::DeviceInfo>,
        unrecognised: Vec<dmm_lib::DeviceInfo>,
    ) -> Listed {
        let listing = dmm_lib::BluetoothListing {
            devices,
            unrecognised,
        };
        let plain = |lines: Vec<String>| {
            lines
                .iter()
                .map(|line| console::strip_ansi_codes(line).into_owned())
                .collect()
        };
        let listed = bluetooth_lines(crate::l10n::english(), cables, failed, &listing, &[]);
        Listed {
            devices: plain(listed.devices),
            notes: plain(listed.notes),
            ..listed
        }
    }

    /// The Bluetooth devices number on from the cables, those heard first,
    /// so `--adapter` takes each by the number shown; with more than one
    /// device the tip says so.
    #[test]
    fn bluetooth_devices_number_on_from_the_cables() {
        let l = crate::l10n::english();
        let listed = listed(
            2,
            false,
            vec![
                radio("AA:00", false),
                radio("BB:00", false),
                radio("CC:00", true),
            ],
        );
        let numbers: Vec<&str> = listed
            .devices
            .iter()
            .map(|line| line.split_once(' ').unwrap().0)
            .collect();
        assert_eq!(numbers, ["[2]", "[3]", "[4]"]);
        assert!(listed.devices[0].contains("AA:00"), "{:?}", listed.devices);
        let not_heard = tr!(
            l,
            "list-not-heard",
            device = radio("CC:00", true).to_string()
        );
        assert_eq!(listed.devices[2], format!("[4] {not_heard}"));
        let tip = tr!(l, "list-select-tip", selector = ADAPTER_SELECTOR);
        assert_eq!(listed.notes, ["", &*tip]);
        assert!(!listed.setup_help);
        assert!(listed.ok);
    }

    /// Two devices are a choice, a cable and a radio as much as two radios.
    #[test]
    fn two_devices_get_the_tip() {
        let l = crate::l10n::english();
        let tip = tr!(l, "list-select-tip", selector = ADAPTER_SELECTOR);
        let heard = listed(1, false, vec![radio("AA:00", false)]);
        assert_eq!(heard.notes, ["", &*tip]);
        let missed = listed(1, false, vec![radio("AA:00", true)]);
        assert_eq!(missed.notes, ["", &*tip]);
    }

    /// One device is no choice: no tip, whether a cable or a radio.
    #[test]
    fn one_device_gets_no_tip() {
        let cable = listed(1, false, Vec::new());
        assert!(
            cable.devices.is_empty() && cable.notes.is_empty(),
            "{cable:?}"
        );
        let radio = listed(0, true, vec![radio("AA:00", false)]);
        assert_eq!(radio.devices.len(), 1);
        assert!(radio.notes.is_empty(), "{radio:?}");
        // A failed bus listing doesn't fail a run that found a device.
        assert!(radio.ok && !radio.setup_help);
    }

    /// Nothing found heads the setup help: "none heard" when a known device
    /// was missed by the scan, which is still listed, else "none found".
    /// The run fails only when the cables could not be listed either.
    #[test]
    fn nothing_found_heads_the_setup_help() {
        let l = crate::l10n::english();
        let none = listed(0, false, Vec::new());
        assert_eq!(none.notes, [tr!(l, "list-none-found")]);
        assert!(none.devices.is_empty());
        assert!(none.setup_help && none.ok);

        let missed = listed(0, true, vec![radio("AA:00", true)]);
        assert_eq!(missed.notes, [tr!(l, "list-none-heard")]);
        assert!(missed.devices[0].starts_with("[0] "), "{missed:?}");
        assert!(missed.setup_help);
        assert!(!missed.ok, "the cables could not be listed and nothing was");
    }

    /// The unsupported instruments on USB are named only when nothing was
    /// found, under the heading and before the setup help; a run that could
    /// not list the cables still fails.
    #[test]
    fn unsupported_instruments_are_named_only_when_nothing_was_found() {
        let l = crate::l10n::english();
        let instruments = ["1234:5678 — Example Instruments DMM-1".to_string()];
        let listed = |devices| {
            let listing = dmm_lib::BluetoothListing {
                devices,
                unrecognised: Vec::new(),
            };
            bluetooth_lines(l, 0, true, &listing, &instruments)
        };
        let alone = listed(Vec::new());
        assert_eq!(alone.notes[1], "");
        assert_eq!(alone.notes[2..], unsupported_lines(l, &instruments));
        assert!(alone.setup_help && !alone.ok);
        let heard = listed(vec![radio("AA:00", false)]);
        assert!(heard.notes.is_empty(), "{heard:?}");
    }

    /// The devices no entry takes are shown only when nothing known was
    /// heard: whoever's meter was found has no use for the neighbours'.
    #[test]
    fn unrecognised_devices_are_shown_only_when_nothing_known_was_heard() {
        let l = crate::l10n::english();
        let other = || vec![radio("EE:00", false)];
        let lines = unrecognised_lines(l, &other());
        let alone = listed_with(0, false, Vec::new(), other());
        let mut expected = vec![tr!(l, "list-none-found").into_owned(), String::new()];
        expected.extend(
            lines
                .iter()
                .map(|line| console::strip_ansi_codes(line).into_owned()),
        );
        assert_eq!(alone.notes, expected);
        let beside = listed_with(0, false, vec![radio("AA:00", false)], other());
        assert!(beside.notes.is_empty(), "{beside:?}");
    }

    /// The devices no entry's name takes are listed by what `--adapter`
    /// takes and their name, between a heading and the way to open one;
    /// with none, nothing is said.
    #[test]
    fn unrecognised_devices_are_listed_with_how_to_open_one() {
        let l = crate::l10n::get();
        let other = |path: &str, name: &str| dmm_lib::DeviceInfo {
            path: path.to_string(),
            product: Some(name.to_string()),
            serial: None,
            transport: dmm_lib::BLUETOOTH,
            not_heard: false,
        };
        let lines = unrecognised_lines(
            l,
            &[
                other("12:34:56:78:9A:BC", "CM2100B"),
                other("AA:BB:CC:DD:EE:FF", "Bench speaker"),
            ],
        );
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[1], "  12:34:56:78:9A:BC — CM2100B");
        assert_eq!(lines[2], "  AA:BB:CC:DD:EE:FF — Bench speaker");
        assert!(lines[3].contains("--device <id>"), "{}", lines[3]);
        assert!(lines[3].contains("--adapter"), "{}", lines[3]);
        assert!(lines[3].contains("/issues"), "{}", lines[3]);
        assert!(unrecognised_lines(l, &[]).is_empty());
    }

    /// With the radio's search switched off, the help that follows an empty
    /// listing says so and how to switch it on, rather than offering its
    /// steps; a build without the radio says nothing of it.
    #[test]
    fn a_listing_that_skipped_the_radio_says_how_to_search_it() {
        let help = crate::l10n::get().help();
        let off = help.sections(&links_searched(false, "switch it on"));
        let links: Vec<&str> = off.iter().map(|s| s.link.as_str()).collect();
        if dmm_lib::BLUETOOTH_SUPPORTED {
            assert_eq!(links, ["USB cable", "Bluetooth"]);
            assert_eq!(off[1].steps, ["switch it on"]);
        } else {
            assert_eq!(links, ["USB cable"]);
        }
        assert_eq!(
            help.sections(&links_searched(true, "unused")).len(),
            if dmm_lib::BLUETOOTH_SUPPORTED { 2 } else { 1 }
        );
    }

    /// A build with no radio neither scans nor announces a scan, whatever
    /// the setting says.
    #[test]
    fn a_build_without_bluetooth_never_scans() {
        assert_eq!(scans_bluetooth(true), dmm_lib::BLUETOOTH_SUPPORTED);
        assert!(!scans_bluetooth(false));
    }
}
