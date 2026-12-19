//! Global keys on a Wayland session: the desktop portal's
//! `org.freedesktop.portal.GlobalShortcuts`, which GNOME, KDE and Hyprland
//! have and the wlroots compositors and COSMIC have not.
//!
//! The portal is nothing like a key grab. The app hands the desktop a set
//! of shortcuts, each an id, a description and the key it would like; the
//! desktop shows the user a dialog of its own, in which each can be taken
//! as asked, given another key or dropped; its answer lists what was bound,
//! every key in the desktop's own words. A set is bound once for a session
//! of the portal's, so another set is another session, and the dialog
//! again if the desktop does not remember its answer.
//!
//! A shortcut may be asked for with no key at all, and the desktop then has
//! the user choose one: how a global key is added here, since a key first
//! pressed in the editor would only be chosen again in the desktop's dialog
//! (`Trigger::Desktop`). The desktop keeps its record of an app's shortcuts
//! past the session, by the app's id and each shortcut's, and the app
//! cannot clear it: from version 2 of the portal the desktop can be asked
//! to show its settings for them (`ConfigureShortcuts`), before that only
//! to ask again. A shortcut it has a record of is bound from it with no
//! dialog, which is what a restart wants and a key removed and added again
//! does not: such a key is named by a token of its own
//! ([`PortalKeys::set`]).
//!
//! [`PortalKeys`] is the window's half: it collects the keys asked for,
//! sends the set when a round of calls is made, and turns the answers into
//! the events of a [`Backend`]. The other half is a thread that talks to
//! the portal over D-Bus ([`serve`]) through the [`Desktop`] it is handed,
//! so the window never waits for the bus, let alone for the user.
//!
//! Binding and activation work on GNOME in a Wayland session, its dialog
//! has the user choose the key of a shortcut asked for without one, a key
//! removed and added again brings the dialog back, and a dialog cancelled
//! takes the key with it and is not shown at the next start (#7). Binding and
//! activation work on KDE Plasma 6 in a Wayland session too (#76). What is
//! untested is in `docs/verification-backlog.md`.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use ashpd::desktop::global_shortcuts::{
    Activated, ConfigureShortcutsOptions, GlobalShortcuts, NewShortcut, Shortcut as Bound,
    ShortcutsChanged,
};
use ashpd::desktop::{ResponseError, Session};
use ashpd::zbus;
use eframe::egui;
use futures_lite::{Stream, StreamExt, future};

use super::{Answer, Ask, Backend, Change, Chord, Event, KeyId, Picked, Refusal};

/// The name the portal knows the app by: the one its desktop entry is
/// installed under (`desktop_entry.rs`) and the window's app id, which is
/// how the desktop's dialog comes to say whose shortcuts they are.
const APP_ID: &str = "dmm-tools";

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const DESKTOP_PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";

/// The orders waiting for the thread at most: it only binds the newest set.
const SETS: usize = 4;
/// The first version of the portal that shows its settings for an app's
/// shortcuts when asked.
const CONFIGURES_FROM: u32 = 2;
/// What is waiting for the window at most; more is a key stuck down, and
/// is dropped.
const QUEUE: usize = 64;
/// How long the window waits, as it closes, for the thread to close the
/// portal's session. The portal closes it anyway when the app is gone.
const CLOSE_WAIT: Duration = Duration::from_millis(300);
/// The desktop's words for a key are drawn on a chip: no longer than this.
const GRANT_CHARS: usize = 40;

/// One shortcut as the desktop is asked for it.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Named {
    /// What the desktop knows it by, and reports its presses as: the
    /// action's id, numbered from an action's second key on
    /// (`toggle_recording`, `toggle_recording#2`), or the id and the token
    /// of a key the desktop picked (`toggle_recording~1a2b3c4d`).
    name: String,
    description: String,
    /// The key to prefer, or none where the desktop is to choose.
    trigger: Option<String>,
}

/// One shortcut as the desktop bound it: its name, and the key in the
/// desktop's words.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Grant {
    name: String,
    trigger: String,
}

/// A set to bind in place of whatever is bound, the empty set to bind
/// nothing.
#[derive(Debug)]
struct Bind {
    /// Which set an answer is about.
    serial: u64,
    set: Vec<Named>,
}

