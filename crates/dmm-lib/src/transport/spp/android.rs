//! Classic Bluetooth SPP/RFCOMM on Android through the Java Bluetooth APIs.
//!
//! Android exposes classic discovery and RFCOMM only to Java, so this backend
//! drives the [`SppHost`] the application registers in `crates/dmm-android`:
//! the host scans and opens sockets, and this module keeps the shared peer
//! matching, error wording and stream wrapper. Android has no public classic
//! "connected" state, so peers rank as heard or bonded-only.

use super::{
    CONNECT_TIMEOUT, NAME, NAME_WINDOW, STOP_POLL, Spp, SppStream, WRITE_TIMEOUT, matching_name,
    not_found, printable, runtime, tied_peers,
};
use crate::error::{BluetoothIssue, Error, Result};
use crate::transport::spp_host::{SppHost, SppHostIssue, SppHostPeer, host};
use crate::transport::{Transport, is_address_alias, is_bd_addr};
use crate::{BluetoothListing, DeviceInfo};
use log::{debug, info};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

/// Android's classic inquiry can answer near the end of an inquiry cycle, and
/// only then resolves the peer's name; give it a full cycle. An open by name
/// breaks as soon as a matching peer is heard, while a listing waits it out.
const SCAN_WINDOW: Duration = Duration::from_secs(10);

/// What the open found, before the runtime is moved into the transport.
struct Opened {
    handle: i64,
    selector: String,
    advertised_name: Option<String>,
    tied: usize,
}

/// One classic Bluetooth peer Android knows about, with what decides
/// whether the open takes it.
struct Peer {
    address: String,
    name: Option<String>,
    heard: bool,
}

impl Peer {
    fn selector(&self) -> String {
        self.address.clone()
    }

    /// Best first: heard in our scan, then only known to Android (bonded).
    fn standing(&self) -> u8 {
        if self.heard { 1 } else { 2 }
    }

    fn from_host(peer: SppHostPeer) -> Option<Self> {
        if !is_bd_addr(&peer.address) {
            return None;
        }
        let name = peer.name.and_then(|name| clean_name(&name));
        Some(Self {
            address: peer.address.to_ascii_uppercase(),
            name,
            heard: peer.heard,
        })
    }
}

fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || is_address_alias(name) || is_bd_addr(name) {
        None
    } else {
        Some(printable(name))
    }
}

fn issue_error(issue: SppHostIssue) -> Error {
    match issue {
        SppHostIssue::NoAdapter => BluetoothIssue::NoAdapter.into(),
        SppHostIssue::PoweredOff => BluetoothIssue::PoweredOff.into(),
        SppHostIssue::LocationOff => BluetoothIssue::Stack(LOCATION_OFF.to_string()).into(),
        SppHostIssue::Failed(detail) => BluetoothIssue::Stack(detail).into(),
    }
}

/// Android 11 and older only discover nearby classic devices while Location
/// services are on; bonded peers remain reachable.
const LOCATION_OFF: &str = "Location is off, so Android cannot discover nearby Bluetooth \
                            devices; turn on Location to find the meter, or pair it first";

/// Android has one discovery at a time; a listing and an open run on
/// different threads, and two scans would cancel each other.
static SCAN: Mutex<()> = Mutex::new(());

/// Take the scan lock, honoring a caller's stop flag while waiting.
fn lock_scan(stop: Option<&AtomicBool>) -> Result<MutexGuard<'static, ()>> {
    loop {
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            return Err(Error::Cancelled);
        }
        match SCAN.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => thread::sleep(STOP_POLL),
        }
    }
}

/// The Java side's host, or the error an open without one reports.
fn host_or_unavailable() -> Result<&'static dyn SppHost> {
    host().ok_or_else(|| {
        BluetoothIssue::Stack("Bluetooth SPP is unavailable on this Android build".into()).into()
    })
}

/// Whether Android's cached SDP records list `selector` (a Bluetooth
/// address) as a classic Serial Port Profile device. False when the address
/// is not one, no host is registered, or Android has not learned the UUIDs.
pub(crate) fn advertises_spp(selector: &str) -> bool {
    if !is_bd_addr(selector) {
        return false;
    }
    host().is_some_and(|host| host.advertises_spp(&selector.to_ascii_uppercase()))
}

