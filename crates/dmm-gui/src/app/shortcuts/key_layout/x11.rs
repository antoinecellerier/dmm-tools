//! The keyboard layout of an X11 session, asked of the server's XKB
//! extension on a connection of our own: the window's is winit's.
//!
//! A keyboard has up to four groups there, one a layout (`us,fr`), and one
//! of them is in use. A switch of group, and a new keyboard map
//! (`setxkbmap`), are events the server sends; they are read at the next
//! poll.

use eframe::egui::Key;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xkb::{
    ConnectionExt as _, EventType, ID, MapPart, NKNDetail, SelectEventsAux,
    SelectEventsAuxNewKeyboardNotify, SelectEventsAuxStateNotify, StatePart, VMod,
};
use x11rb::rust_connection::RustConnection;

use super::xkb::{keycode, keysym_char};
use super::{KeyLayout, Printed};
use crate::app::shortcuts::places::PLACES;

/// How a key with fewer groups than the keyboard takes a group it has not
/// (`XkbClampIntoRange`, `XkbRedirectIntoRange`); it wraps around otherwise.
const CLAMP: u8 = 0x40;
const REDIRECT: u8 = 0x80;

/// What one key has on it in `group`, from the server's entry for the key:
/// `syms` is `width` keysyms a group, the plain level first and Shift's
/// second on every type of key the typing block has.
fn printed(group_info: u8, width: u8, syms: &[u32], group: u8) -> Option<Printed> {
    let groups = group_info & 0x0f;
    if groups == 0 {
        return None;
    }
    let group = match group {
        group if group < groups => group,
        _ if group_info & CLAMP != 0 => groups - 1,
        _ if group_info & REDIRECT != 0 => Some((group_info >> 4) & 0x03)
            .filter(|to| *to < groups)
            .unwrap_or(0),
        group => group % groups,
    };
    let width = usize::from(width);
    let levels = syms.get(usize::from(group) * width..)?.get(..width)?;
    Some(Printed {
        plain: keysym_char(*levels.first()?)?,
        shifted: levels.get(1).copied().and_then(keysym_char),
    })
}

/// The keyboard layout an X server has in use.
pub(super) struct X11Layout {
    conn: RustConnection,
    /// The keys as last read: kept if the server is lost.
    keys: Vec<(Key, Printed)>,
    /// Whether `keys` is news to the caller of [`KeyLayout::poll`].
    news: bool,
    lost: bool,
}

type Failure = Box<dyn std::error::Error>;

impl X11Layout {
    /// Connect to the session's X server, the one `DISPLAY` names, and ask
    /// to be told when its keyboard changes.
    pub(super) fn connect() -> Result<Self, Failure> {
        let (conn, _) = x11rb::connect(None)?;
        if !conn.xkb_use_extension(1, 0)?.reply()?.supported {
            return Err("the X server has no XKB extension".into());
        }
        // The group in use and the keyboard itself, through their details;
        // the keys' symbols as a part of the map.
        let details = SelectEventsAux::new()
            .state_notify(SelectEventsAuxStateNotify {
                affect_state: StatePart::GROUP_STATE,
                state_details: StatePart::GROUP_STATE,
            })
            .new_keyboard_notify(SelectEventsAuxNewKeyboardNotify {
                affect_new_keyboard: NKNDetail::KEYCODES,
                new_keyboard_details: NKNDetail::KEYCODES,
            });
        conn.xkb_select_events(
            u16::from(ID::USE_CORE_KBD),
            EventType::from(0u16),
            EventType::MAP_NOTIFY,
            MapPart::KEY_SYMS,
            MapPart::KEY_SYMS,
            &details,
        )?
        .check()?;
        let keys = read(&conn)?;
        Ok(Self {
            conn,
            news: !keys.is_empty(),
            keys,
            lost: false,
        })
    }

    fn lose(&mut self, why: &dyn std::fmt::Display) {
        log::warn!("keyboard layout: the X server is not asked any more: {why}");
        self.lost = true;
    }
}

/// What every place of the typing block has on it in the group in use.
fn read(conn: &RustConnection) -> Result<Vec<(Key, Printed)>, Failure> {
    let device = u16::from(ID::USE_CORE_KBD);
    let setup = conn.setup();
    let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
    let (none, no_vmods) = (MapPart::from(0u16), VMod::from(0u16));
    let map = conn
        .xkb_get_map(
            device,
            MapPart::KEY_SYMS,
            none,
            0,
            0,
            first,
            count,
            0,
            0,
            0,
            0,
            no_vmods,
            0,
            0,
            0,
            0,
            0,
            0,
        )?
        .reply()?;
    let group = u8::from(conn.xkb_get_state(device)?.reply()?.group);
    let keys = map.map.syms_rtrn.unwrap_or_default();
    let at = |place: Key| {
        let row = keycode(place)?.checked_sub(map.first_key_sym)?;
        let key = keys.get(usize::from(row))?;
        printed(key.group_info, key.width, &key.syms, group)
    };
    let places = PLACES.iter();
    Ok(places.filter_map(|p| Some((*p, at(*p)?))).collect())
}

impl KeyLayout for X11Layout {
    fn poll(&mut self) -> bool {
        let mut changed = false;
        while !self.lost {
            match self.conn.poll_for_event() {
                Ok(Some(
                    Event::XkbStateNotify(_)
                    | Event::XkbMapNotify(_)
                    | Event::XkbNewKeyboardNotify(_),
                )) => changed = true,
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => self.lose(&error),
            }
        }
        // Once, however many notices the server sent of one change.
        if changed && !self.lost {
            match read(&self.conn) {
                Ok(keys) if keys == self.keys => {}
                Ok(keys) => {
                    self.keys = keys;
                    self.news = true;
                }
                Err(error) => self.lose(&error),
            }
        }
        std::mem::take(&mut self.news)
    }

