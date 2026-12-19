//! The portal's two halves without D-Bus: the window's against the ends of
//! its channels, the thread's against a desktop that follows a script.

use std::cell::RefCell;
use std::collections::VecDeque;

use eframe::egui::{Key, Modifiers};

use super::*;
use crate::app::shortcuts::Shortcut;
use crate::app::shortcuts::global_keys::fake::words;
use crate::app::shortcuts::global_keys::{GlobalKeys, KeyState};
use crate::app::test_support::keymap_of;

fn bare(key: Key) -> Chord {
    Chord::new(Modifiers::NONE, key)
}

fn ctrl_alt(key: Key) -> Chord {
    Chord::new(Modifiers::COMMAND | Modifiers::ALT, key)
}

fn ask(chord: Chord, action: &'static str) -> Ask<'static> {
    Ask {
        chord,
        position: None,
        action,
        description: "What it does",
    }
}

fn named(name: &str, trigger: Option<&str>) -> Named {
    Named {
        name: name.to_owned(),
        description: "What it does".to_owned(),
        trigger: trigger.map(str::to_owned),
    }
}

fn grant(name: &str, trigger: &str) -> Grant {
    Grant {
        name: name.to_owned(),
        trigger: trigger.to_owned(),
    }
}

/// The window's half and the thread's ends of its channels.
struct Window {
    keys: PortalKeys,
    binds: async_channel::Receiver<Order>,
    replies: SyncSender<Reply>,
}

/// The sets among `orders`.
fn sets_of(orders: impl Iterator<Item = Order>) -> Vec<Bind> {
    orders
        .filter_map(|order| match order {
            Order::Bind(bind) => Some(bind),
            Order::Configure => None,
        })
        .collect()
}

impl Window {
    fn new() -> Self {
        let (keys, binds, replies) = PortalKeys::unconnected();
        Self {
            keys,
            binds,
            replies,
        }
    }

    /// The sets sent since the last call.
    fn sent(&self) -> Vec<Vec<Named>> {
        sets_of(std::iter::from_fn(|| self.binds.try_recv().ok()))
            .into_iter()
            .map(|bind| bind.set)
            .collect()
    }

    /// The desktop's answer to the set last sent.
    fn answer(&mut self, outcome: Result<Vec<Grant>, Refusal>) -> Vec<Event> {
        let serial = self.keys.serial;
        self.say(Reply::Bound { serial, outcome })
    }

    fn say(&mut self, reply: Reply) -> Vec<Event> {
        self.replies.send(reply).unwrap();
        self.keys.poll()
    }

    /// F13 for recording and Ctrl+Alt+M for a marker, asked for and sent.
    fn with_two_keys() -> Self {
        let mut window = Self::new();
        for (id, key) in [
            (1, ask(bare(Key::F13), "toggle_recording")),
            (2, ask(ctrl_alt(Key::M), "add_marker")),
        ] {
            assert_eq!(window.keys.register(id, &key), Ok(Answer::Wait));
        }
        window.keys.settle();
        assert_eq!(window.sent().len(), 1);
        window
    }
}

#[test]
fn the_keys_of_a_round_are_sent_as_one_set() {
    let mut window = Window::new();
    assert!(!window.keys.lends());
    for (id, key) in [
        (1, ask(bare(Key::F13), "toggle_recording")),
        (2, ask(ctrl_alt(Key::M), "add_marker")),
        (3, ask(bare(Key::F14), "toggle_recording")),
        (4, ask(bare(Key::MediaPlayPause), "meter:hold")),
    ] {
        assert_eq!(window.keys.register(id, &key), Ok(Answer::Wait));
    }
    assert_eq!(window.sent(), [] as [Vec<Named>; 0], "sent before settled");
    window.keys.settle();
    assert_eq!(
        window.sent(),
        [vec![
            named("toggle_recording", Some("F13")),
            named("add_marker", Some("CTRL+ALT+m")),
            // An action's second key, and a key the desktop has to choose.
            named("toggle_recording#2", Some("F14")),
            named("meter:hold", None),
        ]]
    );
    // The same set is not sent twice.
    window.keys.settle();
    window.keys.settle();
    assert_eq!(window.sent(), [] as [Vec<Named>; 0]);
}

#[test]
fn the_answer_says_which_keys_are_held_and_as_what() {
    let mut window = Window::with_two_keys();
    let events = window.answer(Ok(vec![
        grant("toggle_recording", "F13"),
        grant("add_marker", "Ctrl+Alt+T"),
    ]));
    assert_eq!(
        events,
        [
            Event::Granted(1, None),
            Event::Granted(2, Some(words("Ctrl+Alt+T"))),
        ]
    );
    // Another key in GNOME's sentence, read as a key.
    let events = window.say(Reply::Changed(vec![grant(
        "add_marker",
        "Press <Shift><Super>e",
    )]));
    assert_eq!(
        events,
        [Event::Granted(
            2,
            Some(Picked::Key(Chord::parse("Super+Shift+E").expect("a chord")))
        )]
    );
    // The key as asked for, in a desktop's other spelling.
    let events = window.say(Reply::Changed(vec![grant("add_marker", "<Control><Alt>m")]));
    assert_eq!(events, [Event::Granted(2, None)]);
}

#[test]
fn a_shortcut_left_out_of_the_answer_is_denied() {
    let mut window = Window::with_two_keys();
    let events = window.answer(Ok(vec![grant("add_marker", "CTRL+ALT+m")]));
    assert_eq!(
        events,
        [Event::Lost(1, Refusal::Denied), Event::Granted(2, None)]
    );
    // Its presses, should the desktop send any, are nobody's.
    assert_eq!(window.say(Reply::Activated("toggle_recording".into())), []);
    assert_eq!(
        window.say(Reply::Activated("add_marker".into())),
        [Event::Pressed(2)]
    );
    assert_eq!(window.say(Reply::Activated("no_such".into())), []);
}

/// Without the key the desktop left out, its session is as it should be:
/// taking that key away is no reason to show the dialog again.
#[test]
fn removing_a_denied_key_asks_nothing_and_adding_one_asks_again() {
    let mut window = Window::with_two_keys();
    window.answer(Ok(vec![grant("add_marker", "CTRL+ALT+m")]));
    window.keys.unregister(1);
    window.keys.settle();
    assert_eq!(window.sent(), [] as [Vec<Named>; 0]);

    assert_eq!(
        window
            .keys
            .register(3, &ask(bare(Key::F13), "toggle_recording")),
        Ok(Answer::Wait)
    );
    window.keys.settle();
    assert_eq!(
        window.sent(),
        [vec![
            named("add_marker", Some("CTRL+ALT+m")),
            named("toggle_recording", Some("F13")),
        ]]
    );
}

#[test]
fn a_dismissed_dialog_denies_every_key() {
    let mut window = Window::with_two_keys();
    let events = window.answer(Err(Refusal::Denied));
    assert_eq!(
        events,
        [
            Event::Lost(1, Refusal::Denied),
            Event::Lost(2, Refusal::Denied)
        ]
    );
    // Neither is in a session: removing them sends nothing.
    window.keys.unregister(1);
    window.keys.unregister(2);
    window.keys.settle();
    assert_eq!(window.sent(), [] as [Vec<Named>; 0]);
}

#[test]
fn a_held_key_removed_sends_the_set_without_it() {
    let mut window = Window::with_two_keys();
    window.answer(Ok(vec![
        grant("toggle_recording", "F13"),
        grant("add_marker", "CTRL+ALT+m"),
    ]));
    window.keys.unregister(1);
    window.keys.settle();
    assert_eq!(
        window.sent(),
        [vec![named("add_marker", Some("CTRL+ALT+m"))]]
    );
    // The last one removed: the empty set, which closes the session.
    window.keys.unregister(2);
    window.keys.settle();
    assert_eq!(window.sent(), [vec![]]);
}

#[test]
fn the_answer_to_a_set_since_replaced_is_ignored() {
    let mut window = Window::with_two_keys();
    let stale = window.keys.serial;
    window.keys.unregister(2);
    window.keys.settle();
    let events = window.say(Reply::Bound {
        serial: stale,
        outcome: Ok(vec![
            grant("toggle_recording", "F13"),
            grant("add_marker", "F1"),
        ]),
    });
    assert_eq!(events, []);
    assert_eq!(
        window.answer(Ok(vec![grant("toggle_recording", "F13")])),
        [Event::Granted(1, None)]
    );
}

#[test]
fn the_desktops_words_are_kept_short_and_none_is_no_other_key() {
    let mut window = Window::with_two_keys();
    let long = "A".repeat(200);
    let events = window.answer(Ok(vec![
        grant("toggle_recording", &long),
        grant("add_marker", "  "),
    ]));
    let Event::Granted(1, Some(Picked::Words(shown))) = &events[0] else {
        panic!("{events:?}");
    };
    assert_eq!(shown.chars().count(), GRANT_CHARS + 1);
    assert!(shown.ends_with('\u{2026}'));
    assert_eq!(events[1], Event::Granted(2, None));
}

#[test]
fn a_session_without_the_portal_is_gone() {
    let mut window = Window::with_two_keys();
    let events = window.say(Reply::Unavailable("no session bus".into()));
    assert_eq!(events, [Event::Gone]);
    assert_eq!(
        window.keys.register(3, &ask(bare(Key::F15), "pause")),
        Err(Refusal::Failed)
    );
}

#[test]
fn a_lost_bus_loses_every_key() {
    let mut window = Window::with_two_keys();
    window.answer(Ok(vec![grant("toggle_recording", "F13")]));
    let events = window.say(Reply::Died("the bus went away".into()));
    assert_eq!(
        events,
        [
            Event::Lost(1, Refusal::Failed),
            Event::Lost(2, Refusal::Failed)
        ]
    );
    window.keys.unregister(1);
    window.keys.settle();
    assert_eq!(window.sent(), [] as [Vec<Named>; 0]);
}

/// A thread that ended, as one that could not be started, is a failure and
/// not a wait for ever.
#[test]
fn a_thread_that_ended_fails_the_keys() {
    let mut window = Window::new();
    window.binds.close();
    assert_eq!(
        window.keys.register(1, &ask(bare(Key::F13), "pause")),
        Ok(Answer::Wait)
    );
    window.keys.settle();
    assert_eq!(window.keys.poll(), [Event::Lost(1, Refusal::Failed)]);
    assert_eq!(
        window.keys.register(2, &ask(bare(Key::F14), "pause")),
        Err(Refusal::Failed)
    );
}

fn label(shortcut: Shortcut) -> String {
    format!("Do {}", shortcut.id())
}

/// Through [`GlobalKeys`], as the app drives it: the keys of the settings
/// are one set and one dialog at startup, and nothing is asked of the
/// desktop while the editor waits for a key.
#[test]
fn the_settings_keys_are_bound_once_and_not_while_the_editor_waits() {
    let (portal, binds, replies) = PortalKeys::unconnected();
    let mut keys = GlobalKeys::with(Box::new(portal));
    let saved = keymap_of(&[
        ("toggle_recording", &["Ctrl+R", "Global+F13"]),
        ("add_marker", &["Global+Ctrl+Alt+M"]),
        ("meter:hold", &["Global+F14"]),
    ]);
    let sets = || sets_of(std::iter::from_fn(|| binds.try_recv().ok()));
    for _ in 0..3 {
        keys.reconcile(&saved, false, &label);
    }
    let sent = sets();
    assert_eq!(sent.len(), 1, "one dialog for the keys of the settings");
    let names: Vec<_> = sent[0].set.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["toggle_recording", "add_marker", "meter:hold"]);
    assert_eq!(sent[0].set[0].description, "Do toggle_recording");
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Pending));
    assert!(!keys.holds(bare(Key::F13)));

    let outcome = Ok(vec![
        grant("toggle_recording", "F13"),
        grant("add_marker", "Super+M"),
    ]);
    let serial = sent[0].serial;
    replies.send(Reply::Bound { serial, outcome }).unwrap();
    assert_eq!(keys.pressed(), []);
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Held));
    assert_eq!(keys.granted_as(bare(Key::F13)), None);
    assert_eq!(keys.granted_as(ctrl_alt(Key::M)), Some(&words("Super+M")));
    assert!(keys.holds(ctrl_alt(Key::M)));
    assert_eq!(
        keys.state(bare(Key::F14)),
        Some(KeyState::Refused(Refusal::Denied))
    );

    // The editor waits for a key, one more is saved, the editor rests.
    keys.reconcile(&saved, true, &label);
    let more = keymap_of(&[
        ("toggle_recording", &["Ctrl+R", "Global+F13"]),
        ("add_marker", &["Global+Ctrl+Alt+M"]),
        ("meter:hold", &["Global+F14"]),
        ("pause", &["Global+F15"]),
    ]);
    keys.reconcile(&more, true, &label);
    replies.send(Reply::Activated("add_marker".into())).unwrap();
    assert_eq!(keys.pressed(), [], "a press while the editor waits");
    assert_eq!(sets().len(), 0, "asked while the editor waits");
    assert!(keys.holds(bare(Key::F13)), "given back for the editor");
    keys.reconcile(&more, false, &label);
    keys.reconcile(&more, false, &label);
    let sent = sets();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].set.len(), 4);
    assert_eq!(keys.state(bare(Key::F15)), Some(KeyState::Pending));

    replies.send(Reply::Activated("add_marker".into())).unwrap();
    assert_eq!(keys.pressed(), [Shortcut::AddMarker]);

    replies.send(Reply::Unavailable("gone".into())).unwrap();
    assert_eq!(keys.pressed(), []);
    assert!(!keys.supported());
    assert_eq!(keys.state(bare(Key::F13)), Some(KeyState::Unsupported));
}