/// What the window asks of the thread.
#[derive(Debug)]
enum Order {
    Bind(Bind),
    /// Have the desktop show its settings for the shortcuts bound.
    Configure,
}

/// What the thread tells the window.
#[derive(Debug, PartialEq)]
enum Reply {
    /// This session has no portal for global keys. The thread has ended.
    Unavailable(String),
    /// The portal is there, in this version of its interface.
    Found(u32),
    /// The desktop's answer to the set `serial`: what it bound of it.
    Bound {
        serial: u64,
        outcome: Result<Vec<Grant>, Refusal>,
    },
    /// The shortcut of that name was pressed.
    Activated(String),
    /// The user gave these shortcuts other keys in the desktop's settings.
    Changed(Vec<Grant>),
    /// The bus is gone, or the thread with it.
    Died(String),
}

/// What the desktop sends unasked.
enum Signal {
    Activated(String),
    Changed(Vec<Grant>),
    /// Nothing more will come: the connection is gone.
    Ended,
}

/// The portal as the thread uses it, apart from D-Bus for the tests.
trait Desktop {
    /// Open a session. There is none, or it was closed.
    async fn open(&mut self) -> Result<(), Refusal>;
    /// Bind `set` in the open session and wait for the desktop's answer,
    /// which is the user's where it shows its dialog.
    async fn bind(&mut self, set: &[Named]) -> Result<Vec<Grant>, Refusal>;
    /// Close the session, if one is open: its shortcuts are given back and
    /// a dialog still up is taken down.
    async fn close(&mut self);
    /// Have the desktop show its settings for the open session's
    /// shortcuts.
    async fn configure(&mut self);
    /// Wait for the next thing the desktop has to say.
    async fn signal(&mut self) -> Signal;
}

/// Bind every set that arrives on `orders`, the newest only where several
/// wait, and pass on what the desktop says, until the window closes its
/// end or the desktop its own.
///
/// The portal lets a session bind once, so each set gets a session of its
/// own and the one before is closed first. Only the wait for the answer is
/// given up for a newer set; closing and opening are seen through. The
/// desktop's settings are asked for between sets: while it is being asked
/// for one its dialog is up already, and the order is dropped.
async fn serve<D: Desktop>(
    desktop: &mut D,
    orders: &async_channel::Receiver<Order>,
    tell: &dyn Fn(Reply),
) {
    enum Idle {
        Order(Option<Order>),
        Signal(Signal),
    }
    enum Asked {
        Bound(Result<Vec<Grant>, Refusal>),
        Newer(Option<Bind>),
    }
    // The next set to bind, as it arrives: every order before it is over.
    let newer = || async {
        loop {
            match orders.recv().await {
                Ok(Order::Bind(bind)) => return Some(bind),
                Ok(Order::Configure) => {}
                Err(_) => return None,
            }
        }
    };
    let mut waiting = None;
    loop {
        let next = match waiting.take() {
            Some(bind) => Idle::Order(Some(Order::Bind(bind))),
            None => {
                let order = async { Idle::Order(orders.recv().await.ok()) };
                let signal = async { Idle::Signal(desktop.signal().await) };
                future::or(order, signal).await
            }
        };
        let mut bind = match next {
            Idle::Order(Some(Order::Bind(bind))) => bind,
            Idle::Order(Some(Order::Configure)) => {
                desktop.configure().await;
                continue;
            }
            Idle::Order(None) => break,
            Idle::Signal(Signal::Activated(name)) => {
                tell(Reply::Activated(name));
                continue;
            }
            Idle::Signal(Signal::Changed(grants)) => {
                tell(Reply::Changed(grants));
                continue;
            }
            Idle::Signal(Signal::Ended) => {
                tell(Reply::Died("the desktop portal went away".to_owned()));
                return;
            }
        };
        while let Ok(order) = orders.try_recv() {
            if let Order::Bind(newer) = order {
                bind = newer;
            }
        }
        let serial = bind.serial;
        desktop.close().await;
        if bind.set.is_empty() {
            let outcome = Ok(Vec::new());
            tell(Reply::Bound { serial, outcome });
            continue;
        }
        if let Err(refusal) = desktop.open().await {
            let outcome = Err(refusal);
            tell(Reply::Bound { serial, outcome });
            continue;
        }
        let bound = async { Asked::Bound(desktop.bind(&bind.set).await) };
        let newer = async { Asked::Newer(newer().await) };
        match future::or(bound, newer).await {
            Asked::Bound(outcome) => tell(Reply::Bound { serial, outcome }),
            // Its dialog goes with its session, which the next round
            // closes.
            Asked::Newer(Some(newer)) => waiting = Some(newer),
            Asked::Newer(None) => break,
        }
    }
    desktop.close().await;
}

