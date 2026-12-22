//! ZOTEK Bluetooth LE meters, sold as ZOYI, ZOTEK, BSIDE and ANENG
//! (`docs/research/zotek/reverse-engineered-protocol.md`).
//!
//! The meters stream unprompted over the FFF0/FFF4 GATT profile, which the
//! Bluetooth transport turns into a byte stream (spec §2, §3). Every packet
//! is XOR-scrambled with a fixed key and, descrambled, starts `5A A5 <type>`;
//! the type byte picks one of four layouts of LCD segments and annunciator
//! bits (spec §1, §4-§7). No packet names the model or brand, only its
//! layout, so the registry has one entry per layout, and a packet is always
//! decoded by its own type byte whichever entry was opened.
//!
//! - `frame.rs`: the key, the per-type lengths and the stream extractor
//! - `glyph.rs`: the seven-segment glyphs and the words they spell
//! - `layout.rs`: each layout's bit table, and packet → `Measurement`
//! - `keys.rs`: the remote keys each layout offers, and their frames
//! - `capture.rs`: the capture steps per layout
//! - `specs.rs`: the ZT-5B manual's spec tables
//! - `sim.rs`: a simulated ZT-5B, the `mock-zt5b` device

mod capture;
pub(crate) mod devices;
mod frame;
mod glyph;
mod keys;
mod layout;
pub(crate) mod sim;
mod specs;

use crate::error::{Result, Unsupported};
use crate::measurement::Measurement;
use crate::protocol::framing::{self, FrameErrorRecovery};
use crate::protocol::unrecognised::report_unknown;
use crate::protocol::{
    CaptureStep, DeviceFamily, DeviceProfile, Evidence, Fingerprint, Probing, Protocol, Stability,
};
use crate::specs::{ModeSpecInfo, ModeSpecs, SpecInfo, SpecSheetTable};
use crate::transport::Transport;
use layout::{Layout, Showing};
use log::{debug, info};

/// The packet being decoded, for reporting what in it no spec section
/// covers, under the registry id of the layout it was decoded with.
#[derive(Clone, Copy)]
pub(super) struct Unrecognised<'a> {
    id: &'static str,
    packet: &'a [u8],
}

impl Unrecognised<'_> {
    fn report(self, what: &'static str) {
        report_unknown(self.id, what, format_args!("packet {:02X?}", self.packet));
    }
}

/// Log label for the read loop.
const LOG: &str = "zotek";

/// A ZOTEK meter, opened through the registry entry for one layout.
pub(crate) struct ZotekProtocol {
    rx_buf: Vec<u8>,
    /// The layout the entry is named for.
    layout: &'static Layout,
    profile: DeviceProfile,
    /// The other layout the meter was seen sending on this connection, the
    /// first time a packet showed one.
    other: Option<&'static Layout>,
    /// The type byte of the last packet decoded on this connection, and
    /// what it showed, which the key codes follow; `None` before the first.
    showing: Option<(u8, Showing)>,
    /// The model's spec tables, empty for a layout whose manual has none
    /// transcribed.
    specs: &'static [&'static ModeSpecs],
}

impl ZotekProtocol {
    /// `issue` is the entry's verification issue, one per layout.
    fn new(layout: &'static Layout, issue: u16) -> Self {
        Self {
            rx_buf: Vec::with_capacity(64),
            layout,
            profile: DeviceProfile {
                id: layout.entry.id,
                stability: Stability::Experimental,
                supported_commands: keys::commands(layout),
                max_aux_values: layout.max_aux_values,
                verification_issue: Some(issue),
                meter_keys: keys::meter_keys(layout),
            },
            other: None,
            showing: None,
            specs: &[],
        }
    }

    pub(crate) fn new_zt300ab() -> Self {
        Self::new(&layout::ZT300AB, 28)
    }

    pub(crate) fn new_zt5566se() -> Self {
        Self::new(&layout::ZT5566SE, 29)
    }

    pub(crate) fn new_zt5bq() -> Self {
        Self::new(&layout::ZT5BQ, 30)
    }

    pub(crate) fn new_zt5b() -> Self {
        let mut zt5b = Self::new(&layout::ZT5B, 31);
        // A ZOYI ZT-5B has run every reading but AC A, every key its entry
        // offers and detection (issue #31, 2026-10-03). AC A decodes
        // through the AC bit and the A unit, each confirmed in another
        // function; the V05B sends the same layout (spec §11.4).
        zt5b.profile.stability = Stability::Verified;
        zt5b.specs = specs::ALL;
        zt5b
    }

