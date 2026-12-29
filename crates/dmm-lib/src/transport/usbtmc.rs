//! USBTMC over USB, for meters that expose a SCPI link on a USBTMC (USB488)
//! interface of their own.
//!
//! Only the USBTMC interface is opened and claimed; other interfaces on the
//! same configuration are left alone. A USB host bypasses the kernel's
//! `usbtmc` driver on Linux through nusb's `detach_and_claim_interface`;
//! on Windows the interface has to be bound to WinUSB.
//!
//! Every USBTMC message has a 12-byte header and is padded to a multiple of
//! four. A host command is a `DEV_DEP_MSG_OUT` bulk-OUT transfer; a reply is
//! the device's `DEV_DEP_MSG_IN` bulk-IN transfer, which the host asks for
//! with `REQUEST_DEV_DEP_MSG_IN`. `read_timeout` hands the caller the reply
//! payload without the TMC framing, as the SCPI text the meter sent.

#[cfg(target_os = "android")]
use super::usb_host;
use crate::error::{Error, Result};
use crate::transport::{Link, Transport};
use log::{debug, info, trace, warn};
use nusb::MaybeFuture;
use nusb::descriptors::TransferType;
use nusb::transfer::{
    Buffer, Bulk, ControlIn, ControlType, Direction, In, Out, Recipient, TransferError,
};
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The link's name in the registry, `dmm-cli list` and detection.
pub(crate) const NAME: &str = "USBTMC";

/// USBTMC interface class, subclass and protocol (USB488).
const CLASS: u8 = 0xFE;
const SUBCLASS: u8 = 0x03;
const PROTOCOL: u8 = 0x01;

// USBTMC message types (USBTMC 4.2).
const DEV_DEP_MSG_OUT: u8 = 1;
const REQUEST_DEV_DEP_MSG_IN: u8 = 2;
const DEV_DEP_MSG_IN: u8 = 2;

// USBTMC class requests.
const INITIATE_ABORT_BULK_OUT: u8 = 1;
const CHECK_ABORT_BULK_OUT_STATUS: u8 = 2;
const INITIATE_ABORT_BULK_IN: u8 = 3;
const CHECK_ABORT_BULK_IN_STATUS: u8 = 4;

/// The status byte every abort request's reply starts with (USBTMC §4.2.1,
/// Table 16).
const STATUS_SUCCESS: u8 = 0x01;
/// The abort is still running: the host sends the status check again.
const STATUS_PENDING: u8 = 0x02;
/// Bit 0 of `CHECK_ABORT_BULK_IN_STATUS`'s `bmAbortBulkIn` (USBTMC §4.2.1.5):
/// a queued transfer is waiting, and the host reads one packet and asks
/// again. The bulk-OUT check has no such byte.
const BULK_IN_READY: u8 = 0x01;

/// The TMC header, in bytes.
const HEADER_LEN: usize = 12;
/// The most payload bytes asked for in one `DEV_DEP_MSG_IN` transfer. Text
/// replies fit in one transfer for common meters; larger replies and binary
/// blocks are read in further transfers.
const READ_PAYLOAD: usize = 1024;
/// Cap on a reply reassembled from several TMC transfers before it is
/// refused, so a broken device cannot grow it without bound.
const MAX_REPLY: usize = 64 * 1024;
/// The longest a single bulk transfer or control request may take.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);
/// The budget for a best-effort abort after a timed-out transfer.
const ABORT_TIMEOUT: Duration = Duration::from_millis(200);

/// The endpoints and interface a [`Usbtmc`] addresses.
#[derive(Debug, Clone, Copy)]
struct Endpoints {
    ep_in: u8,
    ep_out: u8,
}

/// The transport's backend: nusb in production, a queue in tests.
trait Port: Send {
    fn write_bulk(&mut self, data: &[u8], timeout: Duration) -> Result<()>;
    /// Wait up to `timeout` for one bulk-IN transfer of up to `max_len`
    /// bytes, submitting it first when none is pending. `Ok(None)` is a
    /// timeout: the transfer stays pending (USBTMC §4.2.1.4), so the next call
    /// keeps waiting for the same reply, and only an explicit
    /// [`cancel_bulk_in`](Port::cancel_bulk_in) drops it.
    fn read_bulk(&mut self, max_len: usize, timeout: Duration) -> Result<Option<Vec<u8>>>;
    /// Cancel and consume the pending bulk-IN transfer, clearing a halt the
    /// device's abort left on the endpoint, so the next read starts clean.
    fn cancel_bulk_in(&mut self);
    fn control_in(
        &mut self,
        endpoint: u8,
        request: u8,
        value: u16,
        length: u16,
        timeout: Duration,
    ) -> Result<Vec<u8>>;
    /// Clear a halt the device left on the bulk-OUT endpoint after an abort
    /// (USBTMC §4.2.1.3), so the next write is not stalled.
    fn clear_halt_out(&mut self);
}

/// A USBTMC device opened for a meter's SCPI link.
pub(crate) struct Usbtmc {
    state: Mutex<State>,
    serial: Option<String>,
}

struct PendingIn {
    tag: u8,
    payload: Vec<u8>,
    /// Whether the `REQUEST_DEV_DEP_MSG_IN` for the next transfer has gone
    /// out; a timeout after it keeps the request and its tag for the next
    /// read rather than aborting it.
    request_sent: bool,
}

struct State {
    port: Box<dyn Port>,
    endpoints: Endpoints,
    /// Payload bytes of a reply the caller's buffer did not take yet.
    rx: VecDeque<u8>,
    /// The bTag of the last bulk-OUT header sent (0 before the first). The
    /// next is in 1..=255 and different from it (USBTMC §3.2, Table 1).
    last_tag: u8,
    /// A reply whose `DEV_DEP_MSG_IN` transfer is still pending across
    /// caller timeouts.
    pending_in: Option<PendingIn>,
}

/// The next bTag: 1..=255 in turn, never 0 and never the previous one.
fn next_tag(state: &mut State) -> u8 {
    state.last_tag = if state.last_tag == 255 {
        1
    } else {
        state.last_tag + 1
    };
    state.last_tag
}

