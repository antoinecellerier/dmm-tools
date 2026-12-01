//! The mock's registry entry; [`DEVICES`] orders it among the others.
//!
//! [`DEVICES`]: crate::protocol::registry::DEVICES

use super::MockProtocol;
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice, factory};

pub(crate) const ACTIVATION: &str = "No setup required \u{2014} this is a simulated device.";

/// Public, unlike the other entries, because the GUI singles the mock out by
/// its id: the scenario picker shows only while this entry is selected.
pub static MOCK: SelectableDevice = SelectableDevice {
    id: "mock",
    model: "Mock UT61E+",
    brand: Brand::Simulated,
    sold_as: &[],
    aliases: &[],
    requires_hardware: false,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Mock,
    new_protocol: factory::<MockProtocol>,
    fingerprint: None,
    manual_url: Some(
        "https://github.com/antoinecellerier/dmm-tools/blob/main/docs/cli-reference.md#mock-modes",
    ),
    links: &[],
    detection_verified: &[],
    bluetooth_names: &[],
    bluetooth_adverts: &[],
};