/// A desktop that does what its script says and notes what it was asked.
#[derive(Default)]
struct Script {
    /// The calls made, in order.
    calls: RefCell<Vec<String>>,
    /// The answer to each `bind` in turn; `None` is a dialog nobody
    /// answers. Past the end, every dialog stays up.
    answers: VecDeque<Option<Result<Vec<Grant>, Refusal>>>,
    /// What `open` says each time.
    opens: VecDeque<Result<(), Refusal>>,
    /// The signals in turn, then the end of the connection.
    signals: VecDeque<Signal>,
    /// A set to send, as the window would, when a dialog comes up.
    during_dialog: Option<(async_channel::Sender<Order>, Order)>,
}

impl Desktop for Script {
    async fn open(&mut self) -> Result<(), Refusal> {
        self.calls.borrow_mut().push("open".to_owned());
        self.opens.pop_front().unwrap_or(Ok(()))
    }

    async fn bind(&mut self, set: &[Named]) -> Result<Vec<Grant>, Refusal> {
        let names: Vec<_> = set.iter().map(|named| named.name.as_str()).collect();
        self.calls
            .borrow_mut()
            .push(format!("bind {}", names.join(" ")));
        if let Some((binds, bind)) = self.during_dialog.take() {
            binds.try_send(bind).unwrap();
        }
        match self.answers.pop_front().flatten() {
            Some(answer) => answer,
            None => future::pending().await,
        }
    }