impl Usbtmc {
    fn from_port(port: Box<dyn Port>, serial: Option<String>, endpoints: Endpoints) -> Self {
        Self {
            state: Mutex::new(State {
                port,
                endpoints,
                rx: VecDeque::new(),
                last_tag: 0,
                pending_in: None,
            }),
            serial: serial.filter(|s| !s.is_empty()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Transport for Usbtmc {
    fn write(&self, data: &[u8]) -> Result<()> {
        let mut state = self.lock();
        if let Some(pending) = state.pending_in.take() {
            // A new OUT message drops the device's pending response and its
            // IN request; abort the host's one too so a late reply cannot be
            // read as this query's.
            let endpoints = state.endpoints;
            abort_in(&mut *state.port, endpoints, pending.tag);
        }
        let tag = next_tag(&mut state);
        let message = out_message(tag, data);
        trace!("{NAME} TX: {message:02X?}");
        let endpoints = state.endpoints;
        if let Err(err) = state.port.write_bulk(&message, TRANSFER_TIMEOUT) {
            abort_out(&mut *state.port, endpoints, tag);
            return Err(err);
        }
        Ok(())
    }

    /// Return the payload bytes of one SCPI reply, without the USBTMC
    /// header and padding. A reply longer than `buf` keeps its tail in the
    /// transport for the next read. Returns 0 when nothing arrives in
    /// `timeout_ms`; the pending IN transfer and its tag stay pending so the
    /// next read keeps waiting for a slow reply. A new OUT message or a
    /// protocol error aborts it.
    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        let mut state = self.lock();
        if !state.rx.is_empty() {
            let n = copy_out(&mut state.rx, buf);
            return Ok(n);
        }
        if timeout_ms <= 0 || buf.is_empty() {
            return Ok(0);
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        if state.pending_in.is_none() {
            let tag = next_tag(&mut state);
            state.pending_in = Some(PendingIn {
                tag,
                payload: Vec::new(),
                request_sent: false,
            });
        }
        loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(0);
            };
            if remaining.is_zero() {
                return Ok(0);
            }
            let (tag, request_sent) = {
                let pending = state.pending_in.as_ref().expect("pending IN set above");
                (pending.tag, pending.request_sent)
            };
            let endpoints = state.endpoints;
            if !request_sent {
                let request = request_in_message(tag, READ_PAYLOAD as u32);
                trace!("{NAME} request {tag}: {request:02X?}");
                match state.port.write_bulk(&request, remaining) {
                    Ok(()) => {
                        if let Some(pending) = state.pending_in.as_mut() {
                            pending.request_sent = true;
                        }
                    }
                    Err(Error::Timeout) => return Ok(0),
                    Err(err) => {
                        state.pending_in = None;
                        abort_in(&mut *state.port, endpoints, tag);
                        return Err(err);
                    }
                }
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(0);
            };
            let read_len = HEADER_LEN + READ_PAYLOAD + 3;
            let bytes = match state.port.read_bulk(read_len, remaining) {
                Ok(Some(bytes)) => bytes,
                Ok(None) | Err(Error::Timeout) => return Ok(0),
                Err(err) => {
                    state.pending_in = None;
                    abort_in(&mut *state.port, endpoints, tag);
                    return Err(err);
                }
            };
            trace!("{NAME} RX ({tag}, {} bytes): {bytes:02X?}", bytes.len());
            let reply = match parse_in_reply(&bytes, tag) {
                Ok(reply) => reply,
                Err(err) => {
                    state.pending_in = None;
                    abort_in(&mut *state.port, endpoints, tag);
                    return Err(err);
                }
            };
            if !reply.eom {
                // A reply spanning transfers: the next REQUEST is a fresh
                // bulk-OUT header, so it takes a fresh tag too.
                let new_tag = next_tag(&mut state);
                let pending = state.pending_in.as_mut().expect("pending IN set above");
                pending.request_sent = false;
                pending.tag = new_tag;
            }
            let pending = state.pending_in.as_mut().expect("pending IN set above");
            pending.payload.extend_from_slice(&reply.payload);
            if pending.payload.len() > MAX_REPLY {
                let payload = std::mem::take(&mut pending.payload);
                state.pending_in = None;
                abort_in(&mut *state.port, endpoints, tag);
                return Err(Error::invalid_response(
                    format!("{NAME} reply exceeds {MAX_REPLY} bytes"),
                    &payload[..payload.len().min(64)],
                ));
            }
            if reply.eom {
                let payload = state
                    .pending_in
                    .take()
                    .expect("pending IN set above")
                    .payload;
                state.rx.extend(payload);
                return Ok(copy_out(&mut state.rx, buf));
            }
        }
    }

    fn transport_info(&self) -> Result<Option<String>> {
        // The USB serial is a meter's chip UID: capture reports carry this
        // line into public issues, so only the link is named here. The serial
        // stays available to pin the adapter through `cable_serial`.
        Ok(Some(NAME.to_string()))
    }

    fn transport_name(&self) -> &'static str {
        NAME
    }

    fn link(&self) -> Option<Link> {
        Some(Link::UsbCable)
    }

    fn cable_serial(&self) -> Option<&str> {
        self.serial.as_deref()
    }
}

fn copy_out(rx: &mut VecDeque<u8>, buf: &mut [u8]) -> usize {
    let n = rx.len().min(buf.len());
    for slot in &mut buf[..n] {
        *slot = rx.pop_front().unwrap_or(0);
    }
    n
}

/// The 12-byte header of a `DEV_DEP_MSG_OUT`, payload, and zero padding to
/// a multiple of four (spec §1.2).
fn out_message(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(HEADER_LEN + payload.len() + 3);
    message.push(DEV_DEP_MSG_OUT);
    message.push(tag);
    message.push(!tag);
    message.push(0);
    message.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    message.push(1); // EOM
    message.extend_from_slice(&[0, 0, 0]);
    message.extend_from_slice(payload);
    while message.len() % 4 != 0 {
        message.push(0);
    }
    message
}

/// The 12-byte header of a `REQUEST_DEV_DEP_MSG_IN` (spec §1.3).
fn request_in_message(tag: u8, max_payload: u32) -> [u8; HEADER_LEN] {
    let mut message = [0u8; HEADER_LEN];
    message[0] = REQUEST_DEV_DEP_MSG_IN;
    message[1] = tag;
    message[2] = !tag;
    message[4..8].copy_from_slice(&max_payload.to_le_bytes());
    message
}

/// One `DEV_DEP_MSG_IN` transfer, parsed.
struct InReply {
    payload: Vec<u8>,
    eom: bool,
}

/// Parse a `DEV_DEP_MSG_IN` transfer that answered `expected_tag`. Padding
/// past the payload is ignored (spec §1.3).
fn parse_in_reply(bytes: &[u8], expected_tag: u8) -> Result<InReply> {
    if bytes.len() < HEADER_LEN {
        return Err(Error::invalid_response(
            format!("{NAME} reply shorter than its 12-byte header"),
            bytes,
        ));
    }
    if bytes[0] != DEV_DEP_MSG_IN || bytes[2] != !bytes[1] {
        return Err(Error::invalid_response(
            format!("{NAME} reply has no DEV_DEP_MSG_IN header"),
            bytes,
        ));
    }
    if bytes[1] != expected_tag {
        return Err(Error::invalid_response(
            format!(
                "{NAME} reply tag {} does not answer request {expected_tag}",
                bytes[1]
            ),
            bytes,
        ));
    }
    let len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = HEADER_LEN
        .checked_add(len)
        .filter(|&end| end <= bytes.len())
        .ok_or_else(|| {
            Error::invalid_response(
                format!(
                    "{NAME} reply says {len} payload bytes but the transfer carries {}",
                    bytes.len().saturating_sub(HEADER_LEN)
                ),
                bytes,
            )
        })?;
    Ok(InReply {
        payload: bytes[HEADER_LEN..end].to_vec(),
        eom: bytes[8] & 1 != 0,
    })
}

/// Best-effort abort of a bulk-IN transfer that timed out or was cut short
/// (USBTMC §4.2.1.4–4.2.1.5): the host's own transfer is cancelled first, then
/// the device is told, with the request addressed to the bulk-IN endpoint.
fn abort_in(port: &mut dyn Port, endpoints: Endpoints, tag: u8) {
    port.cancel_bulk_in();
    // The initiate's reply is `[status, tag]` (Table 25); only a success
    // starts the abort the status checks belong to.
    match port.control_in(
        endpoints.ep_in,
        INITIATE_ABORT_BULK_IN,
        u16::from(tag),
        2,
        ABORT_TIMEOUT,
    ) {
        Ok(reply) if reply.first() == Some(&STATUS_SUCCESS) => {}
        Ok(reply) => {
            debug!("{NAME}: abort IN refused: {reply:02X?}");
            return;
        }
        Err(err) => {
            debug!("{NAME}: abort IN failed: {err}");
            return;
        }
    }
    // The check goes to the endpoint too (Table 27) and repeats while the
    // abort is pending or a packet is queued; one iteration covers one
    // packet, and a reply of `READ_PAYLOAD` plus its header is 17 packets of
    // 64 bytes, so 20 rounds drain it with a few to spare for pending checks.
    for _ in 0..20 {
        match port.control_in(
            endpoints.ep_in,
            CHECK_ABORT_BULK_IN_STATUS,
            0,
            8,
            ABORT_TIMEOUT,
        ) {
            Ok(reply) => {
                debug!("{NAME}: abort IN check: {reply:02X?}");
                let queued = reply.get(1).is_some_and(|bm| bm & BULK_IN_READY != 0);
                if queued {
                    // The queued transfer is discarded: read one packet so
                    // the next query does not see it.
                    let _ = port.read_bulk(64, ABORT_TIMEOUT);
                }
                if !queued && reply.first() != Some(&STATUS_PENDING) {
                    break;
                }
            }
            Err(err) => {
                debug!("{NAME}: check abort IN failed: {err}");
                break;
            }
        }
    }
    // A drain that timed out left its transfer pending: drop it, so the next
    // query's reply is not cut to the drain's 64 bytes.
    port.cancel_bulk_in();
}

/// Best-effort abort of a bulk-OUT transfer that failed (USBTMC §4.2.1.2 to
/// 4.2.1.3), with the status check on the same endpoint.
fn abort_out(port: &mut dyn Port, endpoints: Endpoints, tag: u8) {
    let initiate = port.control_in(
        endpoints.ep_out,
        INITIATE_ABORT_BULK_OUT,
        u16::from(tag),
        2,
        ABORT_TIMEOUT,
    );
    match &initiate {
        Ok(reply) if reply.first() == Some(&STATUS_SUCCESS) => {
            // An OUT abort leaves nothing to drain, so only the status is
            // looked at (Table 22).
            for _ in 0..8 {
                match port.control_in(
                    endpoints.ep_out,
                    CHECK_ABORT_BULK_OUT_STATUS,
                    0,
                    8,
                    ABORT_TIMEOUT,
                ) {
                    Ok(reply) if reply.first() == Some(&STATUS_PENDING) => {}
                    Ok(_) => break,
                    Err(err) => {
                        debug!("{NAME}: check abort OUT failed: {err}");
                        break;
                    }
                }
            }
        }
        Ok(reply) => debug!("{NAME}: abort OUT refused: {reply:02X?}"),
        Err(err) => debug!("{NAME}: abort OUT failed: {err}"),
    }
    // The device leaves the endpoint halted after a completed abort
    // (Table 23), and the write that got here may have stalled it: clear it
    // on every way out, a no-op where no halt is set.
    port.clear_halt_out();
}

/// One USBTMC device on the bus, as [`crate::list_devices`] lists it and an
/// open matches it.
pub(crate) struct ListedDevice {
    /// The selector `--adapter` can use: the USB serial when the device has
    /// one, otherwise the name the platform lists it under.
    pub(crate) path: String,
    pub(crate) serial: Option<String>,
    pub(crate) product: Option<String>,
    /// How the device is reached, which each platform has its own way of.
    open_by: OpenBy,
}

/// How a listed device is opened: nusb's own enumeration on the desktop,
/// the application's USB host on Android, which alone can open a device
/// there.
enum OpenBy {
    #[cfg(not(target_os = "android"))]
    Nusb(nusb::DeviceInfo),
    /// Android's name for the device, for [`usb_host::usb_host_open`].
    #[cfg(target_os = "android")]
    Host(String),
}

#[cfg(not(target_os = "android"))]
impl ListedDevice {
    fn from_info(info: nusb::DeviceInfo) -> Self {
        let serial = info
            .serial_number()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let path = serial.clone().unwrap_or_else(|| fallback_path(&info));
        Self {
            path,
            serial,
            product: info.product_string().map(str::to_string),
            open_by: OpenBy::Nusb(info),
        }
    }
}

/// The bus/address name of a device with no USB serial.
#[cfg(not(target_os = "android"))]
fn fallback_path(info: &nusb::DeviceInfo) -> String {
    format!("usb {}:{}", info.bus_id(), info.device_address())
}

/// Whether a USB device exposes a USBTMC (USB488) interface. Enumeration on
/// some systems leaves the interface list empty; those devices are kept and
/// checked again when opened.
#[cfg(not(target_os = "android"))]
fn has_usbtmc_interface(info: &nusb::DeviceInfo) -> bool {
    let interfaces: Vec<_> = info.interfaces().collect();
    interfaces.is_empty()
        || interfaces
            .iter()
            .any(|i| i.class() == CLASS && i.subclass() == SUBCLASS && i.protocol() == PROTOCOL)
}

/// The attached USBTMC devices whose vendor/product pair is in `usb_ids`, in
/// bus order: the meters the registry knows, not every USBTMC instrument on
/// the bus.
#[cfg(not(target_os = "android"))]
pub(crate) fn list(usb_ids: &[(u16, u16)]) -> Result<Vec<ListedDevice>> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| usb_error("list USB devices", e))?;
    Ok(devices
        .filter(|info| {
            usb_ids.contains(&(info.vendor_id(), info.product_id())) && has_usbtmc_interface(info)
        })
        .map(ListedDevice::from_info)
        .collect())
}

