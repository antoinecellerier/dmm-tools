//! The Voltcraft VC-880 and VC-890 families' registry entries; [`DEVICES`]
//! orders them.
//!
//! [`DEVICES`]: crate::protocol::registry::DEVICES

use super::vc880::Vc880Protocol;
use super::vc890::Vc890Protocol;
use super::{VC880_FINGERPRINT, VC890_FINGERPRINT};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice, factory};
use crate::transport::cp2110;

/// The link the Voltcraft meters are found on: each meter's own USB cable, a CP2110
/// where a source names the chip (the cable table in `docs/supported-devices.md`).
const LINKS: &[&str] = &[cp2110::NAME];

const ACTIVATION: &str = "\
1. Connect the USB cable to the meter
2. Turn the meter on
3. Hold REL/PC for about 2 seconds, until the interface symbol shows";

/// The entry a Device ID stands for, by the number before its first `-` or
/// `_`, as the vendor's software tells the three apart (vc880 spec §5).
pub(super) fn entry_for_device_id(id: &str) -> Option<&'static SelectableDevice> {
    let (number, _) = id.trim().split_once(['-', '_'])?;
    match number {
        "0009" => Some(&VC880),
        "0010" => Some(&VC650BT),
        "0021" => Some(&VC890),
        _ => None,
    }
}

pub(crate) static VC880: SelectableDevice = SelectableDevice {
    id: "vc880",
    model: "VC-880",
    brand: Brand::Voltcraft,
    sold_as: &[],
    aliases: &["vc-880"],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Vc880,
    new_protocol: factory::<Vc880Protocol>,
    fingerprint: Some(&VC880_FINGERPRINT),
    manual_url: Some(
        "https://www.conrad.com/p/voltcraft-vc880-handheld-multimeter-digital-calibrated-to-manufacturers-standards-no-certificate-data-logger-cat-iii-124609",
    ),
    links: LINKS,
    detection_verified: &[],
    bluetooth_names: &[],
    usb_ids: &[],
};

pub(crate) static VC650BT: SelectableDevice = SelectableDevice {
    id: "vc650bt",
    model: "VC650BT",
    brand: Brand::Voltcraft,
    sold_as: &[],
    aliases: &["vc-650bt"],
    requires_hardware: true,
    activation_instructions: ACTIVATION, // same protocol as VC-880
    family: DeviceFamily::Vc880,
    new_protocol: || Box::new(Vc880Protocol::for_model("vc650bt")),
    fingerprint: Some(&VC880_FINGERPRINT),
    manual_url: Some(
        "https://www.conrad.com/p/voltcraft-vc650bt-bench-multimeter-digital-cat-ii-600-v-display-counts-40000-124411",
    ),
    links: LINKS,
    detection_verified: &[],
    bluetooth_names: &[],
    usb_ids: &[],
};

pub(crate) static VC890: SelectableDevice = SelectableDevice {
    id: "vc890",
    model: "VC-890",
    brand: Brand::Voltcraft,
    sold_as: &[],
    aliases: &["vc-890"],
    requires_hardware: true,
    activation_instructions: ACTIVATION, // same activation as VC-880
    family: DeviceFamily::Vc890,
    new_protocol: factory::<Vc890Protocol>,
    fingerprint: Some(&VC890_FINGERPRINT),
    manual_url: Some(
        "https://www.conrad.com/p/voltcraft-vc890-oled-hand-multimeter-digital-oled-display-data-logger-cat-iii-1000-v-cat-iv-600-v-display-counts-60000-124600",
    ),
    links: LINKS,
    detection_verified: &[],
    bluetooth_names: &[],
    usb_ids: &[],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_id_names_its_model_by_its_number() {
        let id = |text| entry_for_device_id(text).map(|entry| entry.id);
        assert_eq!(id("0009-000000000000000"), Some("vc880"));
        assert_eq!(id("0010_000000000000000"), Some("vc650bt"));
        assert_eq!(id("0021-000000000000000"), Some("vc890"));
        assert_eq!(id("0011-000000000000000"), None);
        assert_eq!(id("VC880"), None);
    }
}
