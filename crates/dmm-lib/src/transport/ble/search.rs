//! Finding a Bluetooth peer: the devices the host knows, a scan, and which
//! of them the caller takes.

use super::issc::ADAPTER_NAME_PREFIX;
use super::{SCAN_POLL, SCAN_WINDOW, stack_error};
use crate::error::Result;
use crate::transport::{Advert, BluetoothPeers, advert_matches, is_address_alias, name_matches};
use btleplug::api::{Central, Peripheral as _, RetrievePeripheralsOptions, ScanFilter};
use btleplug::platform::{Adapter, Peripheral};
use log::{debug, info};

/// A peripheral the adapter knows about, with what the platform says about it.
pub(super) struct Candidate {
    pub(super) peripheral: Peripheral,
    /// Platform identifier: a D-Bus path on Linux, a UUID on macOS.
    id: String,
    /// Bluetooth address, empty where the platform exposes none (macOS).
    address: String,
    /// The name to show: the host's alias for the device where it has one.
    pub(super) name: Option<String>,
    /// The name the search took the peer by, for the registry to look up
    /// (`name_matches`); for a peer picked by address, the name it
    /// advertises, else [`Candidate::name`].
    pub(super) taken_by: Option<String>,
    /// What it advertised beside its name ([`advertisement`]), as the
    /// search saw it, before any connect: `None` when the platform had
    /// nothing on it.
    pub(super) advertising: Option<String>,
    /// The registry advertisement the peer carries ([`advert_taken`]): for
    /// a peer the search took by it, or one an address names that the
    /// platform lists with it; `None` for an address it does not list.
    pub(super) advert: Option<&'static Advert>,
    /// How sure we are that it can answer, which orders the candidates.
    pub(super) standing: Standing,
    /// For the one an open takes, how many matched as well as it did: 1
    /// when it stood alone.
    pub(super) tied: usize,
}

impl Candidate {
    /// What `list` prints and `--adapter` takes: the address where there is
    /// one, otherwise the platform's own identifier.
    pub(super) fn selector(&self) -> String {
        if self.address.is_empty() {
            self.id.clone()
        } else {
            self.address.clone()
        }
    }

    /// The name to show, falling back to the selector for a peer that
    /// advertised none.
    pub(super) fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.selector())
    }
}

/// Why a candidate is worth trying, best first: the derived order is the
/// order candidates are tried and listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Standing {
    /// Connected to this host: usable at once, no scan.
    Connected,
    /// Heard advertising during our scan, so awake.
    Heard,
    /// Only in the platform's list of known devices — paired, or on BlueZ
    /// any device it still caches. It may be asleep (research doc §4), or
    /// awake and missed by the scan (§4 again): only a connect tells.
    Known,
}

/// Which peers a search is after.
#[derive(Clone, Copy)]
pub(super) enum Target<'a> {
    /// The one at this address or platform id, whatever its name.
    At(&'a str),
    /// Any whose name or advertisement the caller takes.
    Named(&'a BluetoothPeers),
}

impl<'a> Target<'a> {
    /// The address or platform id named, if one was.
    pub(super) fn selector(self) -> Option<&'a str> {
        match self {
            Target::At(selector) => Some(selector),
            Target::Named(_) => None,
        }
    }
}

/// How many matches a search wants back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Match {
    /// The best match, for opening (see [`search`]). Only that one is tried.
    First,
    /// Everything that matched, for listing.
    All,
}

/// What a search found.
pub(super) struct Found {
    /// The peers the caller takes, in [`Standing`] order.
    pub(super) candidates: Vec<Candidate>,
    /// The named devices our scan heard that the caller does not take,
    /// strongest signal first: a meter going by a name no entry lists is
    /// among them. Empty unless asked for, and for a search by address.
    pub(super) unrecognised: Vec<Unrecognised>,
}

/// A named device the scan heard that no name the caller takes matches.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Unrecognised {
    /// What `--adapter` takes to open it: see [`Candidate::selector`].
    pub(super) selector: String,
    /// Its name, safe to print.
    pub(super) name: String,
    /// Signal strength in dBm, which orders the list.
    rssi: i16,
}

/// How many unrecognised devices a listing carries. An office has dozens in
/// range; the meter on the bench is among the strongest.
const UNRECOGNISED_LIMIT: usize = 20;