    /// Whether reading `m` takes the entry's spec tables: it has some, and
    /// the packet is in the entry's layout, as another layout's packet is
    /// decoded too, from a meter the tables are not for.
    fn has_specs(&self, m: &Measurement) -> bool {
        !self.specs.is_empty() && m.raw_payload.get(frame::TYPE_AT) == Some(&self.layout.type_byte)
    }

    /// The layout a packet of `type_byte` is in, the first time it is not
    /// the entry's on this connection; `None` every other time.
    fn other_layout(&mut self, type_byte: u8) -> Option<&'static Layout> {
        if self.other.is_some() || type_byte == self.layout.type_byte {
            return None;
        }
        let other = layout::for_type(type_byte)?;
        self.other = Some(other);
        Some(other)
    }
}

impl Protocol for ZotekProtocol {
    fn delivery(&self) -> crate::protocol::Delivery {
        crate::protocol::Delivery::Streamed
    }

    fn discard_input(&mut self, transport: &dyn Transport) -> Result<()> {
        self.rx_buf.clear();
        // What the meter showed before the gap may have changed since, so
        // a key that follows the display reads a fresh packet first.
        self.showing = None;
        crate::protocol::framing::discard_queued(transport)
    }

    fn init(&mut self, _transport: &dyn Transport) -> Result<()> {
        // The meter streams once connected; no app writes anything first
        // (spec §3).
        debug!("zotek: init ({}, listen only)", self.profile.id);
        Ok(())
    }

    fn request_measurement(&mut self, transport: &dyn Transport) -> Result<Measurement> {
        // The extractor never fails, so the recovery mode is never used,
        // and it only cuts packets of the four types, each with a layout.
        // About 3 packets a second arrive (spec §3), well inside
        // read_frame's 2 s. A packet with no digit lit on the main display
        // has no reading, so it is skipped for the next one.
        let packet = framing::read_frame(
            &mut self.rx_buf,
            transport,
            |buf| frame::extract_packet(self.profile.id, buf),
            layout::shows_digits,
            FrameErrorRecovery::Propagate,
            LOG,
        )?;
        if let Some(other) = self.other_layout(packet[frame::TYPE_AT]) {
            // A fact for the log: the apps say it, with what to pick
            // (`Protocol::sends_other_entry`).
            info!(
                "zotek: the meter sends the {} layout (entry {}), not the {} it was opened as",
                other.entry.model, other.entry.id, self.layout.entry.model
            );
        }
        let (reading, showing) = layout::decode_showing(&packet)?;
        self.showing = Some((packet[frame::TYPE_AT], showing));
        Ok(reading)
    }

    /// `payload` is one whole descrambled packet, as the stream delivers it
    /// and a replay file stores it; it is decoded by its own type byte.
    fn parse_payload(&self, payload: &[u8]) -> Result<Measurement> {
        layout::decode(payload)
    }

    fn sends_other_entry(&self) -> Option<&'static crate::protocol::registry::SelectableDevice> {
        self.other.map(|layout| layout.entry)
    }

    /// Press a remote key, one of those the entry's profile lists. The codes
    /// follow the layout of the meter's packets, the entry's before the
    /// first.
    fn send_command(&mut self, transport: &dyn Transport, command: &str) -> Result<()> {
        if !self.profile.supported_commands.contains(&command) {
            return Err(Unsupported::Command(command.to_string()).into());
        }
        // A key whose code follows the display needs a packet first when
        // none has arrived on this connection, as when `dmm-cli command`
        // opens the meter and presses at once.
        if self.showing.is_none() && keys::follows_display(command) {
            self.request_measurement(transport)?;
        }
        let (type_byte, showing) = self
            .showing
            .unwrap_or((self.layout.type_byte, Showing::default()));
        let code = keys::code(type_byte, command, showing)?;
        let frame = keys::frame(code);
        debug!("zotek: key {command} ({code:02X}), frame {frame:02X?}");
        // One write, no reply awaited: neither app waits for one, and the
        // stream shows what the key did (spec §8.1).
        transport.write(&frame)
    }

    fn profile(&self) -> &DeviceProfile {
        &self.profile
    }

    fn capture_steps(&self) -> Vec<CaptureStep> {
        capture::steps(self.layout)
    }

    fn spec_info(&self, m: &Measurement) -> Option<&'static SpecInfo> {
        if !self.has_specs(m) {
            return None;
        }
        specs::row(m).map(|row| &row.spec)
    }

    fn mode_spec_info(&self, m: &Measurement) -> Option<&'static ModeSpecInfo> {
        if !self.has_specs(m) {
            return None;
        }
        specs::table(m).map(|(table, _)| &table.mode)
    }

    fn spec_sheet(&self) -> Vec<SpecSheetTable> {
        self.specs.iter().map(|t| t.sheet_table()).collect()
    }
}