/// The attached USBTMC instruments whose vendor/product pair is not in
/// `known`, one [`instrument_line`] each: a listing only, nothing is opened
/// or sent. Unlike [`list`], a device whose interfaces the system did not
/// list is left out, as nothing says it is an instrument.
#[cfg(not(target_os = "android"))]
pub(crate) fn list_unsupported(known: &[(u16, u16)]) -> Result<Vec<String>> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| usb_error("list USB devices", e))?;
    Ok(devices
        .filter(|info| {
            is_unsupported_instrument(
                (info.vendor_id(), info.product_id()),
                info.interfaces().map(|i| (i.class(), i.subclass())),
                known,
            )
        })
        .map(|info| {
            instrument_line(
                (info.vendor_id(), info.product_id()),
                info.manufacturer_string(),
                info.product_string(),
            )
        })
        .collect())
}

/// Whether a device is a USBTMC instrument no registry entry names, from its
/// interfaces' class and subclass. Any protocol counts: a plain USBTMC
/// instrument (protocol 0) is one too, though [`open`] takes USB488 alone.
#[cfg(any(not(target_os = "android"), test))]
fn is_unsupported_instrument(
    id: (u16, u16),
    mut interfaces: impl Iterator<Item = (u8, u8)>,
    known: &[(u16, u16)],
) -> bool {
    !known.contains(&id) && interfaces.any(|i| i == (CLASS, SUBCLASS))
}

