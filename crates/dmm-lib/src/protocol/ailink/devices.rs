//! The Holdpeak HP-7200-APP/HP-770HC-APP registry entry;
//! [`DEVICES`] orders it.
//!
//! [`DEVICES`]: crate::protocol::registry::DEVICES

use super::{AilinkProtocol, FINGERPRINT, ID};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice};
use crate::transport::Advert;

/// The HP-7200-APP's manual (p.1) names no key or dial position that
/// switches the radio on, nor an automatic power-off. On the HP-770HC-APP, REL▲
/// held for over 2 seconds starts the output Bluetooth carries (its manual
/// §7-12, which calls it RS232); on our HP-770HC-APP-C the LCD's Bluetooth sign
/// then lights.
const ACTIVATION: &str = "\
1. Disconnect the meter from any phone app
2. Turn the meter on; on an HP-770HC-APP, then hold REL▲ for over 2 seconds until the Bluetooth symbol shows";

/// What the meter's advertisement carries (spec §2.1): the FFE0 service,
/// and manufacturer data whose value, once the host has split the company
/// ID off, starts with the device type, 21 (`00 15`), AiLink's clamp-meter
/// type. Seen so on our HP-7200-APP and HP-770HC-APP-C under BlueZ; the
/// vendor app asks for 14 bytes with the company ID, 12 without. Its name, `AiLink_` and four hex
/// digits from its address, names no model, so the entry lists no name.
pub(crate) const ADVERT: Advert = Advert {
    service: 0xFFE0,
    data_prefix: &[0x00, 0x15],
    min_len: 12,
};

/// The two meters send the same frames and name no model (spec §1, §4),
/// so one entry carries their names.
pub(crate) static HP7200APP: SelectableDevice = SelectableDevice {
    id: ID,
    model: "HP-7200-APP/HP-770HC-APP",
    brand: Brand::Holdpeak,
    sold_as: &[],
    aliases: &[
        "hp-7200-app",
        "holdpeak-hp-7200-app",
        "hp770hcapp",
        "hp-770hc-app",
        "holdpeak-hp-770hc-app",
    ],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Ailink,
    new_protocol: || Box::new(AilinkProtocol::new()),
    fingerprint: Some(&FINGERPRINT),
    // No manufacturer-owned copy of any of the manuals was found: the
    // HP-7200-APP's FCC exhibit is on a mirror, the
    // HP-770HC-APP's manual on a marketplace's image host.
    manual_url: None,
    // Bluetooth built in, no cable (HP-7200-APP manual p.1, HP-770HC-APP
    // manual §7-12). Found by its advertisement,
    // not its name ([`ADVERT`]).
    links: &[crate::BLUETOOTH],
    // Our HP-7200-APP and HP-770HC-APP-C, after a restart (2026-12-01).
    detection_verified: &[crate::BLUETOOTH],
    bluetooth_names: &[],
    bluetooth_adverts: &[ADVERT],
};