    async fn close(&mut self) {
        self.calls.borrow_mut().push("close".to_owned());
    }

    async fn configure(&mut self) {
        self.calls.borrow_mut().push("configure".to_owned());
    }

    async fn signal(&mut self) -> Signal {
        self.signals.pop_front().unwrap_or(Signal::Ended)
    }
}

fn bind(serial: u64, names: &[&str]) -> Order {
    Order::Bind(Bind {
        serial,
        set: names.iter().map(|name| named(name, None)).collect(),
    })
}

/// Run [`serve`] on `script` with `sets` waiting, until the script's
/// signals run out; what it told the window, and what it asked the desktop.
fn served(mut script: Script, sets: Vec<Order>) -> (Vec<Reply>, Vec<String>) {
    let (sender, binds) = async_channel::bounded(SETS);
    for set in sets {
        sender.try_send(set).unwrap();
    }
    if let Some((binds, _)) = &mut script.during_dialog {
        *binds = sender.clone();
    }
    let told = RefCell::new(Vec::new());
    future::block_on(serve(&mut script, &binds, &|reply| {
        told.borrow_mut().push(reply);
    }));
    (told.into_inner(), script.calls.into_inner())
}

#[test]
fn a_set_is_bound_in_a_session_of_its_own() {
    let answer = Ok(vec![grant("pause", "F13")]);
    let script = Script {
        answers: [Some(answer.clone())].into(),
        ..Script::default()
    };
    let (told, calls) = served(script, vec![bind(1, &["pause", "clear"])]);
    assert_eq!(calls, ["close", "open", "bind pause clear"]);
    assert_eq!(
        told,
        [
            Reply::Bound {
                serial: 1,
                outcome: answer
            },
            Reply::Died("the desktop portal went away".to_owned()),
        ]
    );
}