/// An instrument as its owner reports it, `1234:5678 — Maker Product`, with
/// the names the system has: Windows keeps no maker. Never the serial.
#[cfg(any(not(target_os = "android"), test))]
fn instrument_line(
    (vid, pid): (u16, u16),
    manufacturer: Option<&str>,
    product: Option<&str>,
) -> String {
    let names: Vec<&str> = [manufacturer, product]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        format!("{vid:04x}:{pid:04x}")
    } else {
        format!("{vid:04x}:{pid:04x} — {}", names.join(" "))
    }
}

/// On Android nusb lists nothing: the devices are the application's
/// `UsbHost`'s, kept to the pairs `usb_ids` names. Whether one of them is
/// USBTMC is told at the open, which reads the descriptors
/// ([`claim_usbtmc_interface`]), as the desktop's listing does for a device
/// it could not read interfaces of. Android keeps a device's serial from an
/// application until it has allowed it, so none is listed.
#[cfg(target_os = "android")]
pub(crate) fn list(usb_ids: &[(u16, u16)]) -> Result<Vec<ListedDevice>> {
    Ok(usb_host::usb_host_cables()
        .into_iter()
        .filter(|cable| usb_ids.contains(&(cable.vid, cable.pid)))
        .map(|cable| ListedDevice {
            path: cable.name.clone(),
            serial: None,
            product: cable.product.clone(),
            open_by: OpenBy::Host(cable.name),
        })
        .collect())
}

/// Open one USBTMC device, or the one `selector` names by USB serial or
/// listing path. `None` takes the first found. `usb_ids` is the set of
/// vendor/product pairs the caller's registry lists; an empty slice matches
/// no device, so auto-detect cannot open an unrelated USBTMC instrument.
pub(crate) fn open(selector: Option<&str>, usb_ids: &[(u16, u16)]) -> Result<Box<dyn Transport>> {
    // With no adapter named, a failure to list is the same as finding
    // nothing: the log keeps the reason and the caller reports the links it
    // looked for, as `open_first_match` does for the HID cables. A named
    // adapter's failure is about that adapter and stays an error.
    let no_transport = || Error::NoTransportFound {
        cables: vec![NAME],
        bluetooth_searched: false,
    };
    let mut found = match list(usb_ids) {
        Ok(found) => found,
        Err(err) if selector.is_none() => {
            warn!("USBTMC devices could not be listed: {err}");
            return Err(no_transport());
        }
        Err(err) => return Err(err),
    };
    if let Some(selector) = selector {
        found.retain(|d| d.serial.as_deref() == Some(selector) || d.path == selector);
        if found.is_empty() {
            return Err(Error::AdapterNotFound(selector.to_string()));
        }
    }
    let Some(device) = found.into_iter().next() else {
        return Err(no_transport());
    };
    let serial = device.serial.clone();
    // A device unplugged between the listing and the open fails here too,
    // for that one attempt.
    let device = match open_device(device.open_by) {
        Ok(device) => device,
        Err(err) if report_open_failure(selector.is_some(), cfg!(target_os = "android")) => {
            return Err(err);
        }
        Err(err) => {
            warn!("a USBTMC device is plugged in but would not open: {err}");
            return Err(no_transport());
        }
    };
    let descriptor = device.device_descriptor();
    let (vid, pid) = (descriptor.vendor_id(), descriptor.product_id());
    let (interface, ep_in, ep_out) = match claim_usbtmc_interface(&device) {
        Ok(opened) => opened,
        Err(err) if report_open_failure(selector.is_some(), cfg!(target_os = "android")) => {
            return Err(err);
        }
        Err(err) => {
            warn!(
                "a USBTMC device (VID={vid:#06x} PID={pid:#06x}) is plugged in but would not open: {err}"
            );
            return Err(no_transport());
        }
    };
    let endpoints = Endpoints {
        ep_in: ep_in.endpoint_address(),
        ep_out: ep_out.endpoint_address(),
    };
    let port = NusbPort {
        interface,
        ep_in,
        ep_out,
    };
    info!(
        "found USBTMC device (VID={vid:#06x} PID={pid:#06x}{})",
        serial
            .as_deref()
            .map(|s| format!(" S/N {s}"))
            .unwrap_or_default()
    );
    Ok(Box::new(Usbtmc::from_port(
        Box::new(port),
        serial,
        endpoints,
    )))
}

