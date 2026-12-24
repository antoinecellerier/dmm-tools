//! The registry entry of the Alientek DM40 running opendm40.

use super::{FINGERPRINT, ID, OpenDm40Protocol};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice};
use crate::transport::{spp, usbtmc};

/// Alientek's USB vendor ID, as opendm40's PyVISA examples match it.
pub(crate) const USB_VID: u16 = 0x1209;
/// The DM40's product ID in the opendm40 USB descriptor.
pub(crate) const USB_PID: u16 = 0xD040;
/// The USB identity the USBTMC link matches.
pub(crate) const USB_IDS: &[(u16, u16)] = &[(USB_VID, USB_PID)];

const ACTIVATION: &str = "\
Settings > Other > USB Connect, then plug in the USB cable, or connect over
Bluetooth to the meter's classic serial name (C-0-ATK-DM40-CALI or
C-1-ATK-DM40-CALI). The meter must run opendm40; the stock firmware's
Bluetooth/SPP phone-app link is not supported.";

const MANUAL: &str = "https://github.com/opendm40/opendm40/blob/main/docs/manual/README.md";

pub(crate) static OPENDM40: SelectableDevice = SelectableDevice {
    id: ID,
    model: "DM40 (opendm40)",
    brand: Brand::Alientek,
    sold_as: &[],
    aliases: &["dm40"],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Scpi,
    new_protocol: || Box::new(OpenDm40Protocol::new()),
    fingerprint: Some(&FINGERPRINT),
    manual_url: Some(MANUAL),
    // Its own USBTMC USB device and its classic Bluetooth serial port; it is
    // on no HID cable.
    links: &[usbtmc::NAME, spp::NAME],
    detection_verified: &[usbtmc::NAME, spp::NAME],
    bluetooth_names: &["C-*-ATK-DM40-CALI"],
};