/// The newest of the sets waiting is the one bound; an empty set closes
/// the session and opens none.
#[test]
fn only_the_newest_set_is_bound_and_an_empty_one_only_closes() {
    let script = Script {
        answers: [Some(Ok(vec![]))].into(),
        ..Script::default()
    };
    let sets = vec![bind(1, &["pause"]), bind(2, &["clear"])];
    let (told, calls) = served(script, sets);
    assert_eq!(calls, ["close", "open", "bind clear"]);
    assert_eq!(
        told[0],
        Reply::Bound {
            serial: 2,
            outcome: Ok(vec![])
        }
    );

    let (told, calls) = served(Script::default(), vec![bind(3, &[])]);
    assert_eq!(calls, ["close"]);
    assert_eq!(
        told[0],
        Reply::Bound {
            serial: 3,
            outcome: Ok(vec![])
        }
    );
}

/// A set that arrives while the dialog is up takes its place: the session
/// is closed, the dialog with it, and the first set is never answered.
#[test]
fn a_newer_set_replaces_the_one_whose_dialog_is_up() {
    let (unused, _) = async_channel::bounded(1);
    let answer = Ok(vec![grant("clear", "F14")]);
    let script = Script {
        answers: [None, Some(answer.clone())].into(),
        during_dialog: Some((unused, bind(2, &["clear"]))),
        ..Script::default()
    };
    let (told, calls) = served(script, vec![bind(1, &["pause"])]);
    assert_eq!(
        calls,
        ["close", "open", "bind pause", "close", "open", "bind clear"]
    );
    assert_eq!(
        told[0],
        Reply::Bound {
            serial: 2,
            outcome: answer
        }
    );
}