/// Whether a failure to open a listed USBTMC device, or to claim its
/// interface, is reported rather than folded into "not found": on Android
/// (`android`), where the listing is the application's own and the device
/// is there for the user to act on, as a HID cable is (`open_first_match`
/// in `open.rs`); and wherever the user named the adapter (`named`), whose
/// failure is about that adapter. Selector and platform are parameters, so
/// a host test can hold the rule without a device.
fn report_open_failure(named: bool, android: bool) -> bool {
    named || android
}

/// The device behind a listing. On the desktop the enumeration opens it; on
/// Android the application's `UsbHost` does, asking the user's permission
/// where it is needed, and hands over a descriptor to own.
#[cfg(not(target_os = "android"))]
fn open_device(by: OpenBy) -> Result<nusb::Device> {
    let OpenBy::Nusb(info) = by;
    info.open()
        .wait()
        .map_err(|e| usb_error("open the device", e))
}

/// The device behind a listing, through the application's USB host.
///
/// Built for Android alone, so no test runs it.
#[cfg(target_os = "android")]
fn open_device(by: OpenBy) -> Result<nusb::Device> {
    let OpenBy::Host(name) = by;
    let fd = usb_host::usb_host_open(&name).map_err(refusal_to_error)?;
    nusb::Device::from_fd(fd)
        .wait()
        .map_err(|e| usb_error("open the device", e))
}

/// Why the USB host refused an open, as this crate's error.
#[cfg(target_os = "android")]
fn refusal_to_error(refusal: usb_host::UsbRefusal) -> Error {
    match refusal {
        usb_host::UsbRefusal::NotAllowed => Error::CableNotAllowed,
        usb_host::UsbRefusal::Failed(why) => Error::Usb(format!("{NAME}: open: {why}")),
    }
}

type OpenedInterface = (
    nusb::Interface,
    nusb::Endpoint<Bulk, In>,
    nusb::Endpoint<Bulk, Out>,
);

/// The USBTMC (USB488) interface of an open device, claimed, with its bulk
/// endpoints: the interface found in the active configuration (spec §1),
/// the kernel's `usbtmc` driver detached from it on Linux.
fn claim_usbtmc_interface(device: &nusb::Device) -> Result<OpenedInterface> {
    let configuration = device
        .active_configuration()
        .map_err(|e| usb_error("read the active configuration", e))?;
    // The USBTMC (USB488) interface, spec §1.1.
    let descriptor = configuration
        .interface_alt_settings()
        .find(|i| {
            i.class() == CLASS
                && i.subclass() == SUBCLASS
                && i.protocol() == PROTOCOL
                && i.alternate_setting() == 0
        })
        .or_else(|| {
            configuration.interface_alt_settings().find(|i| {
                i.class() == CLASS && i.subclass() == SUBCLASS && i.protocol() == PROTOCOL
            })
        })
        .ok_or_else(|| Error::Usb(format!("{NAME}: the device has no USBTMC interface")))?;
    let interface_number = descriptor.interface_number();
    let mut ep_in = None;
    let mut ep_out = None;
    for ep in descriptor.endpoints() {
        if ep.transfer_type() != TransferType::Bulk {
            continue;
        }
        match ep.direction() {
            Direction::In => ep_in = Some(ep.address()),
            Direction::Out => ep_out = Some(ep.address()),
        }
    }
    let (Some(ep_in), Some(ep_out)) = (ep_in, ep_out) else {
        return Err(Error::Usb(format!(
            "{NAME}: the interface has no bulk endpoints"
        )));
    };
    let interface = device
        .detach_and_claim_interface(interface_number)
        .wait()
        .map_err(|e| usb_error("claim the USBTMC interface", e))?;
    let input = interface
        .endpoint::<Bulk, In>(ep_in)
        .map_err(|e| usb_error("open the bulk-IN endpoint", e))?;
    let output = interface
        .endpoint::<Bulk, Out>(ep_out)
        .map_err(|e| usb_error("open the bulk-OUT endpoint", e))?;
    debug!("{NAME}: claimed interface {interface_number}, IN {ep_in:#04x}, OUT {ep_out:#04x}");
    Ok((interface, input, output))
}

fn usb_error(what: &str, error: impl std::fmt::Display) -> Error {
    Error::Usb(format!("{what}: {error}"))
}

struct NusbPort {
    interface: nusb::Interface,
    ep_in: nusb::Endpoint<Bulk, In>,
    ep_out: nusb::Endpoint<Bulk, Out>,
}

impl Port for NusbPort {
    fn write_bulk(&mut self, data: &[u8], timeout: Duration) -> Result<()> {
        let completion = self
            .ep_out
            .transfer_blocking(Buffer::from(data.to_vec()), timeout);
        match completion.status {
            Ok(()) => Ok(()),
            Err(TransferError::Cancelled) => Err(Error::Timeout),
            Err(error) => Err(usb_error("bulk OUT failed", error)),
        }
    }

    fn read_bulk(&mut self, max_len: usize, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let mps = self.ep_in.max_packet_size().max(1);
        let requested = max_len.div_ceil(mps) * mps;
        if self.ep_in.pending() == 0 {
            self.ep_in.submit(Buffer::new(requested));
        }
        // The transfer is not cancelled on a timeout: it stays pending so a
        // slow reply is not lost (USBTMC §4.2.1.4).
        let Some(completion) = self.ep_in.wait_next_complete(timeout) else {
            return Ok(None);
        };
        match completion.status {
            Ok(()) => {
                let n = completion
                    .actual_len
                    .min(completion.buffer.len())
                    .min(requested);
                Ok(Some(completion.buffer[..n].to_vec()))
            }
            Err(TransferError::Cancelled) => Ok(None),
            Err(TransferError::Stall) => {
                if let Err(err) = self.ep_in.clear_halt().wait() {
                    debug!("{NAME}: clearing the bulk-IN halt failed: {err}");
                }
                Err(usb_error("bulk IN failed", TransferError::Stall))
            }
            Err(error) => Err(usb_error("bulk IN failed", error)),
        }
    }