/// Look for peers: the ones this host already knows, then a scan.
///
/// With no address named, a peer the caller takes is picked in [`Standing`]
/// order: one connected to this host, found without a scan; else the first
/// heard advertising during the scan; else a known one that was not heard,
/// tried by address. That last step is there because the scan misses awake adapters:
/// btleplug's BlueZ backend scans with BR/EDR and LE interleaved and offers
/// no LE-only mode, and in that mode BlueZ rarely hears our adapter, while a
/// connect by address listens on LE alone and reaches it (research doc §4).
/// An adapter that really is asleep costs one bounded connect.
///
/// An address the user named is taken from the known devices or the scan,
/// whatever its standing, since they asked for that one.
pub(super) async fn search(
    adapter: &Adapter,
    target: Target<'_>,
    want: Match,
    others: bool,
) -> Result<Found> {
    // A signal strength in this list is another program's discovery, not
    // ours, so only a connection lifts a known device above `Known`.
    let (known, _) = usable(known_peripherals(adapter).await, target, false, false).await;
    // Opening stops here when the known list already settles it: a connected
    // peer, or the named one. Listing scans regardless, so a peer
    // advertising in range shows up beside the known ones.
    let settled = |found: &[Candidate]| match target {
        Target::At(_) => !found.is_empty(),
        Target::Named(_) => found.iter().any(|c| c.standing < Standing::Known),
    };
    if want == Match::First && settled(&known) {
        return Ok(Found {
            candidates: keep_matches(known, want),
            unrecognised: Vec::new(),
        });
    }

    debug!("Bluetooth: scanning for {SCAN_WINDOW:?}");
    adapter
        .start_scan(ScanFilter::default())
        .await
        .map_err(scan_error)?;
    let deadline = tokio::time::Instant::now() + SCAN_WINDOW;
    let (scanned, unrecognised) = loop {
        tokio::time::sleep(SCAN_POLL).await;
        // Read while the scan runs: the signal strength that says a device
        // was heard is gone once it stops.
        let seen = adapter.peripherals().await.unwrap_or_default();
        // Each poll reads every device the stack has heard so far, so the
        // last one holds them all.
        let (scanned, unrecognised) = usable(seen, target, true, others).await;
        // `All` keeps scanning to the end of the window: a second peer
        // that answers late still belongs in the list.
        if (want == Match::First && settled(&scanned)) || tokio::time::Instant::now() >= deadline {
            break (scanned, unrecognised);
        }
    };
    // The scan is the host's, not ours: leave it off however the search went.
    if let Err(e) = adapter.stop_scan().await {
        debug!("Bluetooth: could not stop the scan: {e}");
    }
    // A backend whose scan results do not include its known devices would
    // otherwise drop the known ones; one that lists a device in both keeps
    // its better standing.
    let mut all = known;
    for c in scanned {
        match all.iter_mut().find(|k| k.id == c.id) {
            Some(k) if c.standing < k.standing => *k = c,
            Some(_) => {}
            None => all.push(c),
        }
    }
    Ok(Found {
        candidates: keep_matches(all, want),
        unrecognised: strongest(unrecognised),
    })
}

/// Why a scan could not start. Android's backend reports no adapter state
/// (`central` in `mod.rs`), and its scan fails with "no adapter" when the
/// radio is switched off: an Android device that runs this has a radio.
fn scan_error(e: btleplug::Error) -> crate::error::Error {
    if cfg!(target_os = "android") && matches!(e, btleplug::Error::NoAdapterAvailable) {
        return crate::error::BluetoothIssue::PoweredOff.into();
    }
    stack_error(e)
}

/// The peripherals the platform already knows about, with no scan.
///
/// On BlueZ that is every device the daemon caches: paired ones, and for
/// about half a minute any other it heard. btleplug does not pass BlueZ's
/// `Paired` property on, so a cached peer counts as known by name alone;
/// an unpaired one is only cached shortly after it was heard, when it is
/// likely awake anyway. CoreBluetooth has no list without identifiers to
/// look up, and WinRT's is the connected devices, so on those the backend's
/// own cache — what this process's scan found — is what there is.
async fn known_peripherals(adapter: &Adapter) -> Vec<Peripheral> {
    let mut peripherals = match adapter
        .retrieve_peripherals(RetrievePeripheralsOptions::default())
        .await
    {
        Ok(found) => found,
        Err(e) => {
            debug!("Bluetooth: no known-peripheral list: {e}");
            Vec::new()
        }
    };
    if let Ok(cached) = adapter.peripherals().await {
        for p in cached {
            if !peripherals.iter().any(|seen| seen.id() == p.id()) {
                peripherals.push(p);
            }
        }
    }
    peripherals
}

