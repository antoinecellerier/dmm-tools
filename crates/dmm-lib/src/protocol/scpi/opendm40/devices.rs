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

// Each paragraph names its link: the no-response help, `capture` and the
// not-identified help print the two as one list.
const ACTIVATION: &str = "\
Over Bluetooth, on by default: close the Alientek phone app, as the meter takes one connection at a time
The meter shows up as DM40A, DM40B or DM40C

Over USB: plug in the cable and turn the meter on
Note: the meter must run opendm40; the stock firmware is not supported.";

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
    // Its own USBTMC USB device and the Bluetooth LE radio built into its
    // module; it is on no HID cable.
    links: &[usbtmc::NAME, crate::BLUETOOTH],
    detection_verified: &[usbtmc::NAME, crate::BLUETOOTH],
    bluetooth_names: &["DM40A", "DM40B", "DM40C"],
    usb_ids: USB_IDS,
};
