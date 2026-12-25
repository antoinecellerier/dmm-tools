//! Bluetooth Classic Serial Port Profile (SPP / RFCOMM) for a meter that
//! exposes a serial link on classic Bluetooth.
//!
//! The registry gives the advertised names to take; the platform backend finds
//! the peers, connects on the SPP service and hands over a byte stream. Linux
//! goes through BlueZ and `bluer`, Windows through WinRT RFCOMM and Android
//! through the Java Bluetooth APIs behind `SppHost`; a dual-mode module's BLE
//! link is the BLE transport's business. Every transport call runs inside a
//! current-thread tokio runtime the transport owns, as with BLE.

use crate::error::{BluetoothIssue, Error, Result};
use crate::transport::{Link, Transport, name_matches};
use log::{debug, trace};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::future::Future;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(all(test, not(target_os = "android")))]
#[path = "android.rs"]
#[allow(
    dead_code,
    reason = "the Android backend compiles as tests on desktop targets"
)]
mod android_tests;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "android")]
#[path = "android.rs"]
mod platform;

pub(crate) use platform::{advertises_spp, list, open_first, open_selected};

/// The link's name in the registry, `dmm-cli list` and detection.
pub(crate) const NAME: &str = crate::BLUETOOTH_SPP;
/// Whether this build has the classic Bluetooth serial transport.
pub(crate) const SUPPORTED: bool = true;

/// The RFCOMM channel of the SPP link: channel 1, the SPP default.
pub(super) const CHANNEL: u8 = 1;
/// How long to scan for classic devices before giving up on finding a name.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) const SCAN_WINDOW: Duration = Duration::from_secs(5);
/// How long an open by address waits for the host stack to learn the device's
/// name.
pub(super) const NAME_WINDOW: Duration = Duration::from_secs(2);
/// How long a connection attempt may take before it is abandoned.
pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How often an open looks at its stop flag.
pub(super) const STOP_POLL: Duration = Duration::from_millis(50);
/// How long one write may block before it is treated as a lost link.
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// The byte stream a platform backend drives. The shared transport owns the
/// runtime that blocks each I/O call.
pub(super) trait SppStream: Send {
    fn write(&self, rt: &tokio::runtime::Runtime, data: &[u8]) -> Result<()>;
    fn read_timeout(
        &self,
        rt: &tokio::runtime::Runtime,
        buf: &mut [u8],
        timeout_ms: i32,
    ) -> Result<usize>;
}

/// A connected classic Bluetooth serial link.
pub(crate) struct Spp {
    stream: Box<dyn SppStream>,
    /// What `--adapter` takes to reopen this link: its Bluetooth address.
    selector: String,
    /// The name the device goes by, as the host stack knows it.
    advertised_name: Option<String>,
    /// How many devices matched the asked-for name equally well.
    tied: usize,
    /// Drives every socket call. Last, so it outlives the stream.
    rt: tokio::runtime::Runtime,
}

impl Spp {
    pub(super) fn new(
        stream: Box<dyn SppStream>,
        rt: tokio::runtime::Runtime,
        selector: String,
        advertised_name: Option<String>,
        tied: usize,
    ) -> Self {
        Self {
            stream,
            selector,
            advertised_name,
            tied,
            rt,
        }
    }
}

