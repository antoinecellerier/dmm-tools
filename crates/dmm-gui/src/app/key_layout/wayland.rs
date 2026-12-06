//! The keyboard layout of a Wayland session: the keymap the compositor
//! hands every keyboard, and the layout of it that is in use.
//!
//! Both come as events of a `wl_keyboard`. The window's is winit's, which
//! shows neither, so the seat is asked for another one, on the window's
//! own connection: a compositor says which layout is in use only to the
//! client whose window has the keyboard's focus. The events wait on a
//! queue of our own, which winit's reading of the connection fills and a
//! poll empties. So the layout is known once the window has had the focus,
//! and what was read last stays while it has not.
//!
//! On GNOME in a Wayland session with a French AZERTY keyboard the labels
//! of the help and of the editor's chips read as the keyboard prints them,
//! the keys act, a switch of layout shows at once, and quitting leaves no
//! warning of libwayland's (the owner's run, #7).

use std::ffi::{CStr, c_void};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::ptr::NonNull;

use eframe::egui::Key;
use wayland_backend::client::Backend;
use wayland_client::protocol::wl_keyboard::{self, KeymapFormat, WlKeyboard};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};

use super::xkb::layouts_of;
use super::{KeyLayout, Printed};

/// The longest keymap that is read: a stock one is some 70 kB.
const LONGEST_KEYMAP: u32 = 1 << 20;
/// The versions of `wl_seat` and `wl_keyboard` that have a `release`.
const SEAT_RELEASES_FROM: u32 = 5;
const KEYBOARD_RELEASES_FROM: u32 = 3;

/// What the compositor has said so far.
#[derive(Default)]
struct Seen {
    /// The seat's keyboard, once it has one.
    keyboard: Option<(WlSeat, WlKeyboard)>,
    /// The keys of every layout of the keymap ([`layouts_of`]).
    layouts: Vec<Vec<(Key, Printed)>>,
    /// Which of them is in use.
    group: u32,
    /// Whether this is news to the caller of [`KeyLayout::poll`].
    news: bool,
}

impl Seen {
    fn keymap(&mut self, layouts: Vec<Vec<(Key, Printed)>>) {
        self.news |= layouts != self.layouts;
        self.layouts = layouts;
    }

    fn group(&mut self, group: u32) {
        self.news |= group != self.group && !self.layouts.is_empty();
        self.group = group;
    }

    fn printed(&self, position: Key) -> Option<Printed> {
        let count = u32::try_from(self.layouts.len()).ok()?;
        let layout = self
            .layouts
            .get(usize::try_from(self.group.checked_rem(count)?).ok()?)?;
        let at = layout.iter().find(|(place, _)| *place == position);
        at.map(|(_, key)| *key)
    }
}

impl Dispatch<WlRegistry, ()> for Seen {
    fn event(
        _: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "wl_seat"
        {
            registry.bind::<WlSeat, _, _>(name, version.min(SEAT_RELEASES_FROM), queue, ());
        }
    }
}

impl Dispatch<WlSeat, ()> for Seen {
    fn event(
        seen: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
            && has.contains(Capability::Keyboard)
            && seen.keyboard.is_none()
        {
            seen.keyboard = Some((seat.clone(), seat.get_keyboard(queue, ())));
        }
    }
}

/// The text of the keymap in `file`, `size` bytes with their closing NUL.
fn keymap_text(file: &File, size: u32) -> Option<Vec<u8>> {
    if size > LONGEST_KEYMAP {
        return None;
    }
    let mut text = vec![0; usize::try_from(size).ok()?];
    file.read_exact_at(&mut text, 0).ok()?;
    // Closed here too, should the compositor have left it open.
    text.push(0);
    Some(text)
}

impl Dispatch<WlKeyboard, ()> for Seen {
    fn event(
        seen: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                let text = keymap_text(&File::from(fd), size);
                let text = text.as_deref().map(CStr::from_bytes_until_nul);
                match text.and_then(Result::ok).and_then(layouts_of) {
                    Some(layouts) => seen.keymap(layouts),
                    None => log::info!("keyboard layout: the compositor's keymap is not read"),
                }
            }
            wl_keyboard::Event::Modifiers { group, .. } => seen.group(group),
            _ => {}
        }
    }
}

/// The keyboard layout a Wayland compositor has in use.
pub(super) struct WaylandLayout {
    conn: Connection,
    queue: EventQueue<Seen>,
    seen: Seen,
    lost: bool,
}