/// The portal over D-Bus.
struct Portal {
    shortcuts: GlobalShortcuts,
    session: Option<Session<GlobalShortcuts>>,
    activated: Pin<Box<dyn Stream<Item = Activated>>>,
    changed: Pin<Box<dyn Stream<Item = ShortcutsChanged>>>,
}

fn grants(bound: &[Bound]) -> Vec<Grant> {
    bound
        .iter()
        .map(|shortcut| Grant {
            name: shortcut.id().to_owned(),
            trigger: shortcut.trigger_description().to_owned(),
        })
        .collect()
}

impl Portal {
    /// Connect to the session's bus, or to the one at the address `bus`,
    /// and find the portal on it, or say why there are no global keys to
    /// be had.
    async fn connect(bus: Option<&str>) -> Result<Self, String> {
        let bus = match bus {
            None => zbus::Connection::session().await,
            Some(address) => match zbus::connection::Builder::address(address) {
                Ok(builder) => builder.build().await,
                Err(error) => Err(error),
            },
        }
        .map_err(|e| format!("no session bus: {e}"))?;
        // Before anything else is asked of the portal, which takes a name
        // only then. By hand: ashpd's own call wants a name with a dot in
        // it. A portal too old to have the registry names the app from
        // what started it instead.
        let options: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        let registered = bus
            .call_method(
                Some(DESKTOP),
                DESKTOP_PATH,
                Some("org.freedesktop.host.portal.Registry"),
                "Register",
                &(APP_ID, options),
            )
            .await;
        if let Err(error) = registered {
            log::info!("global keys: the desktop portal did not take the app's name: {error}");
        }
        // ashpd takes a portal that does not answer for version 1 of it.
        bus.call_method(
            Some(DESKTOP),
            DESKTOP_PATH,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(SHORTCUTS, "version"),
        )
        .await
        .map_err(|e| format!("the desktop has no portal for global shortcuts: {e}"))?;
        let shortcuts = GlobalShortcuts::with_connection(bus)
            .await
            .map_err(|e| e.to_string())?;
        let activated = shortcuts
            .receive_activated()
            .await
            .map_err(|e| e.to_string())?;
        let changed = shortcuts
            .receive_shortcuts_changed()
            .await
            .map_err(|e| e.to_string())?;
        log::info!(
            "global keys: asking the desktop portal, version {}",
            shortcuts.version()
        );
        Ok(Self {
            shortcuts,
            session: None,
            activated: Box::pin(activated),
            changed: Box::pin(changed),
        })
    }
}

impl Desktop for Portal {
    async fn open(&mut self) -> Result<(), Refusal> {
        match self.shortcuts.create_session(Default::default()).await {
            Ok(session) => {
                self.session = Some(session);
                Ok(())
            }
            Err(error) => {
                log::warn!("global keys: the desktop portal opened no session: {error}");
                Err(Refusal::Failed)
            }
        }
    }