impl Transport for Spp {
    fn write(&self, data: &[u8]) -> Result<()> {
        trace!("SPP TX ({} bytes): {data:02X?}", data.len());
        self.stream.write(&self.rt, data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> Result<usize> {
        let n = self.stream.read_timeout(&self.rt, buf, timeout_ms)?;
        if n > 0 {
            trace!("SPP RX ({n} bytes): {:02X?}", &buf[..n]);
        }
        Ok(n)
    }

    fn set_baud(&self, baud: u32) -> Result<()> {
        // RFCOMM has no line rate to set: the meter's Bluetooth module sets
        // its own UART rate.
        debug!("Bluetooth SPP: ignoring a request for {baud} baud");
        Ok(())
    }

    fn transport_info(&self) -> Result<Option<String>> {
        let name = self.advertised_name.as_deref().unwrap_or("unnamed device");
        Ok(Some(format!(
            "{name} ({})\nRFCOMM channel {CHANNEL}",
            self.selector
        )))
    }

    fn transport_status(&self) -> Result<Option<String>> {
        Ok(Some(format!("RFCOMM channel {CHANNEL}")))
    }

    fn transport_name(&self) -> &'static str {
        NAME
    }

    fn link(&self) -> Option<Link> {
        Some(Link::Bluetooth)
    }

    fn bluetooth_selector(&self) -> Option<&str> {
        Some(&self.selector)
    }

    fn tied_peers(&self) -> Option<usize> {
        (self.tied > 1).then_some(self.tied)
    }

    fn advertised_name(&self) -> Option<&str> {
        self.advertised_name.as_deref()
    }
}

/// Run `work` unless `stop` is set first; dropping the future abandons the
/// scan or connect in flight.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) async fn cancellable<F, T>(stop: Option<&AtomicBool>, work: F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    let Some(stop) = stop else {
        return work.await;
    };
    if stop.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let work = Box::pin(work);
    let watching = Box::pin(async {
        while !stop.load(Ordering::Relaxed) {
            tokio::time::sleep(STOP_POLL).await;
        }
    });
    match futures::future::select(work, watching).await {
        futures::future::Either::Left((result, _)) => result,
        futures::future::Either::Right(((), _)) => {
            debug!("Bluetooth SPP: open called off");
            Err(Error::Cancelled)
        }
    }
}

/// The name prefix a peer matches among `names`, if any.
pub(super) fn matching_name<'a>(names: &[&str], name: Option<&'a str>) -> Option<&'a str> {
    let name = name?;
    names
        .iter()
        .any(|prefix| name_matches(prefix, name))
        .then_some(name)
}

/// How many of the sorted peers share the best standing.
pub(super) fn tied_peers<T>(peers: &[T], standing: impl Fn(&T) -> u8) -> usize {
    peers.first().map_or(0, |best| {
        let best = standing(best);
        peers.iter().filter(|p| standing(p) == best).count()
    })
}

/// A peripheral name made safe for a terminal, as the BLE listing does.
pub(super) fn printable(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// Nothing answered: the peer `selector` named, or with none, any peer.
pub(super) fn not_found(selector: Option<&str>) -> Error {
    match selector {
        Some(selector) => Error::AdapterNotFound(selector.to_string()),
        None => Error::NoTransportFound {
            cables: Vec::new(),
            bluetooth_searched: true,
        },
    }
}

/// Parse a colon-separated Bluetooth address into the 48-bit value Windows
/// Bluetooth APIs use.
#[cfg(any(target_os = "windows", test))]
pub(super) fn parse_address(selector: &str) -> Option<u64> {
    if !crate::transport::is_bd_addr(selector) {
        return None;
    }
    selector.split(':').try_fold(0u64, |address, part| {
        u64::from_str_radix(part, 16)
            .ok()
            .map(|byte| (address << 8) | byte)
    })
}

/// Format a 48-bit Bluetooth address as `XX:XX:XX:XX:XX:XX`.
#[cfg(any(target_os = "windows", test))]
pub(super) fn format_address(address: u64) -> String {
    let b = address.to_be_bytes();
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        b[2], b[3], b[4], b[5], b[6], b[7]
    )
}

