//! AiLink's FFE0 GATT profile, for the Holdpeak HP-7200-APP and
//! HP-770HC-APP, and the GATT steps of the challenge/response handshake the
//! app runs on it (`docs/research/ailink/reverse-engineered-protocol.md`
//! §2.2, §3.2).
//!
//! FFE2 notifies and FFE3 both takes writes and notifies. The HP-7200-APP's
//! readings came on FFE2 (§4.1); the other models' are untested, so the stream
//! takes both until one delivers a reading ([`takes`]). The handshake's
//! frames, and what a frame from the meter says, are the protocol's
//! (`protocol/ailink/handshake.rs`).

use super::profile::{BringUp, GattProfile, write_type};
use super::{SetupFailure, link_error};
use crate::error::Error;
use crate::protocol::ailink;
use crate::protocol::ailink::handshake::{self, Received};
use btleplug::api::{CharPropFlags, Characteristic, Peripheral as _, ValueNotification};
use btleplug::platform::Peripheral;
use futures::stream::{Stream, StreamExt};
use log::{debug, trace};
use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

/// AiLink's service (§2.2).
const SERVICE: &str = "0000ffe0-0000-1000-8000-00805f9b34fb";
/// Meter → host: notifications (§2.2).
const NOTIFY_CHARACTERISTIC: &str = "0000ffe2-0000-1000-8000-00805f9b34fb";
/// Host → meter, and notifications too: the handshake and A6 frames
/// (§2.2).
const WRITE_CHARACTERISTIC: &str = "0000ffe3-0000-1000-8000-00805f9b34fb";

/// The profile: the radio is the meter's own, so nothing is stripped from
/// the stream.
pub(super) const AILINK: GattProfile = GattProfile {
    name: "AiLink",
    service: SERVICE,
    notify: NOTIFY_CHARACTERISTIC,
    write: WRITE_CHARACTERISTIC,
    // The app enables notifications on both, and writes FFE3 with whichever
    // write it lists (§2.2).
    notify_needs: CharPropFlags::NOTIFY,
    write_needs: CharPropFlags::WRITE.union(CharPropFlags::WRITE_WITHOUT_RESPONSE),
    always_unacknowledged: false,
    bring_up: BringUp::AiLinkHandshake,
    // Every frame fits the default 20 bytes (§2.2).
    min_mtu: None,
    strips_adapter_heartbeat: false,
};

/// The notification stream the transport reads.
pub(super) type Notifications = Pin<Box<dyn Stream<Item = ValueNotification> + Send>>;

/// How long the handshake goes on after the meter's reply: the app signals
/// success 400 ms after it (§3.2 step 3).
const AFTER_REPLY: Duration = Duration::from_millis(400);

/// Run the handshake on a subscribed link (§3.2): write the challenge,
/// answer the meter's own challenge once, and end once both the meter's
/// reply is in and its challenge answered, or [`AFTER_REPLY`] after the
/// reply if no challenge comes. The caller bounds it.
///
/// Never fails the open but on a failed write or a link lost mid-handshake,
/// unlike the app (§3.2 step 5): a reply that does not match, or none, is
/// logged — the judge reports a mismatch — and the stream shows what the
/// meter does. Readings that come meanwhile do not end it: the HP-7200-APP
/// streamed before its reply, and dropped a link that had not answered its
/// challenge (§3.1). They and other notifications are dropped, as `Dmm`
/// drops what queued before the first read.
pub(super) async fn handshake(
    peripheral: &Peripheral,
    write: &Characteristic,
    notifications: &mut Notifications,
) -> std::result::Result<(), SetupFailure> {
    exchange(notifications, |frame| async move {
        send(peripheral, write, &frame).await
    })
    .await
}