/// Open the first peer in range whose name `names` takes, unless `stop` calls
/// it off.
pub(crate) fn open_first(
    names: &[&'static str],
    stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    if names.is_empty() {
        return Err(not_found(None));
    }
    let host = host_or_unavailable()?;
    let Opened {
        handle,
        selector,
        advertised_name,
        tied,
    } = open_first_with(host, names, stop)?;
    info!(
        "connected to {} over Bluetooth SPP ({selector})",
        advertised_name.as_deref().unwrap_or("unnamed device")
    );
    Ok(Box::new(Spp::new(
        Box::new(AndroidStream::new(handle)),
        runtime()?,
        selector,
        advertised_name,
        tied,
    )))
}

/// Open the classic peer at `selector` (a Bluetooth address), whatever its
/// name, unless `stop` calls it off.
pub(crate) fn open_selected(
    selector: &str,
    stop: Option<&AtomicBool>,
) -> Result<Box<dyn Transport>> {
    if !is_bd_addr(selector) {
        return Err(Error::AdapterNotFound(selector.to_string()));
    }
    let host = host_or_unavailable()?;
    let Opened {
        handle,
        selector,
        advertised_name,
        tied,
    } = open_selected_with(host, &selector.to_ascii_uppercase(), stop)?;
    info!(
        "connected to {} over Bluetooth SPP ({selector})",
        advertised_name.as_deref().unwrap_or("unnamed device")
    );
    Ok(Box::new(Spp::new(
        Box::new(AndroidStream::new(handle)),
        runtime()?,
        selector,
        advertised_name,
        tied,
    )))
}

/// The classic Bluetooth peers in range whose names `names` takes, for the
/// GUI's Bluetooth device picker and detection.
pub(crate) fn list(names: &[&'static str]) -> Result<BluetoothListing> {
    if names.is_empty() {
        return Ok(BluetoothListing::default());
    }
    let Some(host) = host() else {
        return Ok(BluetoothListing::default());
    };
    let peers = discover_with(host, names, None, true)?;
    Ok(listing(peers))
}

/// Turn the matched peers into the listing the apps show; bonded-only peers
/// carry `not_heard`.
fn listing(peers: Vec<Peer>) -> BluetoothListing {
    BluetoothListing {
        devices: peers
            .into_iter()
            .map(|peer| DeviceInfo {
                not_heard: peer.standing() == 2,
                path: peer.selector(),
                product: peer.name,
                serial: None,
                transport: NAME,
            })
            .collect(),
        unrecognised: Vec::new(),
    }
}

fn open_first_with(
    host: &dyn SppHost,
    names: &[&'static str],
    stop: Option<&AtomicBool>,
) -> Result<Opened> {
    let mut peers = discover_with(host, names, stop, false)?;
    let tied = tied_peers(&peers, Peer::standing);
    if tied > 1 {
        info!("{tied} Bluetooth SPP devices match equally well; it took the first it found.");
    }
    let Some(peer) = peers.drain(..).next() else {
        return Err(not_found(None));
    };
    let handle = connect_with(host, &peer.address, stop)?;
    Ok(Opened {
        handle,
        selector: peer.selector(),
        advertised_name: peer.name,
        tied,
    })
}

fn open_selected_with(
    host: &dyn SppHost,
    address: &str,
    stop: Option<&AtomicBool>,
) -> Result<Opened> {
    host.preflight().map_err(issue_error)?;
    let mut name = host.name_at(address).and_then(|name| clean_name(&name));
    let handle = connect_with(host, address, stop)?;
    if name.is_none() {
        match discover_name(host, address, stop) {
            Ok(found) => name = found,
            Err(err) => {
                host.close(handle);
                return Err(err);
            }
        }
    }
    Ok(Opened {
        handle,
        selector: address.to_string(),
        advertised_name: name,
        tied: 1,
    })
}

/// Find the peers whose names `names` takes: bonded peers Android knows,
/// plus those a five-second discovery hears. A scan that cannot start still
/// leaves bonded peers usable; with none, its error is reported.
fn discover_with(
    host: &dyn SppHost,
    names: &[&'static str],
    stop: Option<&AtomicBool>,
    wait_full: bool,
) -> Result<Vec<Peer>> {
    let _scan = lock_scan(stop)?;
    host.preflight().map_err(issue_error)?;
    let scan_error = host.scan_start().err();
    let mut matching = Vec::new();
    if scan_error.is_none() {
        let window = if cfg!(test) {
            Duration::from_millis(20)
        } else {
            SCAN_WINDOW
        };
        let deadline = Instant::now() + window;
        loop {
            if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                host.scan_stop();
                return Err(Error::Cancelled);
            }
            if !wait_full {
                matching = host
                    .scan_peers()
                    .into_iter()
                    .filter_map(Peer::from_host)
                    .filter(|peer| matching_name(names, peer.name.as_deref()).is_some())
                    .collect();
                if !matching.is_empty() {
                    break;
                }
            }
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            thread::sleep((deadline - now).min(STOP_POLL));
        }
    }
    host.scan_stop();
    let mut peers: Vec<Peer> = if matching.is_empty() {
        host.scan_peers()
            .into_iter()
            .filter_map(Peer::from_host)
            .filter(|peer| matching_name(names, peer.name.as_deref()).is_some())
            .collect()
    } else {
        matching
    };
    debug!(
        "Bluetooth SPP: scan found {:?}",
        peers
            .iter()
            .map(|p| (&p.address, &p.name, p.heard))
            .collect::<Vec<_>>()
    );
    peers.sort_by_key(Peer::standing);
    match scan_error {
        None => Ok(peers),
        Some(issue) if peers.is_empty() => Err(issue_error(issue)),
        Some(issue) => {
            debug!("Bluetooth SPP: scan failed, using known devices: {issue:?}");
            Ok(peers)
        }
    }
}

/// A short discovery for the device's name when Android knew none.
fn discover_name(
    host: &dyn SppHost,
    address: &str,
    stop: Option<&AtomicBool>,
) -> Result<Option<String>> {
    let _scan = lock_scan(stop)?;
    if host.scan_start().is_err() {
        host.scan_stop();
        return Ok(None);
    }
    let deadline = Instant::now() + NAME_WINDOW;
    let mut name = None;
    loop {
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            host.scan_stop();
            return Err(Error::Cancelled);
        }
        if let Some(peer) = host
            .scan_peers()
            .into_iter()
            .filter_map(Peer::from_host)
            .find(|peer| peer.address.eq_ignore_ascii_case(address))
            && peer.name.is_some()
        {
            name = peer.name;
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        thread::sleep((deadline - now).min(STOP_POLL));
    }
    host.scan_stop();
    Ok(name)
}

/// Start the RFCOMM connection and wait for it, cancelling on `stop` or the
/// shared connect timeout.
fn connect_with(host: &dyn SppHost, address: &str, stop: Option<&AtomicBool>) -> Result<i64> {
    let handle = host.open_start(address).map_err(issue_error)?;
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            host.close(handle);
            return Err(Error::Cancelled);
        }
        match host.open_state(handle) {
            Some(Ok(())) => return Ok(handle),
            Some(Err(issue)) => {
                host.close(handle);
                return Err(issue_error(issue));
            }
            None => {}
        }
        let now = Instant::now();
        if now >= deadline {
            host.close(handle);
            return Err(BluetoothIssue::Stack(format!("connecting to {address} timed out")).into());
        }
        thread::sleep((deadline - now).min(STOP_POLL));
    }
}

/// The connected Java RFCOMM socket as the transport's byte stream.
struct AndroidStream {
    handle: i64,
}

impl AndroidStream {
    fn new(handle: i64) -> Self {
        Self { handle }
    }
}

impl SppStream for AndroidStream {
    fn write(&self, _rt: &tokio::runtime::Runtime, data: &[u8]) -> Result<()> {
        let Some(host) = host() else {
            return Err(Error::LinkLost);
        };
        let timeout = WRITE_TIMEOUT.as_millis().min(i32::MAX as u128) as i32;
        match host.write(self.handle, data, timeout) {
            Ok(()) => Ok(()),
            Err(e) => {
                debug!("Bluetooth SPP: write failed: {e}");
                Err(Error::LinkLost)
            }
        }
    }

    fn read_timeout(
        &self,
        _rt: &tokio::runtime::Runtime,
        buf: &mut [u8],
        timeout_ms: i32,
    ) -> Result<usize> {
        let Some(host) = host() else {
            return Err(Error::LinkLost);
        };
        match host.read(self.handle, timeout_ms, buf) {
            Ok(n) => Ok(n),
            Err(e) => {
                debug!("Bluetooth SPP: read failed: {e}");
                Err(Error::LinkLost)
            }
        }
    }
}

impl Drop for AndroidStream {
    fn drop(&mut self) {
        if let Some(host) = host() {
            host.close(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockHost {
        issue: Mutex<Option<SppHostIssue>>,
        peers: Mutex<Vec<SppHostPeer>>,
        scanned: Mutex<usize>,
        opened: Mutex<bool>,
        closed: Mutex<bool>,
        name: Mutex<Option<String>>,
    }

    impl MockHost {
        fn failing(issue: SppHostIssue, peers: Vec<SppHostPeer>) -> Self {
            Self {
                issue: Mutex::new(Some(issue)),
                peers: Mutex::new(peers),
                ..Self::default()
            }
        }
    }

    impl SppHost for MockHost {
        fn preflight(&self) -> std::result::Result<(), SppHostIssue> {
            Ok(())
        }
        fn scan_start(&self) -> std::result::Result<(), SppHostIssue> {
            *self.scanned.lock().unwrap() += 1;
            match self.issue.lock().unwrap().clone() {
                Some(issue) => Err(issue),
                None => Ok(()),
            }
        }
        fn scan_peers(&self) -> Vec<SppHostPeer> {
            self.peers.lock().unwrap().clone()
        }
        fn scan_stop(&self) {}
        fn name_at(&self, _address: &str) -> Option<String> {
            self.name.lock().unwrap().clone()
        }
        fn advertises_spp(&self, _address: &str) -> bool {
            false
        }
        fn open_start(&self, _address: &str) -> std::result::Result<i64, SppHostIssue> {
            *self.opened.lock().unwrap() = true;
            Ok(7)
        }
        fn open_state(&self, _handle: i64) -> Option<std::result::Result<(), SppHostIssue>> {
            Some(Ok(()))
        }
        fn write(
            &self,
            _handle: i64,
            _data: &[u8],
            _timeout_ms: i32,
        ) -> std::result::Result<(), String> {
            Ok(())
        }
        fn read(
            &self,
            _handle: i64,
            _timeout_ms: i32,
            _buf: &mut [u8],
        ) -> std::result::Result<usize, String> {
            Ok(0)
        }
        fn close(&self, _handle: i64) {
            *self.closed.lock().unwrap() = true;
        }
    }

    fn peer(address: &str, name: &str, heard: bool) -> SppHostPeer {
        SppHostPeer {
            address: address.into(),
            name: Some(name.into()),
            heard,
        }
    }

    #[test]
    fn heard_peers_rank_before_bonded_ones() {
        let host = MockHost {
            peers: Mutex::new(vec![
                peer("12:34:56:78:9A:BC", "C-0-ATK-DM40-CALI", false),
                peer("12:34:56:78:9A:BD", "C-1-ATK-DM40-CALI", true),
            ]),
            ..MockHost::default()
        };
        let found = discover_with(
            &host,
            &["C-*-ATK-DM40-CALI"],
            Some(&AtomicBool::new(false)),
            true,
        )
        .unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].address, "12:34:56:78:9A:BD");
        assert_eq!(found[0].standing(), 1);
        assert_eq!(found[1].address, "12:34:56:78:9A:BC");
        assert_eq!(found[1].standing(), 2);
    }

    #[test]
    fn a_location_off_scan_keeps_bonded_peers_and_reports_when_there_are_none() {
        let peers = vec![peer("12:34:56:78:9A:BC", "C-0-ATK-DM40-CALI", false)];
        let host = MockHost::failing(SppHostIssue::LocationOff, peers);
        let found = discover_with(&host, &["C-*-ATK-DM40-CALI"], None, true).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].standing(), 2);

        let empty = MockHost::failing(SppHostIssue::LocationOff, Vec::new());
        let err = discover_with(&empty, &["C-*-ATK-DM40-CALI"], None, true)
            .err()
            .unwrap();
        assert!(
            matches!(err, Error::Bluetooth(BluetoothIssue::Stack(text)) if text.contains("Location"))
        );
    }

    #[test]
    fn stop_cancels_a_scan() {
        let host = MockHost::default();
        let err = discover_with(
            &host,
            &["C-*-ATK-DM40-CALI"],
            Some(&AtomicBool::new(true)),
            true,
        )
        .err()
        .unwrap();
        assert!(matches!(err, Error::Cancelled));
    }

    #[test]
    fn opening_by_name_picks_the_best_peer_and_closes_on_a_failed_open() {
        let host = MockHost {
            peers: Mutex::new(vec![peer("12:34:56:78:9A:BC", "C-0-ATK-DM40-CALI", true)]),
            ..MockHost::default()
        };
        let opened = open_first_with(&host, &["C-*-ATK-DM40-CALI"], None).unwrap();
        assert_eq!(opened.handle, 7);
        assert_eq!(opened.selector, "12:34:56:78:9A:BC");
        assert_eq!(opened.advertised_name.as_deref(), Some("C-0-ATK-DM40-CALI"));
        assert!(!*host.closed.lock().unwrap());

        let failing = MockHost::default();
        let err = open_first_with(&failing, &["C-*-ATK-DM40-CALI"], None)
            .err()
            .unwrap();
        assert!(matches!(err, Error::NoTransportFound { .. }));
    }

    #[test]
    fn opening_by_address_uses_the_known_name_and_parses_issues() {
        let host = MockHost {
            name: Mutex::new(Some("C-0-ATK-DM40-CALI".into())),
            ..MockHost::default()
        };
        let opened = open_selected_with(&host, "12:34:56:78:9A:BC", None).unwrap();
        assert_eq!(opened.handle, 7);
        assert_eq!(opened.advertised_name.as_deref(), Some("C-0-ATK-DM40-CALI"));
        assert!(matches!(
            issue_error(SppHostIssue::PoweredOff),
            Error::Bluetooth(BluetoothIssue::PoweredOff)
        ));
        assert!(matches!(
            issue_error(SppHostIssue::Failed("need permission".into())),
            Error::Bluetooth(BluetoothIssue::Stack(message)) if message == "need permission"
        ));
    }

    #[test]
    fn bonded_only_peers_are_listed_not_heard() {
        let listed = listing(vec![
            Peer {
                address: "12:34:56:78:9A:BC".into(),
                name: Some("C-0-ATK-DM40-CALI".into()),
                heard: false,
            },
            Peer {
                address: "12:34:56:78:9A:BD".into(),
                name: Some("C-1-ATK-DM40-CALI".into()),
                heard: true,
            },
        ]);
        assert_eq!(listed.devices.len(), 2);
        assert!(listed.devices[0].not_heard);
        assert_eq!(listed.devices[0].path, "12:34:56:78:9A:BC");
        assert_eq!(listed.devices[0].transport, NAME);
        assert!(!listed.devices[1].not_heard);
    }

    #[test]
    fn names_that_are_addresses_are_not_names() {
        assert!(clean_name("").is_none());
        assert!(clean_name("12:34:56:78:9A:BC").is_none());
        assert!(clean_name("12-34-56-78-9A-BC").is_none());
        assert_eq!(
            clean_name(" C-0-ATK-DM40-CALI ").as_deref(),
            Some("C-0-ATK-DM40-CALI")
        );
    }
}