pub(super) fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| {
            Error::from(BluetoothIssue::Runtime {
                detail: e.to_string(),
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct MockState {
        written: Vec<u8>,
        reads: VecDeque<Vec<u8>>,
        closed: bool,
    }

    struct MockStream {
        state: Arc<Mutex<MockState>>,
    }

    impl SppStream for MockStream {
        fn write(&self, _rt: &tokio::runtime::Runtime, data: &[u8]) -> Result<()> {
            let mut state = self.state.lock().unwrap();
            if state.closed {
                return Err(Error::LinkLost);
            }
            state.written.extend_from_slice(data);
            Ok(())
        }

        fn read_timeout(
            &self,
            _rt: &tokio::runtime::Runtime,
            buf: &mut [u8],
            _timeout_ms: i32,
        ) -> Result<usize> {
            let mut state = self.state.lock().unwrap();
            if state.closed {
                return Err(Error::LinkLost);
            }
            let Some(chunk) = state.reads.pop_front() else {
                return Ok(0);
            };
            let n = chunk.len().min(buf.len());
            buf[..n].copy_from_slice(&chunk[..n]);
            Ok(n)
        }
    }

    fn mock_spp() -> (Spp, Arc<Mutex<MockState>>) {
        let state = Arc::new(Mutex::new(MockState::default()));
        let spp = Spp::new(
            Box::new(MockStream {
                state: state.clone(),
            }),
            runtime().unwrap(),
            "12:34:56:78:9A:BC".into(),
            Some("SPP-1-SERIAL".into()),
            1,
        );
        (spp, state)
    }

    #[test]
    fn matching_name_takes_the_prefixes_and_ignores_other_names() {
        let names = &["SPP-*-SERIAL"];
        assert_eq!(
            matching_name(names, Some("SPP-0-SERIAL")),
            Some("SPP-0-SERIAL")
        );
        assert_eq!(
            matching_name(names, Some("spp-1-serial")),
            Some("spp-1-serial")
        );
        assert!(matching_name(names, Some("OTHER")).is_none());
        assert!(matching_name(names, None).is_none());
    }

    #[test]
    fn bluetooth_addresses_parse_and_format_both_ways() {
        assert_eq!(parse_address("12:34:56:78:9A:BC"), Some(0x123456789ABC));
        assert_eq!(parse_address("12:34:56:78:9a:bc"), Some(0x123456789ABC));
        assert_eq!(format_address(0x123456789ABC), "12:34:56:78:9A:BC");
        assert_eq!(parse_address("12-34-56-78-9A-BC"), None);
        assert_eq!(parse_address("12:34:56:78:9A"), None);
    }

    #[test]
    fn the_transport_reports_its_link_and_selector() {
        let (spp, _state) = mock_spp();
        assert_eq!(spp.transport_name(), NAME);
        assert_eq!(spp.link(), Some(Link::Bluetooth));
        assert_eq!(spp.bluetooth_selector(), Some("12:34:56:78:9A:BC"));
        assert_eq!(spp.advertised_name(), Some("SPP-1-SERIAL"));
        assert_eq!(spp.tied_peers(), None);
        let info = spp.transport_info().unwrap().unwrap();
        assert!(info.contains("SPP-1-SERIAL"));
        assert!(info.contains("12:34:56:78:9A:BC"));
        assert!(info.contains("RFCOMM channel 1"));
        assert_eq!(
            spp.transport_status().unwrap().as_deref(),
            Some("RFCOMM channel 1")
        );
    }

    #[test]
    fn writes_and_reads_bytes_over_the_link() {
        let (spp, state) = mock_spp();
        state.lock().unwrap().reads.push_back(b"ok\n".to_vec());
        spp.write(b"*IDN?\n").unwrap();
        assert_eq!(state.lock().unwrap().written, b"*IDN?\n");
        let mut buf = [0u8; 8];
        assert_eq!(spp.read_timeout(&mut buf, 100).unwrap(), 3);
        assert_eq!(&buf[..3], b"ok\n");
        assert_eq!(spp.read_timeout(&mut buf, 10).unwrap(), 0);
        state.lock().unwrap().closed = true;
        assert!(matches!(
            spp.read_timeout(&mut buf, 100),
            Err(Error::LinkLost)
        ));
        assert!(matches!(spp.write(b"x"), Err(Error::LinkLost)));
    }
}
