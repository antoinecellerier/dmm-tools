//! The registry entry of the Alientek DM40 running opendm40.

use super::{FINGERPRINT, ID, OpenDm40Protocol};
use crate::protocol::DeviceFamily;
use crate::protocol::registry::{Brand, SelectableDevice};
use crate::transport::usbtmc;

/// The pid.codes USB vendor ID, under which opendm40 has its product ID.
pub(crate) const USB_VID: u16 = 0x1209;
/// The DM40's product ID in the opendm40 USB descriptor.
pub(crate) const USB_PID: u16 = 0xD040;
/// The USB identity the USBTMC link matches.
pub(crate) const USB_IDS: &[(u16, u16)] = &[(USB_VID, USB_PID)];

const ACTIVATION: &str = "\
Settings > Other > USB Connect, then plug in the USB cable.
The meter must run opendm40; the stock firmware's Bluetooth/SPP phone-app link is not supported.";

const MANUAL: &str = "https://github.com/opendm40/opendm40/blob/main/docs/manual/README.md";

pub(crate) static OPENDM40: SelectableDevice = SelectableDevice {
    id: ID,
    model: "DM40 (opendm40)",
    brand: Brand::Alientek,
    sold_as: &[],
    aliases: &[],
    requires_hardware: true,
    activation_instructions: ACTIVATION,
    family: DeviceFamily::Scpi,
    new_protocol: || Box::new(OpenDm40Protocol::new()),
    fingerprint: Some(&FINGERPRINT),
    manual_url: Some(MANUAL),
    // The meter is its own USBTMC USB device; it is on no HID cable.
    links: &[usbtmc::NAME],
    detection_verified: &[usbtmc::NAME],
    bluetooth_names: &[],
    usb_ids: USB_IDS,
};