/// A peripheral for the address `selector` names, made without having heard
/// it, for when neither the known devices nor the scan had it.
///
/// Windows only. There the known list is just the connected devices, so an
/// adapter the scan missed would be out of reach; WinRT builds a device from
/// a bare address, and a connect makes Windows look for it itself. BlueZ
/// names a peripheral by a D-Bus path it only makes for a device it has
/// heard, and CoreBluetooth has no addresses.
#[cfg(windows)]
pub(super) async fn by_address(adapter: &Adapter, selector: Option<&str>) -> Option<Candidate> {
    let address = named_address(selector)?;
    let peripheral = match adapter
        .add_peripheral(&btleplug::platform::PeripheralId::from(address))
        .await
    {
        Ok(peripheral) => peripheral,
        Err(e) => {
            debug!("Bluetooth: cannot reach {address} by address: {e}");
            return None;
        }
    };
    info!("Bluetooth: {address} not heard, trying it by address");
    Some(Candidate {
        id: peripheral.id().to_string(),
        address: address.to_string(),
        name: None,
        taken_by: None,
        advertising: None,
        advert: None,
        standing: Standing::Known,
        tied: 1,
        peripheral,
    })
}

#[cfg(not(windows))]
pub(super) async fn by_address(_adapter: &Adapter, _selector: Option<&str>) -> Option<Candidate> {
    None
}

/// The Bluetooth address `selector` is, if it is one.
#[cfg(any(windows, test))]
fn named_address(selector: Option<&str>) -> Option<btleplug::api::BDAddr> {
    selector.filter(|s| is_bd_addr(s))?.parse().ok()
}

/// A candidate's standing from what the platform says about it. `heard` is
/// only believed from our own scan (`scanning`): BlueZ drops the RSSI of
/// every device when a discovery ends, so one read while scanning is ours —
/// except a paired device's, whose last RSSI BlueZ keeps, so a paired peer
/// switched off still counts as heard (UT-D07B spec §4).
fn standing(connected: bool, heard: bool, scanning: bool) -> Standing {
    if connected {
        Standing::Connected
    } else if heard && scanning {
        Standing::Heard
    } else {
        Standing::Known
    }
}

/// The peripherals the caller may use: the one an address names, or every
/// peer the caller takes by name or advertisement, each with its standing.
/// Beside them, the named devices a listing by name heard and did not take
/// ([`unrecognised`]), when the caller asked for them (`others`). `scanning`
/// says the peripherals are what our own scan is hearing, not the devices
/// the host already knew.
async fn usable(
    peripherals: Vec<Peripheral>,
    target: Target<'_>,
    scanning: bool,
    others: bool,
) -> (Vec<Candidate>, Vec<Unrecognised>) {
    let collect = scanning && others;
    let mut others = Vec::new();
    let mut usable = Vec::new();
    for peripheral in peripherals {
        let properties = peripheral.properties().await.ok().flatten();
        let address = peripheral.address();
        // CoreBluetooth has no addresses and reports an all-zero one.
        let address = if address == btleplug::api::BDAddr::default() {
            String::new()
        } else {
            address.to_string()
        };
        let id = peripheral.id().to_string();
        let name = properties.as_ref().and_then(|p| {
            p.local_name
                .clone()
                .or_else(|| p.advertisement_name.clone())
        });
        // The name the device advertises, which an alias does not change.
        let advertised_name = properties
            .as_ref()
            .and_then(|p| p.advertisement_name.clone());
        // What the platform kept of the advertisement. BlueZ keeps a known
        // peer's services and manufacturer data, so a known meter can still
        // be taken by them; a peripheral CoreBluetooth retrieves with no scan
        // carries no advertisement, so there only a heard one is.
        let advert = |adverts: &[&'static Advert]| {
            properties.as_ref().and_then(|p| {
                advert_taken(
                    adverts,
                    p.services.iter().map(|u| u.as_u128()),
                    &p.manufacturer_data,
                )
            })
        };
        let (wanted, taken_by, advert) = match target {
            // Looked up against every entry, so detection narrows to the
            // meter's family as it does for a name.
            Target::At(selector) => (
                matches_selector(selector, &id, &address),
                advertised_name.as_deref().or(name.as_deref()),
                advert(&crate::protocol::registry::adverts()),
            ),
            Target::Named(peers) => {
                let taken_by = takes(peers, name.as_deref(), advertised_name.as_deref());
                let advert = advert(&peers.adverts);
                (taken_by.is_some() || advert.is_some(), taken_by, advert)
            }
        };
        let taken_by = taken_by.map(str::to_string);
        let advertising = properties.as_ref().map(advertisement);
        // Every device the stack reports, kept or not: when a peer in range
        // is not found, this line says what the platform made of it, and
        // what it advertises tells an unnamed meter apart.
        debug!(
            "Bluetooth: saw {address:?} id {id:?} local name {:?} advertised {:?} \
             RSSI {:?}, advertising {}: {}",
            properties.as_ref().and_then(|p| p.local_name.as_deref()),
            advertised_name,
            properties.as_ref().and_then(|p| p.rssi),
            advertising.as_deref().unwrap_or("nothing known"),
            if wanted { "match" } else { "no match" }
        );
        if !wanted {
            let heard = properties.as_ref().and_then(|p| p.rssi);
            if matches!(target, Target::Named(_))
                && let Some(other) = unrecognised(
                    collect,
                    heard,
                    advertised_name.as_deref(),
                    name.as_deref(),
                    if address.is_empty() { &id } else { &address },
                )
            {
                others.push(other);
            }
            continue;
        }
        // Asked only of a device already picked: it costs the stack a round
        // trip per device.
        let connected = peripheral.is_connected().await.unwrap_or(false);
        let heard = properties.as_ref().is_some_and(|p| p.rssi.is_some());
        usable.push(Candidate {
            standing: standing(connected, heard, scanning),
            peripheral,
            id,
            address,
            // Printed by `list` and `info`: a radio neighbour chooses it.
            name: name.as_deref().map(printable),
            taken_by,
            advertising,
            advert,
            tied: 1,
        });
    }
    (usable, others)
}

