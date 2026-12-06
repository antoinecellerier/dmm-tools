//! Global keys on an X11 session: a passive grab of each key on the root
//! window, which the server then sends to us wherever the focus is, and to
//! nobody else.
//!
//! A grab is of a keycode with an exact set of modifiers, so a key is
//! grabbed once for every combination of the lock modifiers (Caps Lock, Num
//! Lock, Scroll Lock) it has to work under. The server refuses a grab
//! another client has (`BadAccess`): that key is taken.
//!
//! The requests are made from the caller's thread and answered at once;
//! a thread of its own waits for the presses, hands them over through a
//! bounded channel and wakes the window.
//!
//! Not `global-hotkey`, which Windows and macOS use: on X11 (0.11) it
//! grabs the keycode that types a key's US character, not the place the
//! key was pressed at, so a key given on AZERTY lands on another key; it
//! grabs again after no change of mapping, reads its events every 50 ms
//! instead of waiting for them, and takes Num Lock and Super to be Mod2
//! and Mod4 where the server says which they are.
//!
//! The connection is not the keyboard layout's (`key_layout/x11.rs`),
//! which reads XKB's per-group map for the labels on the window's thread,
//! where this reads the core mapping and the modifiers for the grabs: the
//! reader thread here would take that one's events.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;

use eframe::egui::{self, Key};
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask, GrabMode, ModMask, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;

use super::{Answer, Ask, Backend, Chord, Event, KeyId, Refusal};
use crate::app::shortcuts::key_layout::xkb::keycode as place_keycode;

/// The core modifier bits of a key event's state.
const SHIFT: u16 = 0x01;
const LOCK: u16 = 0x02;
const CONTROL: u16 = 0x04;
const MOD1: u16 = 0x08;
/// The modifiers every chord can ask for, beside the one the Super keys are
/// mapped to ([`Mapping::supers`]); the rest of a state are locks, the
/// pointer's buttons and the keyboard's group.
const CHORD_MODS: u16 = SHIFT | CONTROL | MOD1;

const XK_NUM_LOCK: u32 = 0xff7f;
const XK_SCROLL_LOCK: u32 = 0xff14;
const XK_SUPER_L: u32 = 0xffeb;
const XK_SUPER_R: u32 = 0xffec;

/// What is waiting for the window at most: a press and a release each a
/// few dozen times over. More than that is a stuck key, and is dropped.
const QUEUE: usize = 256;

/// The keysym the server's keyboard mapping names `key` by, for the keys a
/// keyboard has under one name everywhere. A letter is its lower case: the
/// unshifted level of its key.
fn keysym(key: Key) -> Option<u32> {
    let function = |first: Key, base: u32| base + (key as u32 - first as u32);
    Some(match key {
        Key::ArrowLeft => 0xff51,
        Key::ArrowUp => 0xff52,
        Key::ArrowRight => 0xff53,
        Key::ArrowDown => 0xff54,
        Key::Escape => 0xff1b,
        Key::Tab => 0xff09,
        Key::Backspace => 0xff08,
        Key::Enter => 0xff0d,
        Key::Space => 0x20,
        Key::Insert => 0xff63,
        Key::Delete => 0xffff,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::Minus => u32::from(b'-'),
        Key::Quote => u32::from(b'\''),
        // XK_F1 is 0xffbe, and the rest follow it to XK_F35.
        key if (Key::F1..=Key::F35).contains(&key) => function(Key::F1, 0xffbe),
        // The printable ASCII keys: a Latin-1 keysym is its character.
        key => match *key.symbol_or_name().as_bytes() {
            [c] if c.is_ascii_graphic() => u32::from(c.to_ascii_lowercase()),
            _ => return None,
        },
    })
}

/// The keycode of F13 to F24 on a server that numbers keys as the kernel
/// does, as every current one does: stock layouts give those keys the
/// keysyms of multimedia keys (F13 is `XF86Tools`), so none is found by
/// its own. The window sees the same keys as F13 to F24 by the same
/// numbers.
fn evdev_function_keycode(key: Key) -> Option<u8> {
    const F13: u32 = 183 + 8;
    (Key::F13..=Key::F24)
        .contains(&key)
        .then(|| F13 + (key as u32 - Key::F13 as u32))
        .and_then(|keycode| u8::try_from(keycode).ok())
}

/// How many of a keycode's keysyms are levels a grab can name: the plain
/// and the shifted one of two groups.
const GRABBABLE_LEVELS: usize = 4;

