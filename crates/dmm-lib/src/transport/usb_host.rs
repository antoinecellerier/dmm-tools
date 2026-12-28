//! The application's side of USB on Android, shared by the HID cables
//! (`hid_android.rs`) and the USBTMC link (`usbtmc.rs`): listing the
//! devices and opening one, which only its Java code can ask of
//! `UsbManager`. nusb lists no devices on Android, and only `UsbManager`
//! opens one for an application; they reach the library through
//! [`set_usb_host`]. Without a host the bus is empty.

use std::os::fd::OwnedFd;
use std::sync::OnceLock;

/// A USB device Android lists.
#[derive(Debug, Clone)]
pub struct UsbCable {
    /// Android's name for the device, which [`UsbHost::open`] takes. It
    /// changes each time the device is plugged in.
    pub name: String,
    pub vid: u16,
    pub pid: u16,
    pub product: Option<String>,
}

/// The application's side of USB on Android: what only its Java code can
/// ask of `UsbManager`.
pub trait UsbHost: Send + Sync {
    /// The devices attached now.
    fn list(&self) -> Vec<UsbCable>;
    /// Open the device of this name, asking the user's permission where it
    /// is needed, and hand over a descriptor this library owns.
    fn open(&self, name: &str) -> Result<OwnedFd, UsbRefusal>;
}

/// Why [`UsbHost::open`] opened nothing.
#[derive(Debug)]
pub enum UsbRefusal {
    /// The user has not allowed the device: the prompt was refused, is
    /// still unanswered, or is the system's own to show.
    NotAllowed,
    /// Anything else, in words for the log.
    Failed(String),
}

static USB_HOST: OnceLock<Box<dyn UsbHost>> = OnceLock::new();

/// Give the library its way to the USB devices. Call it once, before the
/// first open; a second call changes nothing.
pub fn set_usb_host(host: Box<dyn UsbHost>) {
    let _ = USB_HOST.set(host);
}

/// The devices attached, as the application lists them. None without a
/// host, where nothing can be opened either.
pub(crate) fn usb_host_cables() -> Vec<UsbCable> {
    USB_HOST.get().map(|host| host.list()).unwrap_or_default()
}

/// Open the device of this name through the application, or why not.
pub(crate) fn usb_host_open(name: &str) -> Result<OwnedFd, UsbRefusal> {
    match USB_HOST.get() {
        Some(host) => host.open(name),
        None => Err(UsbRefusal::Failed(
            "the USB host is not available".to_string(),
        )),
    }
}