/// What a device advertises beside its name, for a log or a report: the
/// services it lists, and whose manufacturer and service data it carries.
///
/// The services are the host's list for the device: BlueZ adds the ones it
/// found on a device it has connected to before, so a list from a first
/// scan is the one to design a match on.
///
/// The data's bytes are left out, only their count given: a maker may put
/// the device's address or a serial number there, and reports are posted in
/// public. A company identifier is the maker's, the same on every unit, and
/// with the service identifiers is what could tell a meter from its
/// neighbours when its name does not — unless the data is the device's own
/// address, as some modules send it, whose first two bytes then sit where
/// the identifier goes: that is said, and the bytes kept out.
pub(super) fn advertisement(properties: &btleplug::api::PeripheralProperties) -> String {
    let mut services: Vec<String> = properties.services.iter().map(short_uuid).collect();
    services.sort();
    let address = properties.address.into_inner();
    let mut manufacturer: Vec<Maker> = properties
        .manufacturer_data
        .iter()
        .map(|(company, data)| {
            if company.to_le_bytes() == address[..2] {
                Maker::OwnAddress {
                    whole: data.as_slice() == &address[2..],
                }
            } else {
                Maker::Company(*company, data.len())
            }
        })
        .collect();
    manufacturer.sort();
    let mut service_data: Vec<(String, usize)> = properties
        .service_data
        .iter()
        .map(|(uuid, data)| (short_uuid(uuid), data.len()))
        .collect();
    service_data.sort();
    advertisement_note(&services, &manufacturer, &service_data)
}

/// One piece of manufacturer data, as a note names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Maker {
    /// A company identifier and the bytes after it, counted.
    Company(u16, usize),
    /// Data that starts with the device's own address: all of it the
    /// address (`whole`), or only where the identifier goes.
    OwnAddress { whole: bool },
}

/// [`advertisement`], from the identifiers and the byte counts.
fn advertisement_note(
    services: &[String],
    manufacturer: &[Maker],
    service_data: &[(String, usize)],
) -> String {
    let mut parts = Vec::new();
    if !services.is_empty() {
        parts.push(format!("services {}", services.join(" ")));
    }
    if !manufacturer.is_empty() {
        let data: Vec<String> = manufacturer
            .iter()
            .map(|maker| match maker {
                Maker::Company(company, len) => format!("{company:#06x} ({len} bytes)"),
                Maker::OwnAddress { whole: true } => "its own address".to_string(),
                Maker::OwnAddress { whole: false } => {
                    "starting as its own address does".to_string()
                }
            })
            .collect();
        parts.push(format!("manufacturer data {}", data.join(" ")));
    }
    if !service_data.is_empty() {
        let data: Vec<String> = service_data
            .iter()
            .map(|(uuid, len)| format!("{uuid} ({len} bytes)"))
            .collect();
        parts.push(format!("service data {}", data.join(" ")));
    }
    if parts.is_empty() {
        "no service or data".to_string()
    } else {
        parts.join(", ")
    }
}