    async fn bind(&mut self, set: &[Named]) -> Result<Vec<Grant>, Refusal> {
        let Some(session) = &self.session else {
            return Err(Refusal::Failed);
        };
        let asked: Vec<_> = set
            .iter()
            .map(|named| {
                NewShortcut::new(named.name.as_str(), named.description.as_str())
                    .preferred_trigger(named.trigger.as_deref())
            })
            .collect();
        log::debug!("global keys: asking the desktop for {asked:?}");
        // No window is named for the dialog to belong to: that takes a
        // handle of the window's surface, which eframe does not export.
        let answer = self
            .shortcuts
            .bind_shortcuts(session, &asked, None, Default::default())
            .await
            .and_then(|request| request.response());
        match answer {
            Ok(bound) => {
                log::debug!("global keys: the desktop bound {:?}", bound.shortcuts());
                Ok(grants(bound.shortcuts()))
            }
            // The user's own act, under either answer: GNOME says "other"
            // for a dialog cancelled, and no more (#7).
            Err(ashpd::Error::Response(ResponseError::Cancelled | ResponseError::Other)) => {
                log::info!("global keys: the desktop's dialog was dismissed");
                Err(Refusal::Denied)
            }
            Err(error) => {
                log::warn!("global keys: the desktop portal bound nothing: {error}");
                Err(Refusal::Failed)
            }
        }
    }

    async fn close(&mut self) {
        if let Some(session) = self.session.take()
            && let Err(error) = session.close().await
        {
            log::info!("global keys: the portal's session did not close: {error}");
        }
    }

    async fn configure(&mut self) {
        let Some(session) = &self.session else {
            log::info!("global keys: no session whose shortcuts the desktop could show");
            return;
        };
        log::debug!("global keys: asking the desktop for its shortcut settings");
        let options = ConfigureShortcutsOptions::default();
        let shown = self.shortcuts.configure_shortcuts(session, None, options);
        if let Err(error) = shown.await {
            log::warn!("global keys: the desktop did not show its shortcut settings: {error}");
        }
    }

    async fn signal(&mut self) -> Signal {
        let Self {
            activated, changed, ..
        } = self;
        let activated = async {
            match activated.next().await {
                Some(press) => Signal::Activated(press.shortcut_id().to_owned()),
                None => Signal::Ended,
            }
        };
        let changed = async {
            match changed.next().await {
                Some(change) => {
                    log::debug!("global keys: the desktop changed {:?}", change.shortcuts());
                    Signal::Changed(grants(change.shortcuts()))
                }
                None => Signal::Ended,
            }
        };
        future::or(activated, changed).await
    }
}

/// The thread's whole life: find the portal, on the session's bus or the
/// one at `bus`, then [`serve`] it.
fn run(
    bus: Option<&str>,
    orders: &async_channel::Receiver<Order>,
    replies: &SyncSender<Reply>,
    ctx: &egui::Context,
) {
    // A full queue drops what there was to tell: the window is not
    // reading, and a press it reads a minute late is worse than one lost.
    let tell = |reply| {
        let _ = replies.try_send(reply);
        // The window may be drawing nothing: another app has the focus.
        ctx.request_repaint();
    };
    let talk = AssertUnwindSafe(|| {
        future::block_on(async {
            match Portal::connect(bus).await {
                Ok(mut portal) => {
                    tell(Reply::Found(portal.shortcuts.version()));
                    serve(&mut portal, orders, &tell).await;
                }
                Err(why) => tell(Reply::Unavailable(why)),
            }
        });
    });
    if catch_unwind(talk).is_err() {
        tell(Reply::Died(
            "the thread that asks the desktop panicked".to_owned(),
        ));
    }
}

/// One key the window asked for.
struct Want {
    id: KeyId,
    chord: Chord,
    action: &'static str,
    description: String,
}

/// One shortcut of the set the desktop was last sent.
struct Sent {
    id: KeyId,
    chord: Chord,
    named: Named,
    /// Whether the desktop's answer left it out.
    denied: bool,
}

pub(super) struct PortalKeys {
    orders: async_channel::Sender<Order>,
    replies: Receiver<Reply>,
    /// The keys asked for, in the order they were.
    wanted: Vec<Want>,
    /// The set the desktop has, or is being asked for: `serial`'s.
    sent: Vec<Sent>,
    serial: u64,
    /// Whether `wanted` changed since a set was sent.
    changed: bool,
    /// Whether nothing can be asked of the desktop any more.
    dead: bool,
    /// The version of the portal's interface, once the thread found it.
    version: Option<u32>,
}