    fn cancel_bulk_in(&mut self) {
        if self.ep_in.pending() > 0 {
            self.ep_in.cancel_all();
            for _ in 0..8 {
                if self.ep_in.pending() == 0
                    || self
                        .ep_in
                        .wait_next_complete(Duration::from_secs(1))
                        .is_none()
                {
                    break;
                }
            }
        }
        if let Err(err) = self.ep_in.clear_halt().wait() {
            debug!("{NAME}: clearing the bulk-IN halt failed: {err}");
        }
    }

    fn clear_halt_out(&mut self) {
        if let Err(err) = self.ep_out.clear_halt().wait() {
            debug!("{NAME}: clearing the bulk-OUT halt failed: {err}");
        }
    }

    fn control_in(
        &mut self,
        endpoint: u8,
        request: u8,
        value: u16,
        length: u16,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        // Class request to an endpoint: its address is the index (USBTMC §4.2).
        self.interface
            .control_in(
                ControlIn {
                    control_type: ControlType::Class,
                    recipient: Recipient::Endpoint,
                    request,
                    value,
                    index: u16::from(endpoint),
                    length,
                },
                timeout,
            )
            .wait()
            .map_err(|e| usb_error("control IN failed", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usbtmc_open_failure_is_reported_for_android_and_a_named_adapter() {
        // Only the unnamed desktop search folds it into "not found".
        assert!(report_open_failure(false, true));
        assert!(report_open_failure(true, true));
        assert!(report_open_failure(true, false));
        assert!(!report_open_failure(false, false));
    }

    /// A shared fake so a test can inspect what was written and aborted.
    struct SharedPort(std::sync::Arc<Mutex<FakeState>>);

    struct FakeState {
        replies: VecDeque<Vec<u8>>,
        written: Vec<Vec<u8>>,
        controls: Vec<(u8, u8, u16, u16)>,
        /// The bTag of the last `INITIATE_ABORT`, which a check reply echoes.
        abort_tag: u8,
        /// The status byte the next `INITIATE_ABORT` replies with.
        initiate_status: u8,
        /// How many `write_bulk` calls fail before one succeeds.
        out_failures: usize,
        /// How many check replies still say pending before one says done.
        pending_checks: usize,
        /// Bulk-IN reads, one per `read_bulk` call.
        reads: usize,
        cancels: usize,
        timeout_reads: usize,
        halts_out: usize,
    }

    /// Only a USBTMC interface makes an unsupported instrument, whatever its
    /// protocol, and a pair the registry names is never one.
    #[test]
    fn an_unsupported_instrument_has_a_usbtmc_interface_and_an_unknown_id() {
        let known = [(0x1209, 0xD040)];
        let is = |id, interfaces: &[(u8, u8)]| {
            is_unsupported_instrument(id, interfaces.iter().copied(), &known)
        };
        let unknown = (0x1234, 0x5678);
        assert!(is(unknown, &[(CLASS, SUBCLASS)]));
        assert!(is(unknown, &[(0x02, 0x02), (CLASS, SUBCLASS)]));
        assert!(!is(known[0], &[(CLASS, SUBCLASS)]));
        // A keyboard, a DFU bootloader (the same class), and a device the
        // system listed no interfaces of.
        assert!(!is(unknown, &[(0x03, 0x01)]));
        assert!(!is(unknown, &[(CLASS, 0x01)]));
        assert!(!is(unknown, &[]));
    }

    /// The line leaves out a name the system doesn't have, and the dash with
    /// both.
    #[test]
    fn an_instrument_line_holds_the_names_there_are() {
        let line = |maker, product| instrument_line((0x1234, 0x0ABC), maker, product);
        assert_eq!(
            line(Some("Example Instruments"), Some("DMM-1 ")),
            "1234:0abc — Example Instruments DMM-1"
        );
        assert_eq!(line(None, Some("DMM-1")), "1234:0abc — DMM-1");
        assert_eq!(line(Some("Example"), Some(" ")), "1234:0abc — Example");
        assert_eq!(line(Some(""), None), "1234:0abc");
    }

    fn endpoints() -> Endpoints {
        Endpoints {
            ep_in: 0x81,
            ep_out: 0x01,
        }
    }

    fn device(port: SharedPort, serial: Option<&str>) -> Usbtmc {
        Usbtmc::from_port(Box::new(port), serial.map(str::to_string), endpoints())
    }

    impl SharedPort {
        fn new(replies: Vec<Vec<u8>>) -> (Self, std::sync::Arc<Mutex<FakeState>>) {
            let state = std::sync::Arc::new(Mutex::new(FakeState {
                replies: replies.into(),
                written: Vec::new(),
                controls: Vec::new(),
                abort_tag: 0,
                initiate_status: STATUS_SUCCESS,
                out_failures: 0,
                pending_checks: 0,
                reads: 0,
                cancels: 0,
                timeout_reads: 0,
                halts_out: 0,
            }));
            (Self(state.clone()), state)
        }
    }

    impl Port for SharedPort {
        fn write_bulk(&mut self, data: &[u8], _timeout: Duration) -> Result<()> {
            let mut state = self.0.lock().unwrap();
            if state.out_failures > 0 {
                state.out_failures -= 1;
                return Err(Error::Timeout);
            }
            state.written.push(data.to_vec());
            Ok(())
        }

        fn read_bulk(&mut self, _max_len: usize, _timeout: Duration) -> Result<Option<Vec<u8>>> {
            let mut state = self.0.lock().unwrap();
            state.reads += 1;
            if let Some(reply) = state.replies.pop_front() {
                Ok(Some(reply))
            } else {
                state.timeout_reads += 1;
                Ok(None)
            }
        }

        fn cancel_bulk_in(&mut self) {
            self.0.lock().unwrap().cancels += 1;
        }

        fn clear_halt_out(&mut self) {
            self.0.lock().unwrap().halts_out += 1;
        }

        fn control_in(
            &mut self,
            endpoint: u8,
            request: u8,
            value: u16,
            length: u16,
            _timeout: Duration,
        ) -> Result<Vec<u8>> {
            let mut state = self.0.lock().unwrap();
            state.controls.push((endpoint, request, value, length));
            Ok(match request {
                // `[status, bTag]`, as Tables 19 and 25 have it: the device
                // echoes the tag of the transfer the abort names.
                INITIATE_ABORT_BULK_IN | INITIATE_ABORT_BULK_OUT => {
                    state.abort_tag = value as u8;
                    vec![state.initiate_status, value as u8]
                }
                // `[status, bmAbortBulkIn, 0, 0, byte count u32]` (Table 28;
                // Table 22 has 0 in byte 1): pending until the abort is
                // done, and bit 0 says a packet is queued for the host.
                CHECK_ABORT_BULK_IN_STATUS | CHECK_ABORT_BULK_OUT_STATUS => {
                    let pending = state.pending_checks > 0;
                    state.pending_checks = state.pending_checks.saturating_sub(1);
                    let mut reply = vec![0u8; 8];
                    reply[0] = if pending {
                        STATUS_PENDING
                    } else {
                        STATUS_SUCCESS
                    };
                    reply[1] = u8::from(pending);
                    reply
                }
                _ => vec![0x01],
            })
        }
    }

    /// A DEV_DEP_MSG_IN transfer: header, payload, padding to 4.
    fn in_transfer(tag: u8, payload: &[u8], eom: bool) -> Vec<u8> {
        let mut out = vec![DEV_DEP_MSG_IN, tag, !tag, 0];
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.push(u8::from(eom));
        out.extend_from_slice(&[0, 0, 0]);
        out.extend_from_slice(payload);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    #[test]
    fn an_out_message_has_its_header_payload_and_padding() {
        let message = out_message(0x12, b"*IDN?");
        assert_eq!(
            &message[..12],
            &[DEV_DEP_MSG_OUT, 0x12, !0x12, 0, 5, 0, 0, 0, 1, 0, 0, 0,]
        );
        assert_eq!(&message[12..], b"*IDN?\0\0\0");
        assert_eq!(message.len() % 4, 0);
        // A payload that is already a multiple of four gets no padding.
        let message = out_message(0, b"*CLS");
        assert_eq!(message.len(), 12 + 4);
    }

    #[test]
    fn a_request_in_header_carries_the_tag_and_room() {
        let request = request_in_message(0x34, 1024);
        assert_eq!(request[0], REQUEST_DEV_DEP_MSG_IN);
        assert_eq!(request[1], 0x34);
        assert_eq!(request[2], !0x34);
        assert_eq!(u32::from_le_bytes(request[4..8].try_into().unwrap()), 1024);
    }

    #[test]
    fn a_small_buffer_splits_one_reply_without_losing_its_tail() {
        let (port, state) = SharedPort::new(vec![in_transfer(1, b"VOLT\n", true)]);
        let device = device(port, Some("serial"));
        let mut small = [0u8; 2];
        assert_eq!(device.read_timeout(&mut small, 100).unwrap(), 2);
        assert_eq!(&small, b"VO");
        let mut rest = [0u8; 8];
        assert_eq!(device.read_timeout(&mut rest, 100).unwrap(), 3);
        assert_eq!(&rest[..3], b"LT\n");
        // The request went out once; the rest came from the held payload.
        assert_eq!(state.lock().unwrap().written.len(), 1);
    }

    #[test]
    fn a_reply_split_over_two_tmc_transfers_is_reassembled() {
        let (port, _state) = SharedPort::new(vec![
            in_transfer(1, b"VOLT ", false),
            in_transfer(2, b"+1.0E+00\n", true),
        ]);
        let device = device(port, None);
        let mut buf = [0u8; 64];
        assert_eq!(device.read_timeout(&mut buf, 100).unwrap(), 14);
        assert_eq!(&buf[..14], b"VOLT +1.0E+00\n");
    }

    #[test]
    fn a_timeout_keeps_the_pending_in_for_the_next_read() {
        let (port, state) = SharedPort::new(vec![]);
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert_eq!(device.read_timeout(&mut buf, 1).unwrap(), 0);
        {
            let state = state.lock().unwrap();
            assert!(state.controls.is_empty(), "a timeout must not abort IN");
            assert_eq!(state.written.len(), 1);
        }
        // The late reply answers the same request and tag.
        state
            .lock()
            .unwrap()
            .replies
            .push_back(in_transfer(1, b"OK\n", true));
        assert_eq!(device.read_timeout(&mut buf, 100).unwrap(), 3);
        assert_eq!(&buf[..3], b"OK\n");
        let state = state.lock().unwrap();
        assert_eq!(state.written.len(), 1, "the request is not sent twice");
        assert!(state.controls.is_empty());
    }

    #[test]
    fn a_new_out_message_aborts_a_pending_in() {
        let (port, state) = SharedPort::new(vec![]);
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert_eq!(device.read_timeout(&mut buf, 1).unwrap(), 0);
        device.write(b"*IDN?\n").unwrap();
        let state = state.lock().unwrap();
        assert_eq!(state.controls[0], (0x81, INITIATE_ABORT_BULK_IN, 1, 2));
        assert_eq!(state.controls[1], (0x81, CHECK_ABORT_BULK_IN_STATUS, 0, 8));
        assert_eq!(
            state.cancels, 2,
            "the host transfer is cancelled, and the drains\x27"
        );
        assert_eq!(state.written.last().unwrap()[1], 2, "a fresh tag");
    }

    /// While the device says the abort is pending the host drains the bulk-IN
    /// endpoint, once per pending check; a drain that times out leaves no
    /// transfer behind for the next query.
    #[test]
    fn a_pending_abort_is_drained_and_leaves_no_transfer_behind() {
        let (port, state) = SharedPort::new(vec![]);
        state.lock().unwrap().pending_checks = 2;
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert_eq!(device.read_timeout(&mut buf, 1).unwrap(), 0);
        device.write(b"*IDN?\n").unwrap();
        let seen = state.lock().unwrap();
        // Three checks: two pending, one done; a drain read for each pending.
        let checks = seen
            .controls
            .iter()
            .filter(|c| c.1 == CHECK_ABORT_BULK_IN_STATUS)
            .count();
        assert_eq!(checks, 3);
        assert_eq!(seen.reads, 1 + 2, "the timed-out read and two drains");
        assert_eq!(seen.cancels, 2, "before the abort and after the drains");
        assert_eq!(seen.abort_tag, 1, "the aborted request's tag");
        // Nothing is left on the endpoint: the next read submits its own.
        drop(seen);
        state
            .lock()
            .unwrap()
            .replies
            .push_back(in_transfer(3, b"OK\n", true));
        assert_eq!(device.read_timeout(&mut buf, 100).unwrap(), 3);
    }

    /// A `STATUS_FAILED` or `STATUS_TRANSFER_NOT_IN_PROGRESS` initiate ends
    /// the abort: no status check and no drain follow it.
    #[test]
    fn a_refused_abort_in_is_not_checked() {
        let (port, state) = SharedPort::new(vec![]);
        state.lock().unwrap().initiate_status = 0x80;
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert_eq!(device.read_timeout(&mut buf, 1).unwrap(), 0);
        device.write(b"*IDN?\n").unwrap();
        let seen = state.lock().unwrap();
        assert_eq!(seen.controls, vec![(0x81, INITIATE_ABORT_BULK_IN, 1, 2)]);
        assert_eq!(seen.reads, 1, "the timed-out read, no drains");
        assert_eq!(seen.cancels, 1, "the host transfer, no trailing cancel");
    }

    /// A failed bulk-OUT write is aborted on the endpoint, checked there,
    /// and the endpoint's halt is cleared so the next write can go out.
    #[test]
    fn an_aborted_bulk_out_is_checked_and_unhalted() {
        let (port, state) = SharedPort::new(vec![]);
        state.lock().unwrap().out_failures = 1;
        let device = device(port, None);
        assert!(matches!(device.write(b"*IDN?\n"), Err(Error::Timeout)));
        let seen = state.lock().unwrap();
        assert_eq!(
            seen.controls,
            vec![
                (0x01, INITIATE_ABORT_BULK_OUT, 1, 2),
                (0x01, CHECK_ABORT_BULK_OUT_STATUS, 0, 8),
            ]
        );
        assert_eq!(seen.halts_out, 1, "the halt is cleared after the abort");
    }

    /// Without a successful initiate there is no bulk-OUT check, but the
    /// halt is cleared all the same: the write that got here may have
    /// stalled the endpoint.
    #[test]
    fn a_refused_abort_out_still_unhalts() {
        let (port, state) = SharedPort::new(vec![]);
        {
            let mut state = state.lock().unwrap();
            state.initiate_status = 0x81;
            state.out_failures = 1;
        }
        let device = device(port, None);
        assert!(matches!(device.write(b"*IDN?\n"), Err(Error::Timeout)));
        let seen = state.lock().unwrap();
        assert_eq!(seen.controls, vec![(0x01, INITIATE_ABORT_BULK_OUT, 1, 2)]);
        assert_eq!(seen.halts_out, 1);
    }

    #[test]
    fn a_reply_with_another_tag_or_header_is_refused() {
        for bad in [
            vec![0u8; 5],
            in_transfer(2, b"x", true),
            in_transfer(1, b"x", true)
                .into_iter()
                .map(|b| if b == DEV_DEP_MSG_IN { 9 } else { b })
                .collect::<Vec<_>>(),
        ] {
            let (port, _) = SharedPort::new(vec![bad]);
            let device = device(port, None);
            let mut buf = [0u8; 8];
            assert!(matches!(
                device.read_timeout(&mut buf, 100),
                Err(Error::InvalidResponse { .. })
            ));
        }
        // A header claiming more payload than the transfer carries.
        let mut short = in_transfer(1, b"abc", true);
        short.truncate(14);
        let (port, _) = SharedPort::new(vec![short]);
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert!(matches!(
            device.read_timeout(&mut buf, 100),
            Err(Error::InvalidResponse { .. })
        ));
    }

    #[test]
    fn reads_with_no_timeout_do_not_touch_the_bus() {
        let (port, state) = SharedPort::new(vec![in_transfer(1, b"x", true)]);
        let device = device(port, None);
        let mut buf = [0u8; 8];
        assert_eq!(device.read_timeout(&mut buf, 0).unwrap(), 0);
        assert!(state.lock().unwrap().written.is_empty());
    }

    #[test]
    fn writes_carry_one_message_and_cycle_the_tag() {
        let (port, state) = SharedPort::new(vec![]);
        let device = device(port, None);
        device.write(b"*CLS\n").unwrap();
        device.write(b"*IDN?\n").unwrap();
        let written = &state.lock().unwrap().written;
        assert_eq!(written.len(), 2);
        assert_eq!(written[0][1], 1);
        assert_eq!(written[1][1], 2);
    }

    /// The spec wants every bulk-OUT header tagged 1..=255, never the tag
    /// of the one before: commands and IN requests alike, over the wrap.
    #[test]
    fn bulk_out_tags_run_1_to_255_and_never_repeat() {
        let (port, state) = SharedPort::new(vec![]);
        let device = device(port, None);
        for _ in 0..300 {
            device.write(b"*CLS\n").unwrap();
        }
        let tags: Vec<u8> = state.lock().unwrap().written.iter().map(|w| w[1]).collect();
        assert!(tags.iter().all(|&t| (1..=255).contains(&t)), "{tags:?}");
        assert!(
            tags.windows(2).all(|w| w[0] != w[1]),
            "a tag must differ from the previous bulk-OUT header's"
        );
        assert_eq!(&tags[..3], &[1, 2, 3]);
        assert_eq!(&tags[253..258], &[254, 255, 1, 2, 3], "255 wraps to 1");
    }

    /// A reply spanning transfers is asked for again with a fresh tag, and
    /// each transfer answers the tag of its own request.
    #[test]
    fn each_transfer_of_a_split_reply_gets_its_own_tag() {
        let (port, state) = SharedPort::new(vec![
            in_transfer(1, b"VOLT ", false),
            in_transfer(2, b"+1.0E+00\n", true),
        ]);
        let device = device(port, None);
        let mut buf = [0u8; 64];
        assert_eq!(device.read_timeout(&mut buf, 100).unwrap(), 14);
        let written = &state.lock().unwrap().written;
        assert_eq!(written.len(), 2, "one request per transfer");
        assert_eq!((written[0][1], written[1][1]), (1, 2));
        assert_eq!(written[0][0], REQUEST_DEV_DEP_MSG_IN);
    }

    #[test]
    fn transport_reports_its_name_link_and_serial() {
        let (port, _) = SharedPort::new(vec![]);
        let device = device(port, Some("abc"));
        assert_eq!(device.transport_name(), NAME);
        assert_eq!(device.link(), Some(Link::UsbCable));
        assert_eq!(device.cable_serial(), Some("abc"));
        assert_eq!(device.transport_info().unwrap().as_deref(), Some("USBTMC"));
    }
}