/// Detection for the ZOTEK meters: they stream unprompted, so nothing is
/// sent, and a packet names its layout, which picks the entry.
pub(crate) static FINGERPRINT: Fingerprint = Fingerprint {
    family: DeviceFamily::Zotek,
    label: "zotek stream",
    trigger: None,
    send_after: &[],
    checksummed: false,
    claims_info_links: false,
    recognise,
};

/// One whole packet anywhere in `buf`: the on-air header, a known
/// type, that type's length, and every digit a listed glyph. There is no
/// checksum (spec §5), so the glyphs are what stands in for one.
fn recognise(buf: &[u8], _probing: &Probing) -> Option<Evidence> {
    (0..buf.len())
        .filter_map(|start| frame::packet_at(buf, start))
        .find_map(|packet| layout::plausible(&packet))
        .map(|layout| Evidence::Model {
            device: layout.entry,
            reported_name: None,
        })
}

/// Every label each layout's packets are decoded to
/// ([`layout::all_labels`]), under the registry id named for it.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn all_labels(out: &mut crate::text::Labels) {
    for layout in layout::LAYOUTS {
        layout::all_labels(layout, layout.entry.id, out);
    }
}

#[cfg(test)]
pub(crate) use layout::all_units;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::protocol::registry;
    use crate::transport::mock::MockTransport;
    use frame::tests::EXAMPLES;

    fn scrambled(plain: &[u8]) -> Vec<u8> {
        let mut raw = plain.to_vec();
        frame::xor_key(&mut raw);
        raw
    }

    /// Each worked example is recognised as its layout's entry.
    #[test]
    fn the_worked_examples_are_recognised_as_their_layouts() {
        for (example, device) in [
            (0, &devices::ZT300AB),
            (1, &devices::ZT5BQ),
            (2, &devices::ZT5B),
            (3, &devices::ZT5566SE),
        ] {
            let (raw, _) = EXAMPLES[example];
            assert_eq!(
                recognise(raw, &Probing::default()),
                Some(Evidence::Model {
                    device,
                    reported_name: None
                })
            );
        }
    }

    /// An entry opened on a meter that sends another layout decodes it by
    /// its own type byte, and says so once per connection.
    #[test]
    fn another_layout_is_decoded_and_named_once() {
        let (raw, plain) = EXAMPLES[3];
        let mock = MockTransport::new(vec![raw.to_vec()]);
        let mut proto = ZotekProtocol::new_zt300ab();
        assert!(proto.other_layout(3).is_none());
        let m = proto.request_measurement(&mock).unwrap();
        assert_eq!(m.raw_payload, plain);
        assert_eq!(m.aux_values.len(), 1, "decoded as type 4");
        // The apps learn which entry to offer from the handle.
        assert_eq!(proto.sends_other_entry().map(|e| e.id), Some("zt5566se"));
        assert!(proto.other_layout(4).is_none(), "said once");
        mock.push_response(raw.to_vec());
        assert!(proto.request_measurement(&mock).is_ok());

        let mut fresh = ZotekProtocol::new_zt300ab();
        assert_eq!(fresh.other_layout(4).map(|l| l.entry.id), Some("zt5566se"));
        assert!(fresh.other_layout(4).is_none());
    }

    /// Detection scans every offset: a false header in front of a real
    /// packet does not hide it.
    #[test]
    fn recognise_finds_a_packet_after_a_false_header() {
        let (raw, _) = EXAMPLES[0];
        let mut buf = vec![0x1B, 0x84, 0x70, 0x00];
        buf.extend_from_slice(raw);
        assert!(recognise(&buf, &Probing::default()).is_some());
        assert_eq!(recognise(&raw[..raw.len() - 1], &Probing::default()), None);
    }

    /// A glyph the spec does not list is not taken for a packet.
    #[test]
    fn recognise_declines_unlisted_glyphs() {
        let (_, plain) = EXAMPLES[0];
        let mut bad = plain.to_vec();
        bad[5] = 0x01 | (bad[5] & 0xF0);
        bad[4] &= 0x1F;
        assert_eq!(recognise(&scrambled(&bad), &Probing::default()), None);
    }

    #[test]
    fn every_layout_id_is_its_registry_entrys() {
        for layout in layout::LAYOUTS {
            let entry = layout.entry;
            assert!(registry::DEVICES.contains(&entry), "{}", entry.id);
            assert_eq!(entry.family, DeviceFamily::Zotek);
            let proto = (entry.new_protocol)();
            assert_eq!(proto.profile().id, entry.id);
        }
    }

    #[test]
    fn init_sends_nothing() {
        let mock = MockTransport::new(Vec::new());
        ZotekProtocol::new_zt300ab().init(&mock).unwrap();
        assert!(mock.written.borrow().is_empty());
        assert!(mock.bauds.borrow().is_empty());
    }

    /// A key is one frame, written without waiting for anything: the mock
    /// has nothing to read.
    #[test]
    fn a_key_is_one_write_and_no_read() {
        let mock = MockTransport::new(Vec::new());
        let mut proto = ZotekProtocol::new_zt5b();
        proto.send_command(&mock, "auto_function").unwrap();
        assert_eq!(
            *mock.written.borrow(),
            [[0xEA, 0xEC, 0x70, 0xED, 0xA2, 0xC1, 0x32, 0x71, 0x64, 0x99]],
            "spec §9's AUTO frame"
        );
    }

    /// Spec §9's type-4 packet, on air, with V off, DC kept only if `dc`,
    /// and `bit` of `byte` lit.
    fn type4_showing(byte: usize, bit: u8, dc: bool) -> Vec<u8> {
        let mut plain = EXAMPLES[3].1.to_vec();
        plain[4] &= !0x10;
        if !dc {
            plain[13] &= !0x02;
        }
        plain[byte] |= bit;
        scrambled(&plain)
    }

    /// Before any packet, a key that follows the display reads one; after
    /// it, keys follow that one without reading.
    #[test]
    fn a_display_key_follows_the_last_packet() {
        // A, DC (spec §7.4).
        let mock = MockTransport::new(vec![type4_showing(18, 0x10, true)]);
        let mut proto = ZotekProtocol::new_zt5566se();
        proto.send_command(&mock, "current").unwrap();
        assert_eq!(*mock.written.borrow(), [keys::frame(0xC8)]);

        let err = proto.send_command(&mock, "zero").unwrap_err();
        assert!(matches!(err, Error::CommandRejected(_)), "{err:?}");
        assert_eq!(mock.written.borrow().len(), 1, "nothing sent");
    }

    /// After a pause the next packet is a new one, and a replay reads a
    /// payload the way the stream did.
    #[test]
    fn a_discard_drops_held_and_queued_packets() {
        let x = EXAMPLES[3].0.to_vec();
        let y = type4_showing(17, 0x01, false);
        let read = crate::protocol::test_support::assert_driver_contract(
            &mut ZotekProtocol::new_zt5566se(),
            vec![x.repeat(2)],
            vec![x],
            vec![y],
        );
        assert_eq!(read.mode, "Capacitance");
    }

    /// After input is discarded, as following a gap with no reads, a key
    /// that follows the display reads a fresh packet rather than using
    /// the one from before the gap: here F, after A DC, so the current key
    /// sends the generic `C9`, not A DC's `C8` (spec §8.2).
    #[test]
    fn a_display_key_after_a_discard_reads_a_fresh_packet() {
        let before = MockTransport::new(vec![type4_showing(18, 0x10, true)]);
        let mut proto = ZotekProtocol::new_zt5566se();
        proto.request_measurement(&before).unwrap();
        proto
            .discard_input(&MockTransport::new(Vec::new()))
            .unwrap();

        let after = MockTransport::new(vec![type4_showing(17, 0x01, false)]);
        proto.send_command(&after, "current").unwrap();
        assert_eq!(*after.written.borrow(), [keys::frame(0xC9)]);
    }

    /// An entry opened on a meter sending another layout: the keys follow
    /// the layout of its packets, here type 4's current key in A DC, not
    /// the ZT-300AB's `C9`.
    #[test]
    fn keys_follow_the_layout_the_meter_sends() {
        let mock = MockTransport::new(vec![type4_showing(18, 0x10, true)]);
        let mut proto = ZotekProtocol::new_zt300ab();
        proto.request_measurement(&mock).unwrap();
        proto.send_command(&mock, "current").unwrap();
        assert_eq!(*mock.written.borrow(), [keys::frame(0xC8)]);
    }

    #[test]
    fn zero_goes_out_while_farads_show() {
        // F (spec §7.4).
        let mock = MockTransport::new(vec![type4_showing(17, 0x01, false)]);
        let mut proto = ZotekProtocol::new_zt5566se();
        assert_eq!(proto.request_measurement(&mock).unwrap().unit, "F");
        proto.send_command(&mock, "zero").unwrap();
        assert_eq!(*mock.written.borrow(), [keys::frame(0xB5)]);
    }

    /// A display key with no packet to read fails as the read does, and
    /// sends nothing.
    #[test]
    fn a_display_key_with_nothing_to_read_times_out() {
        let mock = MockTransport::new(Vec::new());
        let mut proto = ZotekProtocol::new_zt5bq();
        let err = proto.send_command(&mock, "temp_unit").unwrap_err();
        assert!(matches!(err, Error::Timeout), "{err:?}");
        assert!(mock.written.borrow().is_empty());
    }

    /// The ZT-300AB entry refuses the keys its layout goes without, and
    /// no entry takes the other families' `auto`.
    #[test]
    fn keys_outside_the_layout_are_unsupported() {
        let mock = MockTransport::new(Vec::new());
        let mut proto = ZotekProtocol::new_zt300ab();
        for command in ["hold", "auto_function", "auto"] {
            let err = proto.send_command(&mock, command).unwrap_err();
            assert!(matches!(err, Error::UnsupportedCommand(_)), "{err:?}");
        }
        assert!(mock.written.borrow().is_empty());
        assert!(
            ZotekProtocol::new_zt5b()
                .profile()
                .supported_commands
                .contains(&"hold")
        );
    }

    /// Notifications arrive in pieces and back to back; each read returns
    /// the newest whole packet queued, descrambled.
    #[test]
    fn request_measurement_reads_packets_across_reads() {
        let (raw, plain) = EXAMPLES[0];
        let mut stream = raw[4..].to_vec();
        stream.extend_from_slice(raw);
        let pieces =
            |bytes: &[u8]| -> Vec<Vec<u8>> { bytes.chunks(3).map(<[u8]>::to_vec).collect() };
        let mock = MockTransport::new(pieces(&stream));
        let mut proto = ZotekProtocol::new_zt300ab();
        for _ in 0..2 {
            let m = proto.request_measurement(&mock).unwrap();
            assert_eq!(m.raw_payload, plain);
            assert_eq!(m.display_raw.as_deref(), Some("-12.34"));
            // The next packet the meter sends.
            for piece in pieces(raw) {
                mock.push_response(piece);
            }
        }
        // The packet queued last is read; then nothing is queued.
        proto.request_measurement(&mock).unwrap();
        assert!(proto.request_measurement(&mock).is_err());
    }

    /// A packet with no digit lit gives no reading: the read skips it for
    /// the next one, quietly, since a ZT-5B sends one at each function or
    /// range change. This one, AC V with only a decimal point lit, is from
    /// a ZT-5B switching to AC V (issue #31).
    #[test]
    fn a_blank_display_is_skipped_quietly() {
        let (raw, plain) = EXAMPLES[2];
        let blank = [0x5A, 0xA5, 0x02, 0x00, 0x00, 0x10, 0x00, 0x80, 0x0A, 0x00];
        let mut stream = scrambled(&blank);
        stream.extend_from_slice(raw);
        let mock = MockTransport::new(vec![stream]);
        let mut proto = ZotekProtocol::new_zt5b();
        let (m, reports) = crate::protocol::capture_reports(|| proto.request_measurement(&mock));
        assert_eq!(m.unwrap().raw_payload, plain);
        assert!(reports.is_empty(), "{reports:?}");
    }

    /// Joining mid-packet onto bytes that happen to read `1B 84 70`: the
    /// false packet they start runs into the real one, draws no listed
    /// glyph, and is skipped, so the real packet is read and nothing is
    /// reported.
    #[test]
    fn a_false_header_in_a_partial_packet_is_skipped() {
        let (raw, plain) = EXAMPLES[0];
        let mut stream = vec![0x55, 0x1B, 0x84, 0x70, 0x00, 0x01];
        stream.extend_from_slice(raw);
        let mock = MockTransport::new(vec![stream]);
        let mut proto = ZotekProtocol::new_zt300ab();
        let (m, reports) = crate::protocol::capture_reports(|| proto.request_measurement(&mock));
        assert_eq!(m.unwrap().raw_payload, plain);
        assert!(reports.is_empty(), "{reports:?}");
    }
}