#[test]
fn a_session_that_does_not_open_and_a_dismissed_dialog_are_told() {
    let script = Script {
        opens: [Err(Refusal::Failed)].into(),
        ..Script::default()
    };
    let (told, calls) = served(script, vec![bind(1, &["pause"])]);
    assert_eq!(calls, ["close", "open"]);
    assert_eq!(
        told[0],
        Reply::Bound {
            serial: 1,
            outcome: Err(Refusal::Failed)
        }
    );

    let script = Script {
        answers: [Some(Err(Refusal::Denied))].into(),
        ..Script::default()
    };
    let (told, _) = served(script, vec![bind(1, &["pause"])]);
    assert_eq!(
        told[0],
        Reply::Bound {
            serial: 1,
            outcome: Err(Refusal::Denied)
        }
    );
}

#[test]
fn presses_and_changes_are_passed_on() {
    let script = Script {
        signals: [
            Signal::Activated("pause".to_owned()),
            Signal::Changed(vec![grant("pause", "F15")]),
        ]
        .into(),
        ..Script::default()
    };
    let (told, calls) = served(script, vec![]);
    assert_eq!(calls, [] as [&str; 0]);
    assert_eq!(
        told,
        [
            Reply::Activated("pause".to_owned()),
            Reply::Changed(vec![grant("pause", "F15")]),
            Reply::Died("the desktop portal went away".to_owned()),
        ]
    );
}

/// The window gone, the session is closed and the thread ends.
#[test]
fn the_session_is_closed_when_the_window_is_gone() {
    let (sender, binds) = async_channel::bounded(SETS);
    sender.try_send(bind(1, &["pause"])).unwrap();
    let mut script = Script {
        answers: [Some(Ok(vec![]))].into(),
        // Never the end of the connection: the window ends this.
        signals: std::iter::repeat_with(|| Signal::Activated("pause".to_owned()))
            .take(3)
            .collect(),
        ..Script::default()
    };
    drop(sender);
    future::block_on(serve(&mut script, &binds, &|_| {}));
    assert_eq!(
        script.calls.into_inner(),
        ["close", "open", "bind pause", "close"]
    );
}