impl WaylandLayout {
    /// On the connection of `display`, the `wl_display` of the window.
    #[expect(
        unsafe_code,
        reason = "the window's connection is winit's, known by its pointer alone"
    )]
    pub(super) fn of_window(display: NonNull<c_void>) -> Self {
        // SAFETY: `display` is the live `wl_display` winit drew the window
        // on, from the window's own display handle; it is the event
        // loop's, which outlives the app and this with it. A display takes
        // any number of queues, which is what libwayland has them for, and
        // egui's clipboard shares the same one the same way.
        let backend = unsafe { Backend::from_foreign_display(display.as_ptr().cast()) };
        Self::on(Connection::from_backend(backend))
    }

    fn on(conn: Connection) -> Self {
        let queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());
        Self {
            conn,
            queue,
            seen: Seen::default(),
            lost: false,
        }
    }
}

impl KeyLayout for WaylandLayout {
    fn poll(&mut self) -> bool {
        if !self.lost {
            // What winit's reading of the connection left for us, and
            // what that made us ask.
            let done = self.queue.dispatch_pending(&mut self.seen);
            let done = done.map_err(|e| e.to_string());
            let done = done.and_then(|_| self.conn.flush().map_err(|e| e.to_string()));
            if let Err(error) = done {
                log::warn!("keyboard layout: the compositor is not asked any more: {error}");
                self.lost = true;
            }
        }
        std::mem::take(&mut self.seen.news)
    }

    fn printed(&self, position: Key) -> Option<Printed> {
        self.seen.printed(position)
    }
}

impl Drop for WaylandLayout {
    /// Give the keyboard and the seat back: the connection lives on.
    fn drop(&mut self) {
        if let Some((seat, keyboard)) = self.seen.keyboard.take() {
            if keyboard.version() >= KEYBOARD_RELEASES_FROM {
                keyboard.release();
            }
            if seat.version() >= SEAT_RELEASES_FROM {
                seat.release();
            }
            let _ = self.conn.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(q: char) -> Vec<(Key, Printed)> {
        let shifted = Some(q.to_ascii_uppercase());
        vec![(Key::Q, Printed { plain: q, shifted })]
    }

    #[test]
    fn the_layout_in_use_is_the_keymaps_group() {
        let mut seen = Seen::default();
        let plain = |seen: &Seen| seen.printed(Key::Q).map(|key| key.plain);
        // Nothing is known before the first keymap, whatever the group.
        seen.group(1);
        assert!(!std::mem::take(&mut seen.news));
        assert_eq!(plain(&seen), None);
        seen.keymap(vec![layout('q'), layout('a')]);
        assert!(std::mem::take(&mut seen.news));
        assert_eq!(plain(&seen), Some('a'));
        seen.group(0);
        assert!(std::mem::take(&mut seen.news));
        assert_eq!(plain(&seen), Some('q'));
        assert_eq!(seen.printed(Key::W), None);
        // The same again is no news.
        seen.group(0);
        seen.keymap(vec![layout('q'), layout('a')]);
        assert!(!std::mem::take(&mut seen.news));
        // A keymap of fewer layouts than the group in use.
        seen.group(1);
        seen.keymap(vec![layout('z')]);
        assert!(std::mem::take(&mut seen.news));
        assert_eq!(plain(&seen), Some('z'));
    }

    #[test]
    fn a_keymap_is_read_whole_and_closed() {
        use std::io::Write;

        let path = std::env::temp_dir().join(format!("dmm-gui-keymap-{}", std::process::id()));
        File::create(&path)
            .unwrap()
            .write_all(b"xkb_keymap")
            .unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(keymap_text(&file, 3).unwrap(), b"xkb\0");
        assert_eq!(keymap_text(&file, 11), None);
        assert_eq!(keymap_text(&file, LONGEST_KEYMAP + 1), None);
        std::fs::remove_file(path).unwrap();
    }

    /// The compositor itself, on a connection of the test's own: it hands
    /// the keymap out without a window, though not the layout in use. In
    /// a session whose first layout is French, as a sway nested in a
    /// private X server with `input * xkb_layout fr` is:
    /// `cargo test -p dmm-gui --lib -- --ignored a_real_compositor`
    #[test]
    #[ignore = "needs a Wayland compositor whose first layout is French"]
    fn a_real_compositor_hands_out_its_keymap() {
        let mut layout = WaylandLayout::on(Connection::connect_to_env().unwrap());
        assert_eq!(layout.printed(Key::Q), None);
        // The registry, the seat, the keyboard and its keymap.
        for _ in 0..4 {
            layout.queue.roundtrip(&mut layout.seen).unwrap();
        }
        assert!(layout.poll());
        let key = |plain, shifted| Some(Printed { plain, shifted });
        assert_eq!(layout.printed(Key::Q), key('a', Some('A')));
        assert_eq!(layout.printed(Key::Num1), key('&', Some('1')));
        assert_eq!(layout.printed(Key::OpenBracket), key('^', Some('¨')));
    }
}