/// A UUID as short as it is assigned: the four digits of a Bluetooth SIG
/// one, a maker's own in full.
pub(super) fn short_uuid(uuid: &impl std::fmt::Display) -> String {
    let uuid = uuid.to_string();
    match uuid
        .strip_prefix("0000")
        .and_then(|rest| rest.strip_suffix("-0000-1000-8000-00805f9b34fb"))
    {
        Some(short) => short.to_string(),
        None => uuid,
    }
}

/// A device the caller's names do not take, if it is worth showing the user:
/// heard by our own scan (`scanning`, with a signal strength), under a name
/// of its own.
///
/// The name is the one it advertises, else the host's for it — unless that
/// is its address with dashes, BlueZ's alias for a device that sent no name:
/// those are the anonymous beacons of every phone and tag in range.
fn unrecognised(
    scanning: bool,
    rssi: Option<i16>,
    advertised_name: Option<&str>,
    host_name: Option<&str>,
    selector: &str,
) -> Option<Unrecognised> {
    let rssi = rssi.filter(|_| scanning)?;
    let named = |n: &&str| !n.trim().is_empty();
    let name = advertised_name
        .filter(named)
        .or_else(|| host_name.filter(named).filter(|n| !is_address_alias(n)))?;
    Some(Unrecognised {
        selector: selector.to_string(),
        name: printable(name.trim()),
        rssi,
    })
}

/// The unrecognised devices a listing carries: the strongest
/// [`UNRECOGNISED_LIMIT`], strongest first.
fn strongest(mut others: Vec<Unrecognised>) -> Vec<Unrecognised> {
    others.sort_by_key(|o| std::cmp::Reverse(o.rssi));
    others.truncate(UNRECOGNISED_LIMIT);
    others
}

/// Put the candidates in [`Standing`] order and keep as many as the caller
/// asked for, the one an open takes counting those that share its standing.
fn keep_matches(mut matched: Vec<Candidate>, want: Match) -> Vec<Candidate> {
    // Stable: equals stay in the order the platform listed them.
    matched.sort_by_key(|c| c.standing);
    if want == Match::First {
        let tied = tied_for_best(&matched.iter().map(|c| c.standing).collect::<Vec<_>>());
        if tied > 1 {
            // A fact for the log: the apps say it, with how to pick another
            // (`Transport::tied_peers`).
            info!(
                "{tied} Bluetooth adapters or meters match equally well; it took the first it found."
            );
        }
        matched.truncate(1);
        if let Some(first) = matched.first_mut() {
            first.tied = tied;
        }
    }
    matched
}

/// How many of the sorted `standings` share the first one's.
fn tied_for_best(standings: &[Standing]) -> usize {
    standings
        .first()
        .map_or(0, |best| standings.iter().filter(|s| *s == best).count())
}

/// Whether `selector` names this peripheral.
fn matches_selector(selector: &str, id: &str, address: &str) -> bool {
    selector.eq_ignore_ascii_case(id)
        || (!address.is_empty() && selector.eq_ignore_ascii_case(address))
}

/// The name `peers` takes a peripheral by, of the host's alias for it and
/// the name it advertises: one carrying [`ADAPTER_NAME_PREFIX`] when adapters
/// are taken, or one of the meters' prefixes ([`name_matches`]). `None` when
/// neither is taken.
///
/// The name alone. UNI-T's iDMM2.0 app picks the meters with the radio built
/// in by name alone (`docs/research/new-device-candidates.md`, Bluetooth
/// section). The
/// `0000ff12` UUID the adapter also advertises is no evidence — it is a
/// vendor-range UUID any device may carry, and not a service on the adapter
/// (§2).
fn takes<'n>(
    peers: &BluetoothPeers,
    name: Option<&'n str>,
    advertised_name: Option<&'n str>,
) -> Option<&'n str> {
    let adapter = peers.adapters.then_some(ADAPTER_NAME_PREFIX);
    [name, advertised_name].into_iter().flatten().find(|n| {
        adapter
            .iter()
            .chain(&peers.meters)
            .any(|prefix| name_matches(prefix, n))
    })
}