// --- A key of the desktop's choosing ---

fn desktops(shortcut: Shortcut) -> Chord {
    crate::app::shortcuts::BoundKey::desktops(shortcut).chord
}

/// A key the desktop picks is asked for with no key to prefer, beside the
/// keys that have one, and is held under whatever the desktop calls it.
#[test]
fn a_key_of_the_desktops_choosing_is_bound_without_a_trigger() {
    let mut window = Window::new();
    let record = desktops(Shortcut::ToggleRecording);
    for (id, key) in [
        (1, ask(record, "toggle_recording")),
        (2, ask(bare(Key::F13), "toggle_recording")),
        (3, ask(desktops(Shortcut::AddMarker), "add_marker")),
    ] {
        assert_eq!(window.keys.register(id, &key), Ok(Answer::Wait));
    }
    window.keys.settle();
    assert_eq!(
        window.sent(),
        [vec![
            named("toggle_recording", None),
            named("toggle_recording#2", Some("F13")),
            named("add_marker", None),
        ]]
    );
    let events = window.answer(Ok(vec![
        grant("toggle_recording", "Super+R"),
        grant("toggle_recording#2", "F13"),
        // Bound, and the desktop has no words for it.
        grant("add_marker", ""),
    ]));
    assert_eq!(
        events,
        [
            Event::Granted(1, Some(words("Super+R"))),
            Event::Granted(2, None),
            Event::Granted(3, None),
        ]
    );
    assert_eq!(
        window.say(Reply::Activated("toggle_recording".into())),
        [Event::Pressed(1)]
    );
}

/// A key the desktop picked that the editor added is asked for under its
/// action's id and its own token: a name the desktop has never seen, so
/// that it asks the user and does not answer from what it remembers of the
/// key the action had before. One saved without a token keeps the action's
/// id, which the desktop knows it by, and the keys numbered beside either
/// keep their numbers.
#[test]
fn a_key_of_the_desktops_choosing_is_named_by_its_token() {
    let tokened = |text| {
        let key = crate::app::shortcuts::BoundKey::parse_for(Shortcut::ToggleRecording, text);
        key.unwrap().chord
    };
    let names = |chords: &[Chord]| {
        let mut window = Window::new();
        for (id, chord) in chords.iter().enumerate() {
            let key = ask(*chord, "toggle_recording");
            let id = KeyId::try_from(id).unwrap();
            assert_eq!(window.keys.register(id, &key), Ok(Answer::Wait));
        }
        window.keys.settle();
        let sent = window.sent().pop().unwrap();
        sent.into_iter().map(|named| named.name).collect::<Vec<_>>()
    };
    let old = desktops(Shortcut::ToggleRecording);
    let f13 = bare(Key::F13);
    assert_eq!(
        names(&[old, f13]),
        ["toggle_recording", "toggle_recording#2"]
    );
    assert_eq!(
        names(&[tokened("Global~2a"), f13]),
        ["toggle_recording~0000002a", "toggle_recording#2"]
    );
    // Removed and added again: another token, another name. The same
    // settings read at another start: the same name.
    assert_eq!(
        names(&[tokened("Global~2b")]),
        ["toggle_recording~0000002b"]
    );
    assert_eq!(
        names(&[tokened("Global~2b")]),
        ["toggle_recording~0000002b"]
    );
    assert_eq!(
        names(&[f13, tokened("Global~2a")]),
        ["toggle_recording", "toggle_recording~0000002a"]
    );
}