impl PortalKeys {
    /// Start the thread that looks for the portal and talks to it, on the
    /// session's bus or the one at the address `bus`. That there is none
    /// is said later, by [`Event::Gone`]. `ctx` is woken when the desktop
    /// has something to say.
    pub(super) fn start(ctx: egui::Context, bus: Option<String>) -> Result<Self, String> {
        let (keys, orders, replies) = Self::unconnected();
        std::thread::Builder::new()
            .name("global-keys".to_owned())
            .spawn(move || run(bus.as_deref(), &orders, &replies, &ctx))
            .map_err(|e| e.to_string())?;
        Ok(keys)
    }

    /// The window's half, and the ends a thread takes.
    fn unconnected() -> (Self, async_channel::Receiver<Order>, SyncSender<Reply>) {
        let (orders, thread_orders) = async_channel::bounded(SETS);
        let (thread_replies, replies) = sync_channel(QUEUE);
        let keys = Self {
            orders,
            replies,
            wanted: Vec::new(),
            sent: Vec::new(),
            serial: 0,
            changed: false,
            dead: false,
            version: None,
        };
        (keys, thread_orders, thread_replies)
    }

    /// The keys wanted as the set to send: each under its action's id, an
    /// action's further keys numbered.
    ///
    /// A key the desktop picked that has a token is named by it instead
    /// (`Token` in `shortcuts/chord.rs`): the desktop answers a name it
    /// remembers from memory, so a key added anew needs a name it has
    /// never seen to be asked about at all, and the same one from then
    /// on. It still counts among its action's keys, so that the numbers of
    /// the others are what they were before there were tokens.
    fn set(&self) -> Vec<Sent> {
        let mut seen: HashMap<&str, usize> = HashMap::new();
        self.wanted
            .iter()
            .map(|want| {
                let nth = seen.entry(want.action).or_default();
                *nth += 1;
                let name = match (want.chord.desktops_token(), *nth) {
                    (Some(token), _) => format!("{}~{}", want.action, token.written()),
                    (None, 1) => want.action.to_owned(),
                    (None, nth) => format!("{}#{nth}", want.action),
                };
                Sent {
                    id: want.id,
                    chord: want.chord,
                    named: Named {
                        name,
                        description: want.description.clone(),
                        trigger: trigger::preferred(want.chord),
                    },
                    denied: false,
                }
            })
            .collect()
    }

    fn die(&mut self, why: &str) {
        if !self.dead {
            log::warn!("global keys: the desktop portal is lost: {why}");
            self.dead = true;
        }
    }

    /// What the desktop made of `sent`'s key in `grant`: held, and as
    /// which key if its words name another than the one asked for.
    fn granted(sent: &mut Sent, grant: &Grant) -> Event {
        sent.denied = false;
        let words = grant.trigger.trim();
        // No words at all is a desktop that binds keys elsewhere than in a
        // dialog: nothing says the key is another.
        let other = !words.is_empty() && !trigger::names(words, sent.chord);
        let granted_as = other.then(|| {
            if let Some(chord) = trigger::accelerator_in(words) {
                return Picked::Key(chord);
            }
            let mut shown: String = words.chars().take(GRANT_CHARS).collect();
            if words.chars().count() > GRANT_CHARS {
                shown.push('\u{2026}');
            }
            Picked::Words(shown)
        });
        Event::Granted(sent.id, granted_as)
    }
}

impl Backend for PortalKeys {
    fn register(&mut self, id: KeyId, key: &Ask<'_>) -> Result<Answer, Refusal> {
        if self.dead {
            return Err(Refusal::Failed);
        }
        self.wanted.push(Want {
            id,
            chord: key.chord,
            action: key.action,
            description: key.description.to_owned(),
        });
        self.changed = true;
        Ok(Answer::Wait)
    }

    fn unregister(&mut self, id: KeyId) {
        self.wanted.retain(|want| want.id != id);
        // One the desktop left out is not in its session: without it the
        // set stands as bound, and nothing is asked again.
        self.sent.retain(|sent| sent.id != id || !sent.denied);
        self.changed = true;
    }

    fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        let queued: Vec<_> = self.replies.try_iter().take(QUEUE).collect();
        for reply in queued {
            match reply {
                Reply::Unavailable(why) => {
                    log::info!("global keys: {why}");
                    self.dead = true;
                    return vec![Event::Gone];
                }
                Reply::Found(version) => self.version = Some(version),
                Reply::Bound { serial, outcome } if serial == self.serial => match outcome {
                    Ok(grants) => {
                        for sent in &mut self.sent {
                            let grant = grants.iter().find(|g| g.name == sent.named.name);
                            events.push(match grant {
                                Some(grant) => Self::granted(sent, grant),
                                None => {
                                    sent.denied = true;
                                    Event::Lost(sent.id, Refusal::Denied)
                                }
                            });
                        }
                    }
                    Err(refusal) => {
                        for sent in &mut self.sent {
                            sent.denied = refusal == Refusal::Denied;
                            events.push(Event::Lost(sent.id, refusal));
                        }
                    }
                },
                // The answer to a set another has replaced since.
                Reply::Bound { .. } => {}
                Reply::Activated(name) => {
                    let pressed = self
                        .sent
                        .iter()
                        .find(|sent| sent.named.name == name && !sent.denied);
                    events.extend(pressed.map(|sent| Event::Pressed(sent.id)));
                }
                // Those it lists; what it says of the others, if anything,
                // the portal does not define.
                Reply::Changed(grants) => {
                    for grant in &grants {
                        let sent = self.sent.iter_mut().find(|s| s.named.name == grant.name);
                        events.extend(sent.map(|sent| Self::granted(sent, grant)));
                    }
                }
                Reply::Died(why) => self.die(&why),
            }
        }
        // Every key asked for, sent or not: none is answered any more.
        if self.dead {
            self.sent.clear();
            let lost = std::mem::take(&mut self.wanted);
            events.extend(lost.iter().map(|w| Event::Lost(w.id, Refusal::Failed)));
        }
        events
    }

    fn lends(&self) -> bool {
        false
    }

    fn settle(&mut self) {
        if !std::mem::take(&mut self.changed) || self.dead {
            return;
        }
        let set = self.set();
        let same = |a: &Sent, b: &Sent| a.id == b.id && a.named == b.named;
        if set.len() == self.sent.len() && set.iter().zip(&self.sent).all(|(a, b)| same(a, b)) {
            return;
        }
        let bind = Bind {
            serial: self.serial + 1,
            set: set.iter().map(|sent| sent.named.clone()).collect(),
        };
        match self.orders.try_send(Order::Bind(bind)) {
            Ok(()) => {
                self.serial += 1;
                self.sent = set;
            }
            // The thread is behind: the next round tries again.
            Err(async_channel::TrySendError::Full(_)) => self.changed = true,
            // The thread has ended, and said why in its last reply.
            Err(async_channel::TrySendError::Closed(_)) => self.dead = true,
        }
    }

    /// The desktop picks the key of a shortcut asked for without one, and
    /// of any other if the user says so in its dialog. Until the thread has
    /// found the portal, it is taken for the older one.
    fn picks(&self) -> Option<Change> {
        Some(match self.version {
            Some(version) if version >= CONFIGURES_FROM => Change::Settings,
            _ => Change::AskAgain,
        })
    }

    fn change(&mut self, how: Change) {
        match how {
            // Dropped where the thread is behind: it is binding a set, and
            // the desktop's dialog is up.
            Change::Settings => {
                let _ = self.orders.try_send(Order::Configure);
            }
            // The set as it stands, in a session of its own: sent by the
            // round's `settle`.
            Change::AskAgain => {
                self.sent.clear();
                self.changed = true;
            }
        }
    }
}

impl Drop for PortalKeys {
    /// Tell the thread to close the portal's session and give it a moment
    /// to: it ends when the window's end of `orders` is closed, and its end
    /// of `replies` with it.
    fn drop(&mut self) {
        self.orders.close();
        let start = Instant::now();
        loop {
            let waited = Instant::now()
                .checked_duration_since(start)
                .unwrap_or(CLOSE_WAIT);
            let Some(left) = CLOSE_WAIT.checked_sub(waited) else {
                return;
            };
            if self.replies.recv_timeout(left).is_err() {
                return;
            }
        }
    }
}

mod trigger;

#[cfg(test)]
mod tests;
