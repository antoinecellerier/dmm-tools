//! The UT8803 registry entry; [`DEVICES`] orders it among the others.
//!
//! [`DEVICES`]: crate::protocol::registry::DEVICES

use super::{FINGERPRINT, Ut8803Protocol};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice, factory};
use crate::transport::cp2110;

/// The link the UT8803 is found on: its own USB cable, a CP2110 per UNI-T's
/// programming manual (the cable table in `docs/supported-devices.md`).
const LINKS: &[&str] = &[cp2110::NAME];

pub(crate) const ACTIVATION: &str = "\
1. Connect the USB cable to the meter
2. Turn the meter on
3. If no readings arrive, press REL/USB until the display shows USB";

pub(crate) static UT8803: SelectableDevice = SelectableDevice {
    id: "ut8803",
    model: "UT8803",
    brand: Brand::UniT,
    sold_as: &[],
    aliases: &["ut8803e", "ut8803n"],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Ut8803,
    new_protocol: factory::<Ut8803Protocol>,
    fingerprint: Some(&FINGERPRINT),
    manual_url: Some("https://instruments.uni-trend.com/products/digital-multimeters/UT8803E"),
    links: LINKS,
    detection_verified: &[],
    bluetooth_names: &[],
    usb_ids: &[],
};