/// The server's keyboard mapping: for every keycode, the keysyms of its
/// levels.
#[derive(Clone, PartialEq, Debug)]
struct Mapping {
    min_keycode: u8,
    max_keycode: u8,
    /// How many keysyms a keycode has: its row of `keysyms`.
    per_keycode: usize,
    keysyms: Vec<u32>,
    /// The lock modifiers a grab has to hold under: every subset of Caps
    /// Lock and of the modifiers Num Lock and Scroll Lock are mapped to.
    locks: Vec<u16>,
    /// The modifier the Super keys are mapped to, Mod4 on a stock
    /// keyboard; 0 where they are mapped to none, and no chord with Super
    /// can be grabbed.
    supers: u16,
}

impl Mapping {
    /// The modifier mask to grab `chord` with, if the keyboard has a
    /// modifier for each one it asks for.
    fn mods(&self, chord: Chord) -> Option<u16> {
        let m = chord.modifiers;
        let mut mods = 0;
        for (held, mask) in [
            (m.shift, SHIFT),
            (m.ctrl || m.command, CONTROL),
            (m.alt, MOD1),
            // The Super key, off a Mac.
            (m.mac_cmd, self.supers),
        ] {
            if held {
                // No modifier to ask for it by.
                if mask == 0 {
                    return None;
                }
                mods |= mask;
            }
        }
        Some(mods)
    }

    /// The keycode and modifier mask to grab for `chord` at the place it
    /// was pressed, `position`: a key of the typing block, which a server
    /// numbers by its place whatever the layout has on it. `None` for any
    /// other key, and for a chord named for a shifted character, which
    /// does not say whether Shift was held.
    fn at_place(&self, chord: Chord, position: Option<Key>) -> Option<(u8, u16)> {
        chord.key().and_then(place_keycode)?;
        let keycode = position.and_then(place_keycode)?;
        let known = (self.min_keycode..=self.max_keycode).contains(&keycode);
        let mods = self.mods(chord)?;
        known.then_some((keycode, mods))
    }

    /// The keycode and modifier mask to grab for `chord`, if the keyboard
    /// has its key.
    ///
    /// The key is looked for by its keysym, on the lowest level any keycode
    /// has it: the first four columns of a row are two groups' unshifted
    /// and shifted levels, so an odd column is a key typed with Shift, which
    /// the chord does not say for `?` or `+` ([`Chord::normalised`]). The
    /// columns after them are the levels behind AltGr, which no grab can
    /// ask for: a key found only there (`[` on a German keyboard) is not
    /// found, or the grab would take the key's plain level (`8`).
    fn resolve(&self, chord: Chord) -> Option<(u8, u16)> {
        let key = chord.key()?;
        let mods = self.mods(chord)?;
        let found = keysym(key).and_then(|wanted| {
            (0..self.per_keycode.min(GRABBABLE_LEVELS)).find_map(|column| {
                let row = self
                    .keysyms
                    .chunks_exact(self.per_keycode)
                    .position(|row| row[column] == wanted)?;
                let keycode = u8::try_from(usize::from(self.min_keycode) + row).ok()?;
                Some((keycode, column % 2 == 1))
            })
        });
        match found {
            Some((keycode, true)) => Some((keycode, mods | SHIFT)),
            Some((keycode, false)) => Some((keycode, mods)),
            None => evdev_function_keycode(key)
                .filter(|keycode| (self.min_keycode..=self.max_keycode).contains(keycode))
                .map(|keycode| (keycode, mods)),
        }
    }
}

/// What the reader thread hands over.
enum Raw {
    Press {
        keycode: u8,
        state: u16,
        time: u32,
    },
    Release {
        keycode: u8,
        time: u32,
    },
    /// The keyboard mapping changed: keycodes may mean other keys now.
    Mapping,
    /// The connection is gone, or the reader with it.
    Died(String),
}

/// One key the server holds for us.
struct Grab {
    id: KeyId,
    chord: Chord,
    /// Where the key was pressed when it was given, if the settings say.
    position: Option<Key>,
    keycode: u8,
    mods: u16,
}

