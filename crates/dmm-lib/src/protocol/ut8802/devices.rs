//! The UT8802 registry entry; [`DEVICES`] orders it among the others.
//!
//! [`DEVICES`]: crate::protocol::registry::DEVICES

use super::{FINGERPRINT, Ut8802Protocol};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice, factory};
use crate::transport::cp2110;

/// The link the UT8802 is found on: the USB socket at its back, a CP2110 per
/// UNI-T's programming manual (the cable table in `docs/supported-devices.md`).
const LINKS: &[&str] = &[cp2110::NAME];

/// The UT8802N and UT8802E manuals show a front USB key and a USB mark on the
/// display ("USB communication on"), and give no procedure: whether the meter
/// sends before the key is pressed is open (the family's `verification.md`).
const ACTIVATION: &str = "\
1. Connect the USB cable to the socket at the back of the meter
2. Turn the meter on
3. If no readings arrive, press USB until the display shows USB";

pub(crate) static UT8802: SelectableDevice = SelectableDevice {
    id: "ut8802",
    model: "UT8802",
    brand: Brand::UniT,
    sold_as: &[],
    aliases: &["ut8802n"],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Ut8802,
    new_protocol: factory::<Ut8802Protocol>,
    fingerprint: Some(&FINGERPRINT),
    manual_url: Some("https://instruments.uni-trend.com/products/digital-multimeters/UT8802E"),
    links: LINKS,
    detection_verified: &[],
    bluetooth_names: &[],
    usb_ids: &[],
};