/// [`handshake`], writing each frame with `send`.
async fn exchange<F, Fut>(
    notifications: &mut Notifications,
    mut send: F,
) -> std::result::Result<(), SetupFailure>
where
    F: FnMut([u8; handshake::FRAME_LEN]) -> Fut,
    Fut: Future<Output = std::result::Result<(), SetupFailure>>,
{
    send(handshake::challenge()).await?;
    let mut answered = false;
    // Set by the meter's reply: when the handshake ends.
    let mut ends: Option<tokio::time::Instant> = None;
    loop {
        let next = match ends {
            None => notifications.next().await,
            Some(at) => match tokio::time::timeout_at(at, notifications.next()).await {
                Ok(next) => next,
                Err(_) => return Ok(()),
            },
        };
        // The stream ends only with the link.
        let Some(note) = next else {
            return Err(SetupFailure::Other(Error::LinkLost));
        };
        trace!(
            "Bluetooth RX ({} bytes, {}): {:02X?}",
            note.value.len(),
            note.uuid,
            note.value
        );
        // As `read_timeout` filters: the rest is the platform replaying a
        // subscription we did not make.
        if AILINK.source(&note.uuid.to_string()).is_none() {
            debug!("Bluetooth: ignoring a notification from {}", note.uuid);
            continue;
        }
        match handshake::judge(&note.value) {
            Received::Accepted | Received::Mismatch if ends.is_some() => {
                debug!("Bluetooth: another handshake reply, dropped")
            }
            Received::Accepted => {
                debug!("Bluetooth: handshake accepted");
                ends = Some(tokio::time::Instant::now() + AFTER_REPLY);
            }
            Received::Mismatch => {
                debug!("Bluetooth: the handshake reply does not match; waiting for readings");
                ends = Some(tokio::time::Instant::now() + AFTER_REPLY);
            }
            Received::Challenge(answer) if !answered => {
                debug!("Bluetooth: answering the meter's challenge");
                send(answer).await?;
                answered = true;
            }
            // The app answers once (§3.2 step 4).
            Received::Challenge(_) => {
                debug!("Bluetooth: the meter's challenge again, not answered")
            }
            Received::Other if ailink::is_frame(&note.value) => {
                trace!("Bluetooth: a reading during the handshake, dropped")
            }
            Received::Other => trace!("Bluetooth: not a handshake frame, dropped"),
        }
        // Both halves done: nothing more to wait for.
        if answered && ends.is_some() {
            return Ok(());
        }
    }
}

/// Whether the stream takes `value`, a notification from `source`, one of
/// the profile's two characteristics, so a meter that sends each frame on
/// both is not read twice.
///
/// The HP-7200-APP's readings came on FFE2 (§4.1); the other models' are
/// untested. So the first characteristic to deliver one
/// that passes the frame check, its index nibbles, is `locked` in as the
/// only one taken after it, and the other's notifications are dropped.
/// Before that, both are taken.
pub(super) fn takes(
    locked: &Cell<Option<&'static str>>,
    source: &'static str,
    value: &[u8],
) -> bool {
    match locked.get() {
        Some(reader) if reader != source => {
            debug!("Bluetooth: readings come on {reader}; dropping a notification from {source}");
            false
        }
        Some(_) => true,
        None => {
            if ailink::is_frame(value) {
                debug!("Bluetooth: readings come on {source}");
                locked.set(Some(source));
            }
            true
        }
    }
}