pub(super) struct X11Keys {
    conn: Arc<RustConnection>,
    root: Window,
    /// A window of our own that is never shown: a message sent to it is
    /// how the reader is told to stop.
    wake: Window,
    mapping: Mapping,
    grabs: Vec<Grab>,
    raw: Receiver<Raw>,
    reader: Option<JoinHandle<()>>,
    /// The last release seen: a held key repeats as a release and a press
    /// at one and the same server time.
    released: Option<(u8, u32)>,
    /// Why nothing can be asked of the server any more, once that is so.
    dead: bool,
}

/// Read the keyboard mapping and the lock modifiers from the server.
fn read_mapping(conn: &RustConnection) -> Result<Mapping, ReplyError> {
    let setup = conn.setup();
    let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
    let keyboard = conn
        .get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)?
        .reply()?;
    let per_keycode = usize::from(keyboard.keysyms_per_keycode).max(1);
    let keycodes_with = |keysym: u32| -> Vec<u8> {
        keyboard
            .keysyms
            .chunks_exact(per_keycode)
            .zip(min_keycode..=max_keycode)
            .filter(|(row, _)| row.contains(&keysym))
            .map(|(_, keycode)| keycode)
            .collect()
    };
    let (num_lock, scroll_lock) = (keycodes_with(XK_NUM_LOCK), keycodes_with(XK_SCROLL_LOCK));
    let modifiers = conn.get_modifier_mapping()?.reply()?;
    let per_modifier = usize::from(modifiers.keycodes_per_modifier()).max(1);
    let supers: Vec<u8> = [XK_SUPER_L, XK_SUPER_R]
        .into_iter()
        .flat_map(keycodes_with)
        .collect();
    let mut lock_bits = vec![LOCK];
    let mut super_bit = 0;
    for (index, keycodes) in modifiers.keycodes.chunks_exact(per_modifier).enumerate() {
        let is_lock = |keycode: &u8| num_lock.contains(keycode) || scroll_lock.contains(keycode);
        let bit = 1u16 << index;
        if bit & (CHORD_MODS | LOCK) != 0 {
            continue;
        }
        // The first modifier with a Super key is Super's, and no lock.
        if super_bit == 0 && keycodes.iter().any(|keycode| supers.contains(keycode)) {
            super_bit = bit;
        } else if keycodes.iter().any(is_lock) && !lock_bits.contains(&bit) {
            lock_bits.push(bit);
        }
    }
    // Every subset of the lock bits: four where only Num Lock is one.
    let mut locks = vec![0];
    for bit in lock_bits {
        let with: Vec<_> = locks.iter().map(|mask| mask | bit).collect();
        locks.extend(with);
    }
    Ok(Mapping {
        min_keycode,
        max_keycode,
        per_keycode,
        keysyms: keyboard.keysyms,
        locks,
        supers: super_bit,
    })
}

/// Wait for the server's events and hand the ones about keys over, until
/// a message to `wake` or the end of the connection.
fn read_events(conn: &RustConnection, wake: Window, raw: &SyncSender<Raw>, ctx: &egui::Context) {
    // A full queue drops the event: the window is not reading, and a
    // press it reads a minute late is worse than one lost.
    let hand_over = |event: Raw| match raw.try_send(event) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) => true,
        Err(TrySendError::Disconnected(_)) => false,
    };
    loop {
        let event = match conn.wait_for_event() {
            Ok(event) => event,
            Err(error) => {
                hand_over(Raw::Died(error.to_string()));
                ctx.request_repaint();
                return;
            }
        };
        let listening = match event {
            XEvent::KeyPress(press) => {
                let listening = hand_over(Raw::Press {
                    keycode: press.detail,
                    state: u16::from(press.state),
                    time: press.time,
                });
                // The window may be drawing nothing: another app has the
                // focus.
                ctx.request_repaint();
                listening
            }
            XEvent::KeyRelease(release) => hand_over(Raw::Release {
                keycode: release.detail,
                time: release.time,
            }),
            XEvent::MappingNotify(_) => {
                let listening = hand_over(Raw::Mapping);
                ctx.request_repaint();
                listening
            }
            XEvent::ClientMessage(message) if message.window == wake => return,
            _ => true,
        };
        if !listening {
            return;
        }
    }
}