    fn printed(&self, position: Key) -> Option<Printed> {
        let at = self.keys.iter().find(|(place, _)| *place == position);
        at.map(|(_, key)| *key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(plain: char, shifted: Option<char>) -> Option<Printed> {
        Some(Printed { plain, shifted })
    }

    /// Two groups of two levels, a US and a French `q` key.
    const TWO: [u32; 4] = [0x71, 0x51, 0x61, 0x41];

    #[test]
    fn a_key_prints_the_two_levels_of_the_group_in_use() {
        assert_eq!(printed(2, 2, &TWO, 0), key('q', Some('Q')));
        assert_eq!(printed(2, 2, &TWO, 1), key('a', Some('A')));
        // Wider than two levels: the ones behind AltGr are passed over.
        let wide = [0x26, 0x31, 0xb9, 0xa1];
        assert_eq!(printed(1, 4, &wide, 0), key('&', Some('1')));
        // One level, and a level that types nothing.
        assert_eq!(printed(1, 1, &[0xb2], 0), key('²', None));
        assert_eq!(printed(1, 2, &[0xb2, 0], 0), key('²', None));
        // A dead key is its accent.
        assert_eq!(printed(1, 2, &[0xfe52, 0xfe57], 0), key('^', Some('¨')));
        // No group, no symbol, or fewer symbols than the entry says.
        assert_eq!(printed(0, 2, &[], 0), None);
        assert_eq!(printed(1, 2, &[0, 0x41], 0), None);
        assert_eq!(printed(2, 2, &TWO[..2], 1), None);
    }

    #[test]
    fn a_key_with_fewer_groups_takes_one_it_has() {
        // Wrapped around, unless the key says otherwise.
        assert_eq!(printed(2, 2, &TWO, 2), key('q', Some('Q')));
        assert_eq!(printed(2, 2, &TWO, 3), key('a', Some('A')));
        assert_eq!(printed(2 | CLAMP, 2, &TWO, 2), key('a', Some('A')));
        assert_eq!(printed(2 | CLAMP, 2, &TWO, 3), key('a', Some('A')));
        // Redirected to the group the key names, or to the first.
        let to_second = 2 | REDIRECT | (1 << 4);
        assert_eq!(printed(to_second, 2, &TWO, 3), key('a', Some('A')));
        let to_none = 2 | REDIRECT | (3 << 4);
        assert_eq!(printed(to_none, 2, &TWO, 3), key('q', Some('Q')));
    }
    /// The server itself, given a French, a German and a US and Russian
    /// keyboard in turn. On a private display, as it changes the server's
    /// keyboard:
    /// `xvfb-run -a cargo test -p dmm-gui --lib -- --ignored a_real_server`
    #[test]
    #[ignore = "changes the X server's keyboard layout: for a private display alone"]
    fn a_real_server_is_read_and_followed() {
        use x11rb::protocol::xkb::Group;
        use x11rb::protocol::xproto::ModMask;

        let set = |layout: &str| {
            let done = std::process::Command::new("setxkbmap").arg(layout).status();
            assert!(done.unwrap().success(), "setxkbmap {layout}");
        };
        // The server's notice of a change arrives a moment after it.
        let follows = |layout: &mut X11Layout| {
            (0..100).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                layout.poll()
            })
        };
        // Connected first: a server its last client leaves starts afresh,
        // and forgets the keyboard `setxkbmap` gave it.
        let mut layout = X11Layout::connect().unwrap();
        assert!(layout.poll());
        assert!(!layout.poll());
        set("fr");
        assert!(follows(&mut layout));
        assert_eq!(layout.printed(Key::Q), key('a', Some('A')));
        assert_eq!(layout.printed(Key::Num1), key('&', Some('1')));
        assert_eq!(layout.printed(Key::Minus), key(')', Some('°')));
        assert_eq!(layout.printed(Key::OpenBracket), key('^', Some('¨')));
        assert_eq!(layout.printed(Key::Period), key(':', Some('/')));
        assert_eq!(layout.printed(Key::F13), None);

        set("de");
        assert!(follows(&mut layout));
        assert_eq!(layout.printed(Key::Y), key('z', Some('Z')));
        assert_eq!(layout.printed(Key::Minus), key('ß', Some('?')));
        assert_eq!(layout.printed(Key::Equals), key('´', Some('`')));

        // Two groups, and a switch from the one to the other.
        set("us,ru");
        assert!(follows(&mut layout));
        assert_eq!(layout.printed(Key::Q), key('q', Some('Q')));
        let lock = |layout: &X11Layout, group: Group| {
            let none = ModMask::from(0u16);
            let device = u16::from(ID::USE_CORE_KBD);
            let conn = &layout.conn;
            let sent = conn.xkb_latch_lock_state(device, none, none, true, group, none, false, 0);
            sent.unwrap().check().unwrap();
        };
        lock(&layout, Group::M2);
        assert!(follows(&mut layout));
        assert_eq!(layout.printed(Key::Q), key('й', Some('Й')));
        assert_eq!(layout.printed(Key::Num1), key('1', Some('!')));
        lock(&layout, Group::M1);
        assert!(follows(&mut layout));
        assert_eq!(layout.printed(Key::Q), key('q', Some('Q')));
        set("us");
    }
}