/// Write one handshake frame to FFE3, whole, with the write it lists
/// (§2.2).
async fn send(
    peripheral: &Peripheral,
    write: &Characteristic,
    frame: &[u8],
) -> std::result::Result<(), SetupFailure> {
    trace!("Bluetooth TX ({} bytes): {frame:02X?}", frame.len());
    peripheral
        .write(write, frame, write_type(&AILINK, write))
        .await
        .map_err(|e| SetupFailure::Other(link_error(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The UUIDs are the ones the app uses; a typo here would make every
    /// open of the meter fail to find its characteristics.
    #[test]
    fn uuids_match_the_research_doc() {
        assert_eq!(SERVICE, "0000ffe0-0000-1000-8000-00805f9b34fb");
        assert_eq!(
            NOTIFY_CHARACTERISTIC,
            "0000ffe2-0000-1000-8000-00805f9b34fb"
        );
        assert_eq!(WRITE_CHARACTERISTIC, "0000ffe3-0000-1000-8000-00805f9b34fb");
        // btleplug renders UUIDs lowercase, and the comparison is textual.
        for uuid in [SERVICE, NOTIFY_CHARACTERISTIC, WRITE_CHARACTERISTIC] {
            assert_eq!(uuid, uuid.to_ascii_lowercase());
        }
    }

    /// A frame (§4.1): byte i's high nibble is i + 1.
    const READING: [u8; 15] = [
        0x16, 0x20, 0x3A, 0x4B, 0x5D, 0x68, 0x7F, 0x84, 0x9E, 0xA0, 0xB0, 0xC0, 0xD2, 0xE0, 0xF0,
    ];

    /// Both characteristics are taken until one delivers a frame; from then
    /// on only that one is.
    #[test]
    fn the_first_reading_locks_the_stream_to_its_characteristic() {
        let locked = Cell::new(None);
        assert!(takes(
            &locked,
            WRITE_CHARACTERISTIC,
            &handshake::challenge()
        ));
        assert!(takes(
            &locked,
            NOTIFY_CHARACTERISTIC,
            &[0xA6, 0x01, 0x0E, 0x6A]
        ));
        assert_eq!(locked.get(), None);
        assert!(takes(&locked, WRITE_CHARACTERISTIC, &READING));
        assert_eq!(locked.get(), Some(WRITE_CHARACTERISTIC));
        assert!(!takes(&locked, NOTIFY_CHARACTERISTIC, &READING));
        assert!(takes(&locked, WRITE_CHARACTERISTIC, &READING));
        assert!(takes(
            &locked,
            WRITE_CHARACTERISTIC,
            &[0xA6, 0x01, 0x0E, 0x6A]
        ));
        assert_eq!(locked.get(), Some(WRITE_CHARACTERISTIC));
    }

    /// A 15-byte notification whose index nibbles are wrong is no frame:
    /// it is taken, but locks nothing.
    #[test]
    fn fifteen_bytes_that_are_no_frame_do_not_lock() {
        let locked = Cell::new(None);
        let mut not_a_frame = READING;
        not_a_frame[7] = 0x04;
        assert!(takes(&locked, WRITE_CHARACTERISTIC, &not_a_frame));
        assert_eq!(locked.get(), None);
        assert!(takes(&locked, NOTIFY_CHARACTERISTIC, &READING));
        assert_eq!(locked.get(), Some(NOTIFY_CHARACTERISTIC));
    }

    /// The meter's expected reply to our challenge (§8.2).
    const REPLY: [u8; 20] = [
        0xA6, 0x11, 0x24, 0xDF, 0xAC, 0xBB, 0xF0, 0xE7, 0xD1, 0xB1, 0xD8, 0xE2, 0x8A, 0x6D, 0x88,
        0xF9, 0x42, 0x5C, 0x9F, 0x43,
    ];

    /// Run [`exchange`] on `notes`, from FFE3, as a link that then goes
    /// quiet; the frames it wrote, after the challenge.
    fn written(notes: Vec<Vec<u8>>) -> Vec<[u8; handshake::FRAME_LEN]> {
        let uuid = btleplug::api::bleuuid::uuid_from_u16(0xFFE3);
        let service_uuid = btleplug::api::bleuuid::uuid_from_u16(0xFFE0);
        let notes = notes.into_iter().map(move |value| ValueNotification {
            uuid,
            service_uuid,
            value,
        });
        let mut stream: Notifications =
            Box::pin(futures::stream::iter(notes).chain(futures::stream::pending()));
        let mut sent = Vec::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(exchange(&mut stream, |frame| {
            sent.push(frame);
            async { Ok(()) }
        }))
        .unwrap();
        assert_eq!(sent[0], handshake::challenge());
        sent.split_off(1)
    }

    /// A challenge from the meter just after its reply is answered, as the
    /// app answers one until it signals success (§3.2 steps 3, 4), and the
    /// handshake then ends on its own.
    #[test]
    fn a_challenge_after_the_reply_is_answered() {
        let theirs = handshake::challenge();
        let Received::Challenge(answer) = handshake::judge(&theirs) else {
            panic!("a challenge");
        };
        assert_eq!(written(vec![REPLY.to_vec(), theirs.to_vec()]), vec![answer]);
    }

    /// The meter's challenge is answered once, before its reply or after.
    #[test]
    fn the_meter_challenge_is_answered_once() {
        let theirs = handshake::challenge().to_vec();
        let sent = written(vec![theirs.clone(), REPLY.to_vec(), theirs]);
        assert_eq!(sent.len(), 1);
    }

    /// A reading does not end the handshake: the HP-7200-APP streamed before
    /// its reply, and dropped a link that left its challenge unanswered
    /// (§3.1), so the challenge after it is still answered.
    #[test]
    fn a_reading_before_the_reply_does_not_end_the_handshake() {
        let theirs = handshake::challenge();
        let Received::Challenge(answer) = handshake::judge(&theirs) else {
            panic!("a challenge");
        };
        let sent = written(vec![READING.to_vec(), REPLY.to_vec(), theirs.to_vec()]);
        assert_eq!(sent, vec![answer]);
    }

    /// Readings after the reply do not extend the handshake: with no
    /// challenge from the meter it ends [`AFTER_REPLY`] after the reply,
    /// having written nothing more.
    #[test]
    fn readings_after_the_reply_do_not_extend_it() {
        let notes = vec![REPLY.to_vec(), READING.to_vec(), READING.to_vec()];
        assert!(written(notes).is_empty());
    }

    /// A link that goes down mid-handshake is a setup failure the opener
    /// retries: how the meter's dropped first link reaches the reconnect
    /// (§3.1).
    #[test]
    fn a_link_lost_mid_handshake_fails_the_setup() {
        let uuid = btleplug::api::bleuuid::uuid_from_u16(0xFFE3);
        let service_uuid = btleplug::api::bleuuid::uuid_from_u16(0xFFE0);
        let notes = vec![READING.to_vec()]
            .into_iter()
            .map(move |value| ValueNotification {
                uuid,
                service_uuid,
                value,
            });
        let mut stream: Notifications = Box::pin(futures::stream::iter(notes));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let result = rt.block_on(exchange(&mut stream, |_| async { Ok(()) }));
        assert!(matches!(result, Err(SetupFailure::Other(Error::LinkLost))));
    }

    /// The challenge goes out in one write at the default MTU, as the app
    /// sends it (§2.2).
    #[test]
    fn the_challenge_fits_one_default_write() {
        assert!(handshake::challenge().len() <= super::super::profile::write_chunk_size(0));
    }
}