impl X11Keys {
    /// Connect to the session's X server, the one `DISPLAY` names, on a
    /// connection of our own: the window's is winit's. `ctx` is woken when
    /// a press arrives.
    pub(super) fn connect(ctx: egui::Context) -> Result<Self, String> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let conn = Arc::new(conn);
        let root = conn
            .setup()
            .roots
            .get(screen)
            .ok_or("the X server has no such screen")?
            .root;
        let mapping = read_mapping(&conn).map_err(|e| e.to_string())?;
        let wake = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(
            0,
            wake,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .map_err(|e| e.to_string())?
        .check()
        .map_err(|e| e.to_string())?;

        let (sender, raw) = sync_channel(QUEUE);
        let reader = {
            let conn = Arc::clone(&conn);
            std::thread::Builder::new()
                .name("global-keys".to_owned())
                .spawn(move || {
                    let read = AssertUnwindSafe(|| read_events(&conn, wake, &sender, &ctx));
                    if catch_unwind(read).is_err() {
                        // Best effort: the queue may be full, and the
                        // receiver's end is then told by the closed
                        // channel.
                        let _ = sender.try_send(Raw::Died("the reader panicked".to_owned()));
                        ctx.request_repaint();
                    }
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Self {
            conn,
            root,
            wake,
            mapping,
            grabs: Vec::new(),
            raw,
            reader: Some(reader),
            released: None,
            dead: false,
        })
    }

    /// Grab `keycode` with `mods` under every lock combination, or none of
    /// them.
    fn grab(&mut self, keycode: u8, mods: u16) -> Result<(), Refusal> {
        let conn = Arc::clone(&self.conn);
        let mut asked = Vec::new();
        for lock in &self.mapping.locks {
            let cookie = conn.grab_key(
                false,
                self.root,
                ModMask::from(mods | lock),
                keycode,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            );
            match cookie {
                Ok(cookie) => asked.push(cookie),
                Err(error) => return Err(self.died(&error.to_string())),
            }
        }
        let mut refusal = None;
        for cookie in asked {
            match cookie.check() {
                Ok(()) => {}
                Err(ReplyError::X11Error(error))
                    if error.error_kind == x11rb::protocol::ErrorKind::Access =>
                {
                    refusal = Some(Refusal::Taken);
                }
                Err(ReplyError::X11Error(error)) => {
                    log::warn!("global keys: the X server refused a grab: {error:?}");
                    refusal.get_or_insert(Refusal::Failed);
                }
                Err(ReplyError::ConnectionError(error)) => {
                    return Err(self.died(&error.to_string()));
                }
            }
        }
        match refusal {
            None => Ok(()),
            Some(refusal) => {
                // Not a key that works with Num Lock on and not with it
                // off.
                self.ungrab(keycode, mods);
                Err(refusal)
            }
        }
    }

    fn ungrab(&mut self, keycode: u8, mods: u16) {
        for lock in &self.mapping.locks {
            // A grab that was never made is no error to give back.
            let sent = self
                .conn
                .ungrab_key(keycode, self.root, ModMask::from(mods | lock));
            if let Ok(cookie) = sent {
                cookie.ignore_error();
            }
        }
        if let Err(error) = self.conn.flush() {
            self.died(&error.to_string());
        }
    }

    /// The connection failed: nothing is held from here on.
    fn died(&mut self, why: &str) -> Refusal {
        if !self.dead {
            log::warn!("global keys: the connection to the X server is lost: {why}");
            self.dead = true;
        }
        Refusal::Failed
    }

    /// The keyboard's mapping changed: read it again and grab every key
    /// where it is now. A key the new mapping has not, or another client
    /// took in between, is lost.
    fn remap(&mut self, events: &mut Vec<Event>) {
        let mapping = match read_mapping(&self.conn) {
            Ok(mapping) if mapping == self.mapping => return,
            Ok(mapping) => mapping,
            Err(error) => {
                self.died(&error.to_string());
                return;
            }
        };
        // Given back under the mapping they were grabbed with, all of
        // them, before any is grabbed under the new one.
        let grabs = std::mem::take(&mut self.grabs);
        for grab in &grabs {
            self.ungrab(grab.keycode, grab.mods);
        }
        self.mapping = mapping;
        for grab in grabs {
            if let Err(refusal) = self.hold(grab.id, grab.chord, grab.position) {
                events.push(Event::Lost(grab.id, refusal));
            }
        }
    }

    /// Grab `chord`'s key and report its presses as `id`: the key at
    /// `position` where that says which ([`Mapping::at_place`]), and else
    /// the one the mapping has the chord's keysym on.
    fn hold(&mut self, id: KeyId, chord: Chord, position: Option<Key>) -> Result<Answer, Refusal> {
        if self.dead {
            return Err(Refusal::Failed);
        }
        let placed = self.mapping.at_place(chord, position);
        let (keycode, mods) = placed
            .or_else(|| self.mapping.resolve(chord))
            .ok_or(Refusal::NoSuchKey)?;
        self.grab(keycode, mods)?;
        self.grabs.push(Grab {
            id,
            chord,
            position,
            keycode,
            mods,
        });
        Ok(match placed {
            Some(_) => Answer::HeldAtPlace,
            None => Answer::Held,
        })
    }
}

impl Backend for X11Keys {
    fn register(&mut self, id: KeyId, key: &Ask<'_>) -> Result<Answer, Refusal> {
        self.hold(id, key.chord, key.position)
    }

    fn unregister(&mut self, id: KeyId) {
        if let Some(at) = self.grabs.iter().position(|grab| grab.id == id) {
            let grab = self.grabs.remove(at);
            if !self.dead {
                self.ungrab(grab.keycode, grab.mods);
            }
        }
    }

    fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let mut remap = false;
        // What is queued now: a key held down must not keep this going.
        let queued: Vec<_> = self.raw.try_iter().take(QUEUE).collect();
        for raw in queued {
            match raw {
                Raw::Press {
                    keycode,
                    state,
                    time,
                } => {
                    // Not the repeat of a key held down.
                    if self.released.take() == Some((keycode, time)) {
                        continue;
                    }
                    let held = state & (CHORD_MODS | self.mapping.supers);
                    let grab = self
                        .grabs
                        .iter()
                        .find(|grab| grab.keycode == keycode && grab.mods == held);
                    events.extend(grab.map(|grab| Event::Pressed(grab.id)));
                }
                Raw::Release { keycode, time } => self.released = Some((keycode, time)),
                Raw::Mapping => remap = true,
                Raw::Died(why) => {
                    self.died(&why);
                }
            }
        }
        // Once, however many notices the server sent of one change.
        if remap && !self.dead {
            self.remap(&mut events);
        }
        if self.dead {
            let lost = std::mem::take(&mut self.grabs);
            events.extend(
                lost.iter()
                    .map(|grab| Event::Lost(grab.id, Refusal::Failed)),
            );
        }
        events
    }
}

impl Drop for X11Keys {
    /// Give the keys back and stop the reader. The server would drop the
    /// grabs with the connection anyway; the reader has to be told, as it
    /// holds the connection open.
    fn drop(&mut self) {
        if !self.dead {
            for grab in std::mem::take(&mut self.grabs) {
                self.ungrab(grab.keycode, grab.mods);
            }
            let stop = ClientMessageEvent::new(32, self.wake, 0u32, [0u32; 5]);
            let sent = self
                .conn
                .send_event(false, self.wake, EventMask::NO_EVENT, stop)
                .is_ok()
                && self.conn.flush().is_ok();
            // Joined only if it was told to stop: it would wait for ever
            // otherwise, and the process is free to end around it.
            if sent && let Some(reader) = self.reader.take() {
                // A reader that panicked has said so already.
                let _ = reader.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    /// A slice of a US keyboard as an evdev server maps it, four keysyms a
    /// keycode: `/ ?` on 61, `r R` on 27, `1 !` on 10, `= +` on 21, F9 on
    /// 75, the key the kernel calls F13 on 191 under its multimedia name,
    /// and a real F14 keysym on 192, as a remapped keyboard has.
    fn us() -> Mapping {
        let rows: &[(u8, [u32; 2])] = &[
            (10, [0x31, 0x21]),
            (21, [0x3d, 0x2b]),
            (27, [0x72, 0x52]),
            (61, [0x2f, 0x3f]),
            (65, [0x20, 0]),
            (75, [0xffc6, 0]),
            (113, [0xff51, 0]),
            (191, [0x1008_ff81, 0]),
            (192, [0xffcb, 0]),
        ];
        let (min_keycode, max_keycode) = (8, 255);
        let per_keycode = 4;
        let mut keysyms = vec![0; (usize::from(max_keycode - min_keycode) + 1) * per_keycode];
        for (keycode, levels) in rows {
            let at = usize::from(keycode - min_keycode) * per_keycode;
            keysyms[at..at + 2].copy_from_slice(levels);
        }
        Mapping {
            min_keycode,
            max_keycode,
            per_keycode,
            keysyms,
            locks: vec![0, LOCK, 0x10, LOCK | 0x10],
            supers: MOD4,
        }
    }

    /// Where a stock keyboard has its Super keys.
    const MOD4: u16 = 0x40;

    fn resolve(modifiers: Modifiers, key: Key) -> Option<(u8, u16)> {
        us().resolve(Chord::new(modifiers, key))
    }

    /// Super is asked for by the modifier the server maps its keys to, and
    /// a chord with it is no key where it maps them to none.
    #[test]
    fn super_is_the_modifier_its_keys_are_mapped_to() {
        let win_shift_r = Modifiers::MAC_CMD | Modifiers::SHIFT;
        assert_eq!(resolve(win_shift_r, Key::R), Some((27, MOD4 | SHIFT)));
        assert_eq!(resolve(Modifiers::MAC_CMD, Key::F13), Some((191, MOD4)));
        let elsewhere = Mapping {
            supers: 0x20,
            ..us()
        };
        let chord = Chord::new(win_shift_r, Key::R);
        assert_eq!(elsewhere.resolve(chord), Some((27, 0x20 | SHIFT)));
        let none = Mapping { supers: 0, ..us() };
        assert_eq!(none.resolve(chord), None);
        assert_eq!(
            none.resolve(Chord::new(Modifiers::SHIFT, Key::R)),
            Some((27, SHIFT))
        );
    }

    #[test]
    fn a_key_is_found_by_its_keysym() {
        assert_eq!(resolve(Modifiers::NONE, Key::F9), Some((75, 0)));
        assert_eq!(resolve(Modifiers::COMMAND, Key::R), Some((27, CONTROL)));
        assert_eq!(
            resolve(
                Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT,
                Key::R
            ),
            Some((27, CONTROL | MOD1 | SHIFT))
        );
        assert_eq!(resolve(Modifiers::ALT, Key::ArrowLeft), Some((113, MOD1)));
        assert_eq!(resolve(Modifiers::NONE, Key::Space), Some((65, 0)));
        assert_eq!(resolve(Modifiers::NONE, Key::Num1), Some((10, 0)));
        assert_eq!(resolve(Modifiers::NONE, Key::Slash), Some((61, 0)));
        assert_eq!(
            resolve(Modifiers::COMMAND, Key::Equals),
            Some((21, CONTROL))
        );
    }

    /// `?` and `+` are chords without Shift, whose keys are typed with it.
    #[test]
    fn a_key_on_the_shifted_level_is_grabbed_with_shift() {
        assert_eq!(
            resolve(Modifiers::NONE, Key::Questionmark),
            Some((61, SHIFT))
        );
        assert_eq!(
            resolve(Modifiers::COMMAND, Key::Plus),
            Some((21, CONTROL | SHIFT))
        );
        assert_eq!(
            resolve(Modifiers::NONE, Key::Exclamationmark),
            Some((10, SHIFT))
        );
    }

    /// F13 has no keysym of its own on a stock layout and is found by the
    /// kernel's number for it; a layout that names the key is believed.
    #[test]
    fn the_high_function_keys_are_found_without_their_keysyms() {
        assert_eq!(resolve(Modifiers::NONE, Key::F13), Some((191, 0)));
        assert_eq!(resolve(Modifiers::COMMAND, Key::F13), Some((191, CONTROL)));
        assert_eq!(resolve(Modifiers::NONE, Key::F14), Some((192, 0)));
        assert_eq!(resolve(Modifiers::NONE, Key::F24), Some((202, 0)));
        // Past the kernel's F24 there is no number to fall back on.
        assert_eq!(resolve(Modifiers::NONE, Key::F25), None);
        // Nor on a server whose keycodes stop short of it.
        let short = Mapping {
            max_keycode: 190,
            ..us()
        };
        assert_eq!(short.resolve(Chord::new(Modifiers::NONE, Key::F13)), None);
    }

    /// A key given by a press is grabbed where it was pressed, whatever
    /// the mapping has there: AZERTY's `)` key, which egui names `-` after
    /// its place, and not the `6` key that types `-`.
    #[test]
    fn a_key_with_a_place_is_grabbed_there() {
        let at = |modifiers, key, position| us().at_place(Chord::new(modifiers, key), position);
        let ctrl = Modifiers::CTRL;
        assert_eq!(at(ctrl, Key::Minus, Some(Key::Minus)), Some((20, CONTROL)));
        assert_eq!(at(ctrl, Key::A, Some(Key::Q)), Some((24, CONTROL)));
        let shifted = Modifiers::CTRL | Modifiers::SHIFT;
        let shifted_1 = at(shifted, Key::Num1, Some(Key::Num1));
        assert_eq!(shifted_1, Some((10, CONTROL | SHIFT)));
        // No place, or none of the typing block: found by its keysym.
        assert_eq!(at(ctrl, Key::Minus, None), None);
        assert_eq!(at(ctrl, Key::F9, Some(Key::F9)), None);
        // A chord named for a shifted character does not say Shift.
        assert_eq!(at(ctrl, Key::Questionmark, Some(Key::Slash)), None);
        // No modifier for Super: no key.
        let mut bare = us();
        bare.supers = 0;
        let win_q = Chord::new(Modifiers::MAC_CMD, Key::Q);
        assert_eq!(bare.at_place(win_q, Some(Key::Q)), None);
    }

    /// A German keyboard's `8 (` key has `[` behind AltGr, on the fifth
    /// keysym of its row: past the two groups' plain and shifted pairs
    /// there is no level a grab can ask for, so the key is not found there
    /// rather than grabbed as the `8` it is without AltGr.
    #[test]
    fn a_key_behind_altgr_is_not_found() {
        let (min_keycode, max_keycode) = (8, 255);
        let per_keycode = 7;
        let mut keysyms = vec![0; (usize::from(max_keycode - min_keycode) + 1) * per_keycode];
        let rows: &[(u8, [u32; 7])] = &[
            // 8 ( 8 ( [ { [
            (17, [0x38, 0x28, 0x38, 0x28, 0x5b, 0x7b, 0x5b]),
            // q Q q Q @
            (24, [0x71, 0x51, 0x71, 0x51, 0x40, 0, 0x40]),
            // A second layout's `/ ?`, in the second group alone.
            (61, [0, 0, 0x2f, 0x3f, 0, 0, 0]),
        ];
        for (keycode, levels) in rows {
            let at = usize::from(keycode - min_keycode) * per_keycode;
            keysyms[at..at + per_keycode].copy_from_slice(levels);
        }
        let german = Mapping {
            min_keycode,
            max_keycode,
            per_keycode,
            keysyms,
            locks: vec![0],
            supers: MOD4,
        };
        let resolve = |key| german.resolve(Chord::new(Modifiers::NONE, key));
        assert_eq!(resolve(Key::Num8), Some((17, 0)));
        assert_eq!(resolve(Key::OpenBracket), None);
        assert_eq!(resolve(Key::OpenCurlyBracket), None);
        // The second group's pair is a plain and a shifted level still.
        assert_eq!(resolve(Key::Slash), Some((61, 0)));
        assert_eq!(resolve(Key::Questionmark), Some((61, SHIFT)));
    }

    #[test]
    fn a_key_the_keyboard_has_not_is_not_found() {
        assert_eq!(resolve(Modifiers::NONE, Key::Home), None);
        assert_eq!(resolve(Modifiers::NONE, Key::MediaPlayPause), None);
        let side = Chord::side(Modifiers::NONE, crate::app::shortcuts::SideButton::Back);
        assert_eq!(us().resolve(side), None);
    }

    /// Every key the app can bind by a keysym has one that is no other
    /// key's.
    #[test]
    fn no_two_keys_share_a_keysym() {
        let mut seen: Vec<(u32, Key)> = Vec::new();
        for &key in Key::ALL {
            let Some(sym) = keysym(key) else { continue };
            if let Some((_, other)) = seen.iter().find(|(s, _)| *s == sym) {
                panic!("{key:?} and {other:?} are both {sym:#x}");
            }
            seen.push((sym, key));
        }
        assert_eq!(keysym(Key::A), Some(0x61));
        assert_eq!(keysym(Key::Z), Some(0x7a));
        assert_eq!(keysym(Key::Num0), Some(0x30));
        assert_eq!(keysym(Key::F1), Some(0xffbe));
        assert_eq!(keysym(Key::F12), Some(0xffc9));
        assert_eq!(keysym(Key::F13), Some(0xffca));
        assert_eq!(keysym(Key::F35), Some(0xffe0));
        assert_eq!(keysym(Key::Minus), Some(0x2d));
        assert_eq!(keysym(Key::OpenBracket), Some(0x5b));
        assert_eq!(keysym(Key::Copy), None);
        assert_eq!(keysym(Key::ShiftLeft), None);
    }
}