/// The first of `adverts` a peer advertising `services` (as 128-bit UUIDs)
/// and `manufacturer` data carries ([`advert_matches`]), if any: a peer taken
/// this way is taken whatever its name, which for the meters that need it
/// is not theirs to tell.
fn advert_taken(
    adverts: &[&'static Advert],
    services: impl IntoIterator<Item = u128> + Clone,
    manufacturer: &std::collections::HashMap<u16, Vec<u8>>,
) -> Option<&'static Advert> {
    adverts
        .iter()
        .copied()
        .find(|a| advert_matches(a, services.clone(), manufacturer))
}

/// A peripheral name made safe for a terminal.
///
/// Any device in radio range picks its own name, and the CLI prints it: a
/// control character in it (an escape sequence) would reach the user's
/// terminal. Each one becomes U+FFFD.
pub(super) fn printable(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

/// Whether `s` is a `XX:XX:XX:XX:XX:XX` Bluetooth address.
pub(super) fn is_bd_addr(s: &str) -> bool {
    let mut parts = 0;
    for part in s.split(':') {
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return false;
        }
        parts += 1;
    }
    parts == 6
}

/// Whether `s` is a hyphenated UUID, the identity CoreBluetooth hands out.
pub(super) fn is_uuid(s: &str) -> bool {
    let groups: Vec<&str> = s.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(len, group)| group.len() == *len)
        && groups
            .iter()
            .all(|g| g.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An advertisement is noted by its identifiers and the size of its
    /// data, never the data's bytes, in a stable order.
    #[test]
    fn an_advertisement_is_noted_without_its_data() {
        let mut properties = btleplug::api::PeripheralProperties::default();
        assert_eq!(advertisement(&properties), "no service or data");
        properties.services = vec![
            "49535343-fe7d-4ae5-8fa9-9fafd205e455".parse().unwrap(),
            "0000fff0-0000-1000-8000-00805f9b34fb".parse().unwrap(),
        ];
        properties
            .manufacturer_data
            .insert(0x0059, vec![0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]);
        // Data that is the device's own address is said to be, its bytes
        // kept out; data that only starts as the address does likewise.
        let mut own = btleplug::api::PeripheralProperties {
            address: btleplug::api::BDAddr::from([0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]),
            ..Default::default()
        };
        own.manufacturer_data
            .insert(0x3412, vec![0x56, 0x78, 0x9A, 0xBC]);
        assert_eq!(advertisement(&own), "manufacturer data its own address");
        own.manufacturer_data.insert(0x3412, vec![0x01]);
        assert_eq!(
            advertisement(&own),
            "manufacturer data starting as its own address does"
        );
        properties.service_data.insert(
            "0000fe95-0000-1000-8000-00805f9b34fb".parse().unwrap(),
            vec![0; 12],
        );
        assert_eq!(
            advertisement(&properties),
            "services 49535343-fe7d-4ae5-8fa9-9fafd205e455 fff0, \
             manufacturer data 0x0059 (6 bytes), service data fe95 (12 bytes)"
        );
    }

    /// A listing shows a device no entry's name takes only when our own
    /// scan heard it under a name of its own.
    #[test]
    fn only_a_named_device_the_scan_heard_is_unrecognised() {
        let at = "12:34:56:78:9A:BC";
        let kept = |name: &str| {
            Some(Unrecognised {
                selector: at.to_string(),
                name: name.to_string(),
                rssi: -60,
            })
        };
        assert_eq!(
            unrecognised(true, Some(-60), Some("CM2100B"), None, at),
            kept("CM2100B")
        );
        // The advertised name wins over the host's alias, and is trimmed.
        assert_eq!(
            unrecognised(true, Some(-60), Some(" CM2100B\0"), Some("Bench"), at),
            kept("CM2100B\u{fffd}")
        );
        assert_eq!(
            unrecognised(true, Some(-60), None, Some("Bench"), at),
            kept("Bench")
        );
        // No name, a blank one, or BlueZ's alias for a nameless device.
        assert_eq!(unrecognised(true, Some(-60), None, None, at), None);
        assert_eq!(unrecognised(true, Some(-60), Some("  "), None, at), None);
        assert_eq!(
            unrecognised(true, Some(-60), None, Some("12-34-56-78-9A-BC"), at),
            None
        );
        // Not heard, or heard by another program's scan (the known list).
        assert_eq!(unrecognised(true, None, Some("CM2100B"), None, at), None);
        assert_eq!(
            unrecognised(false, Some(-60), Some("CM2100B"), None, at),
            None
        );
    }

    /// The meter on the bench is nearer than the neighbours' devices, so the
    /// strongest are the ones kept, and listed first.
    #[test]
    fn the_strongest_unrecognised_devices_are_kept() {
        let heard = |rssi: i16| Unrecognised {
            selector: String::new(),
            name: rssi.to_string(),
            rssi,
        };
        let others = (0..UNRECOGNISED_LIMIT as i16 + 5).map(|i| heard(-90 + i));
        let kept = strongest(others.collect());
        assert_eq!(kept.len(), UNRECOGNISED_LIMIT);
        assert_eq!(kept[0].rssi, -90 + UNRECOGNISED_LIMIT as i16 + 4);
        assert!(kept.is_sorted_by_key(|o| std::cmp::Reverse(o.rssi)));
    }

    /// A name a neighbour advertises cannot carry an escape sequence to the
    /// terminal `list` prints it on.
    #[test]
    fn peripheral_names_lose_their_control_characters() {
        assert_eq!(printable("UT-D07B"), "UT-D07B");
        assert_eq!(
            printable("UT-D07\u{1b}]0;x\u{7}"),
            "UT-D07\u{fffd}]0;x\u{fffd}"
        );
    }

    /// A selector matches either identity the platform exposes, and nothing
    /// else — an address the host does not have must not match everything.
    #[test]
    fn a_selector_matches_the_id_or_the_address() {
        let id = "hci0/dev_12_34_56_78_9A_BC";
        let address = "12:34:56:78:9A:BC";
        assert!(matches_selector(address, id, address));
        assert!(matches_selector("12:34:56:78:9a:bc", id, address));
        assert!(matches_selector(id, id, address));
        assert!(!matches_selector("12:34:56:78:9A:BD", id, address));
        // A macOS peripheral has no address; an empty one matches nothing.
        assert!(!matches_selector("", id, ""));
    }

    /// Only an address is tried by address: a UUID or a platform id names a
    /// device the stack already has, and btleplug's looser parse (single
    /// digits) must not take what the open path routes to HID.
    #[test]
    fn only_a_named_address_is_tried_by_address() {
        assert_eq!(
            named_address(Some("12:34:56:78:9a:bc")).map(|a| a.into_inner()),
            Some([0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC])
        );
        assert!(named_address(None).is_none());
        assert!(named_address(Some("1ca4b9a3-9e6f-4f1e-8b0c-2d1f3a4b5c6d")).is_none());
        assert!(named_address(Some("hci0/dev_12_34_56_78_9A_BC")).is_none());
        assert!(named_address(Some("1:2:3:4:5:6")).is_none());
        assert!(named_address(Some("123456789ABC")).is_none());
    }

    /// The peers an open for a meter behind an adapter takes, one for a
    /// meter with the radio built in, and what `auto` takes.
    fn adapters() -> BluetoothPeers {
        BluetoothPeers {
            adapters: true,
            meters: Vec::new(),
            adverts: Vec::new(),
        }
    }
    fn meters(meters: &[&'static str]) -> BluetoothPeers {
        BluetoothPeers {
            adapters: false,
            meters: meters.to_vec(),
            adverts: Vec::new(),
        }
    }

    /// An adapter is picked by the name it advertises, which a host alias
    /// does not hide.
    #[test]
    fn an_adapter_is_recognised_by_name() {
        let peers = adapters();
        assert!(takes(&peers, Some("UT-D07B"), Some("UT-D07B")).is_some());
        assert!(takes(&peers, Some("UT-D07A"), None).is_some());
        assert!(takes(&peers, Some("UT-D07A-1234"), None).is_some());
        assert!(takes(&peers, Some(" ut-d07b "), None).is_some());
        assert_eq!(
            takes(&peers, Some("Bench meter"), Some("UT-D07B")),
            Some("UT-D07B"),
            "taken by the advertised name"
        );

        assert!(takes(&peers, Some("UT61E+"), None).is_none());
        assert!(takes(&peers, Some(""), Some("")).is_none());
        assert!(takes(&peers, Some("   "), None).is_none());
        assert!(takes(&peers, None, None).is_none());
        assert!(takes(&peers, Some("Headphones"), Some("Headphones")).is_none());
    }

    /// A meter with the radio built in is taken by the prefix the caller
    /// names, in any case and with its suffix.
    #[test]
    fn a_built_in_meter_is_recognised_by_its_own_prefix() {
        let peers = meters(&["UT60BT"]);
        assert!(takes(&peers, Some("UT60BT"), None).is_some());
        // Advertised by one UT60BT that answers Get Name with `UT60BT`.
        assert!(takes(&peers, Some("UT60BTk"), Some("UT60BTk")).is_some());
        assert!(takes(&peers, None, Some(" ut60bt ")).is_some());
        assert!(takes(&peers, Some("UT60"), None).is_none());
    }

    /// A meter renamed on the host is taken by the name it advertises, and
    /// that is the name the registry is asked about, so it finds the meter.
    #[test]
    fn a_renamed_meter_is_taken_by_its_advertised_name() {
        let taken = takes(&meters(&["UT60BT"]), Some("Bench meter"), Some("UT60BTk"));
        assert_eq!(taken, Some("UT60BTk"));
        assert!(!crate::protocol::registry::advertising("UT60BTk").is_empty());
    }

    /// Only the peers the caller names are taken: a meter selected behind an
    /// adapter never lands on a meter with the radio built in, nor one of
    /// those on an adapter or on the other one.
    #[test]
    fn only_the_named_peers_are_taken() {
        assert!(takes(&adapters(), Some("UT60BT"), None).is_none());
        assert!(takes(&adapters(), Some("UT202BT"), None).is_none());
        let ut60bt = meters(&["UT60BT"]);
        assert!(takes(&ut60bt, Some("UT-D07B"), None).is_none());
        assert!(takes(&ut60bt, Some("UT202BT"), None).is_none());

        let any = BluetoothPeers {
            adapters: true,
            meters: vec!["UT60BT", "UT202BT"],
            adverts: Vec::new(),
        };
        for name in ["UT-D07B", "UT60BTk", "\tUT202BT \n"] {
            assert!(takes(&any, Some(name), None).is_some(), "{name:?}");
        }
        assert!(takes(&any, Some("UT61E+"), None).is_none());
    }

    /// A peer carrying a listed advertisement is taken by it, whatever its
    /// name; with no advertisement listed, the same peer is not.
    #[test]
    fn a_peer_is_taken_by_its_advert_whatever_its_name() {
        use btleplug::api::bleuuid::uuid_from_u16;
        let ailink = &crate::protocol::ailink::devices::ADVERT;
        let services = [
            uuid_from_u16(0xFEE0).as_u128(),
            uuid_from_u16(0xFFE0).as_u128(),
        ];
        let mut value = vec![0x00, 0x15, 0x00, 0x03, 0x00, 0x01];
        value.extend([0; 6]);
        let data = [(0x496E, value)].into_iter().collect();

        let peers = BluetoothPeers {
            adapters: false,
            meters: Vec::new(),
            adverts: vec![ailink],
        };
        assert!(takes(&peers, Some("AiLink_XXXX"), Some("AiLink_XXXX")).is_none());
        assert_eq!(advert_taken(&peers.adverts, services, &data), Some(ailink));

        let names_only = meters(&["UT60BT"]);
        assert_eq!(advert_taken(&names_only.adverts, services, &data), None);
        assert_eq!(advert_taken(&peers.adverts, [], &data), None, "no FFE0");
    }

    /// A connection counts wherever it is seen; a signal strength only when
    /// our own scan is running, since one read before it is another
    /// program's discovery. A paired adapter with neither is still known.
    #[test]
    fn standing_comes_from_connection_then_our_scan() {
        assert_eq!(standing(true, false, false), Standing::Connected);
        assert_eq!(standing(true, true, true), Standing::Connected);
        assert_eq!(standing(false, true, true), Standing::Heard);

        assert_eq!(standing(false, false, true), Standing::Known, "not heard");
        assert_eq!(standing(false, false, false), Standing::Known, "asleep");
        assert_eq!(
            standing(false, true, false),
            Standing::Known,
            "a signal strength from before our scan"
        );
    }

    /// Opening takes a connected adapter over a heard one over a known one
    /// that was not heard, and only warns when the best is shared.
    #[test]
    fn candidates_are_tried_connected_then_heard_then_known() {
        use Standing::*;
        let mut standings = vec![Known, Heard, Connected, Heard];
        standings.sort();
        assert_eq!(standings, [Connected, Heard, Heard, Known]);
        assert_eq!(tied_for_best(&standings), 1);

        // Nothing connected: the heard ones tie, the known one waits.
        assert_eq!(tied_for_best(&[Heard, Heard, Known]), 2);
        // Nothing heard either: the fallback is a known adapter.
        assert_eq!(tied_for_best(&[Known]), 1);
        assert_eq!(tied_for_best(&[]), 0);
    }
}