/// How a key is changed follows the portal's version, once the thread has
/// found it: its settings from version 2 on, its dialog again before.
#[test]
fn the_desktops_settings_are_asked_for_from_version_two() {
    let mut window = Window::with_two_keys();
    window.answer(Ok(vec![grant("toggle_recording", "F13")]));
    assert_eq!(window.keys.picks(), Some(Change::AskAgain));
    window.say(Reply::Found(1));
    assert_eq!(window.keys.picks(), Some(Change::AskAgain));

    // Asked again: the same set, the one left out included, as a new one.
    window.keys.change(Change::AskAgain);
    assert_eq!(window.sent(), [] as [Vec<Named>; 0], "sent before settled");
    window.keys.settle();
    let sent = window.sent();
    assert_eq!(sent.len(), 1);
    let names: Vec<_> = sent[0].iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["toggle_recording", "add_marker"]);
    assert_eq!(window.keys.serial, 2);
    let events = window.answer(Ok(vec![grant("add_marker", "Super+M")]));
    assert_eq!(
        events,
        [
            Event::Lost(1, Refusal::Denied),
            Event::Granted(2, Some(words("Super+M"))),
        ]
    );

    window.say(Reply::Found(2));
    assert_eq!(window.keys.picks(), Some(Change::Settings));
    window.keys.change(Change::Settings);
    let orders: Vec<_> = std::iter::from_fn(|| window.binds.try_recv().ok()).collect();
    assert!(matches!(orders[..], [Order::Configure]), "{orders:?}");
    window.keys.settle();
    assert_eq!(
        window.sent(),
        [] as [Vec<Named>; 0],
        "a set for the settings"
    );
}

/// The thread has the desktop show its settings between sets; an order
/// that arrives while a dialog is up is dropped, and takes no dialog down.
#[test]
fn the_desktop_shows_its_settings_when_ordered() {
    let script = Script {
        answers: [Some(Ok(vec![grant("pause", "F13")]))].into(),
        signals: [Signal::Activated("pause".to_owned())].into(),
        ..Script::default()
    };
    let (told, calls) = served(script, vec![bind(1, &["pause"]), Order::Configure]);
    // The set first, whatever the order they were sent in: nothing is
    // shown for a session about to be closed.
    assert_eq!(calls, ["close", "open", "bind pause"]);
    assert_eq!(told.len(), 3);

    let script = Script {
        signals: [Signal::Activated("pause".to_owned())].into(),
        ..Script::default()
    };
    let (_, calls) = served(script, vec![Order::Configure]);
    assert_eq!(calls, ["configure"]);

    // While a dialog is up: dropped. Nothing is shown, and the dialog
    // stays until the window is gone.
    let (sender, orders) = async_channel::bounded(SETS);
    sender.try_send(bind(1, &["pause"])).unwrap();
    let mut script = Script {
        answers: [None].into(),
        during_dialog: Some((sender, Order::Configure)),
        ..Script::default()
    };
    future::block_on(serve(&mut script, &orders, &|_| {}));
    assert_eq!(
        script.calls.into_inner(),
        ["close", "open", "bind pause", "close"]
    );
}

/// A press the desktop reports under a name that is none of the set's is
/// nobody's: a shortcut of a set since replaced, of a reset, or one the
/// desktop remembers from another run.
#[test]
fn a_press_under_a_name_not_asked_for_is_ignored() {
    let mut window = Window::with_two_keys();
    window.answer(Ok(vec![
        grant("toggle_recording", "F13"),
        grant("add_marker", "Ctrl+Alt+M"),
    ]));
    for name in ["pause", "toggle_recording#2", "", "TOGGLE_RECORDING"] {
        assert_eq!(window.say(Reply::Activated(name.into())), [], "{name:?}");
    }
    // One key removed: its name is no longer the set's.
    window.keys.unregister(2);
    window.keys.settle();
    assert_eq!(window.sent().len(), 1);
    assert_eq!(window.say(Reply::Activated("add_marker".into())), []);
    // Every key removed, as a reset does: the session is closed by an
    // empty set, and a press still on its way acts on nothing.
    window.keys.unregister(1);
    window.keys.settle();
    assert_eq!(window.sent(), [vec![]]);
    for name in ["toggle_recording", "add_marker"] {
        assert_eq!(window.say(Reply::Activated(name.into())), [], "{name:?}");
    }
    assert_eq!(
        window.say(Reply::Changed(vec![grant("toggle_recording", "F14")])),
        []
    );
}
