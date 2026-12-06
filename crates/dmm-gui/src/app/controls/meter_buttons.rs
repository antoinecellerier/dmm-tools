//! The meter's buttons as data: which a meter has, whether one applies to
//! the reading on screen, and what a press of it sends.
//!
//! The remote row draws from this and a key bound to a button asks it, so
//! the key does what a click on that button would do, or says why there is
//! nothing to click.

use std::borrow::Cow;
use std::sync::LazyLock;

use dmm_lib::measurement::Measurement;
use dmm_lib::protocol::{MeterKey, MeterKeys, registry};
use dmm_lib::text::TextKind;
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;

use super::remote::{SHARED, SharedButton};
use crate::app::{App, ConnectionState};

/// The buttons of one meter: the commands it takes, and the keys and labels
/// its profile lists.
#[derive(Clone, Copy)]
pub(in crate::app) struct Buttons<'a> {
    pub(in crate::app) commands: &'a [&'static str],
    pub(in crate::app) keys: MeterKeys,
}

/// The button a meter has for a command.
#[derive(Clone, Copy)]
pub(in crate::app) enum Button {
    Shared(&'static SharedButton),
    /// The "x" joined to this shared button.
    Exit(&'static SharedButton),
    /// An entry of the mode readout's key list.
    Function(&'static MeterKey),
    /// A key the row offers while the reading is one it applies to.
    Context(&'static MeterKey),
}

impl Button {
    /// What a press sends.
    pub(in crate::app) fn command(self) -> &'static str {
        match self {
            Self::Shared(button) => button.command,
            // An "x" is only ever built from a button that has one.
            Self::Exit(button) => button.exit.unwrap_or(button.command),
            Self::Function(key) | Self::Context(key) => key.command,
        }
    }

    /// Whether the button is there to press while `reading` shows: the "x"
    /// only while its button is lit, a context key only where it applies.
    pub(in crate::app) fn applies(self, reading: &Measurement) -> bool {
        match self {
            Self::Shared(_) | Self::Function(_) => true,
            Self::Exit(button) => button.lit.is_some_and(|lit| lit(&reading.flags)),
            Self::Context(key) => (key.applies)(reading),
        }
    }
}

impl Buttons<'_> {
    /// A meter nothing is known of: the shared buttons under their generic
    /// words.
    pub(in crate::app) const GENERIC: Buttons<'static> = Buttons {
        commands: &[],
        keys: MeterKeys::NONE,
    };

    pub(in crate::app) fn has(&self, command: &str) -> bool {
        self.commands.contains(&command)
    }

    /// What this meter shows on `button`: its own word, or the generic one.
    pub(in crate::app) fn shown(&self, button: &SharedButton) -> &'static str {
        self.keys
            .button_label(button.command)
            .unwrap_or(button.label)
    }

    /// The button this meter has for `command`, if it has one. An "x" comes
    /// with its button, never alone.
    pub(in crate::app) fn find(&self, command: &str) -> Option<Button> {
        for button in &SHARED {
            if button.command == command {
                return self.has(command).then_some(Button::Shared(button));
            }
            if button.exit == Some(command) {
                return (self.has(command) && self.has(button.command))
                    .then_some(Button::Exit(button));
            }
        }
        let key = |keys: &'static [MeterKey]| keys.iter().find(|key| key.command == command);
        key(self.keys.functions)
            .map(Button::Function)
            .or_else(|| key(self.keys.context).map(Button::Context))
    }

    /// What `command`'s button is called, as this meter labels it: for a
    /// toast or a row of the help. A button this meter lacks goes by the
    /// generic word, or by the label of the first model that has it.
    pub(in crate::app) fn name<'a>(&self, l10n: &'a Localizer, command: &str) -> Cow<'a, str> {
        for button in &SHARED {
            if button.command == command {
                return Cow::Borrowed(self.shown(button));
            }
            if button.exit == Some(command) {
                // As the button's tooltip calls its "x".
                return Cow::Owned(format!("{} \u{00D7}", self.shown(button)));
            }
        }
        let own = [self.keys.functions, self.keys.context]
            .into_iter()
            .flatten()
            .chain(OWN_KEYS.iter())
            .find(|key| key.command == command);
        match own {
            Some(key) => l10n.label(TextKind::Key, key.label),
            None => Cow::Owned(command.to_owned()),
        }
    }
}

/// The row of buttons on screen: a meter's, and the reading they are
/// offered for.
#[derive(Clone, Copy)]
pub(in crate::app) struct MeterRow<'a> {
    pub(in crate::app) buttons: Buttons<'a>,
    pub(in crate::app) reading: &'a Measurement,
}

/// Why a press of a meter button can't be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Refusal {
    NotConnected,
    /// The session is a replay, which takes no presses and draws no buttons.
    Replay,
    /// Connected, with no reading yet to offer buttons for.
    NoReading,
    /// The connected meter has no such button.
    NoButton,
    /// The button is not offered for the reading on screen.
    NotNow,
}

impl MeterRow<'_> {
    /// What a press of `command`'s button sends, or why there is no such
    /// button to press right now.
    pub(in crate::app) fn press(&self, command: &str) -> Result<&'static str, Refusal> {
        let button = self.buttons.find(command).ok_or(Refusal::NoButton)?;
        if button.applies(self.reading) {
            Ok(button.command())
        } else {
            Err(Refusal::NotNow)
        }
    }
}

/// Whether `command` is one of the shared buttons, or the "x" of one.
pub(in crate::app) fn is_shared(command: &str) -> bool {
    SHARED
        .iter()
        .any(|b| b.command == command || b.exit == Some(command))
}

/// Every key a registry model lists beyond the shared buttons, once per
/// command: the first model's, in registry order.
static OWN_KEYS: LazyLock<Vec<MeterKey>> = LazyLock::new(|| {
    let mut keys: Vec<MeterKey> = Vec::new();
    for device in registry::DEVICES {
        let listed = (device.new_protocol)().profile().meter_keys;
        for key in listed.functions.iter().chain(listed.context) {
            if !is_shared(key.command) && !keys.iter().any(|k| k.command == key.command) {
                keys.push(*key);
            }
        }
    }
    keys
});

/// What the settings file puts before a meter button's command.
const ID_PREFIX: &str = "meter:";

/// The ids of [`MeterAction::all`], kept for the life of the process so an
/// action can carry its id as the built-in ones do.
static IDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    SHARED
        .iter()
        .flat_map(|button| std::iter::once(button.command).chain(button.exit))
        .chain(OWN_KEYS.iter().map(|key| key.command))
        .map(|command| format!("{ID_PREFIX}{command}"))
        .collect()
});

static ACTIONS: LazyLock<Vec<MeterAction>> = LazyLock::new(|| {
    IDS.iter()
        .map(|id| MeterAction { id: id.as_str() })
        .collect()
});

/// A press of one of the meter's buttons, as an action a key can be bound
/// to: whichever button the connected meter has for the command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct MeterAction {
    id: &'static str,
}

impl MeterAction {
    /// Every button a key can be given: the shared ones, each with its "x",
    /// then the registry's own keys. From the registry, so a new model's
    /// keys are bindable without a word here.
    pub(in crate::app) fn all() -> &'static [MeterAction] {
        &ACTIONS
    }

    /// The name the settings file knows the action by: `meter:` and the
    /// command, the word `dmm-cli command` takes.
    pub(in crate::app) const fn id(self) -> &'static str {
        self.id
    }

    pub(in crate::app) fn command(self) -> &'static str {
        &self.id[ID_PREFIX.len()..]
    }
}

impl App {
    /// The keys bound to the meter button that sends `command`, as a hover
    /// writes them after what the button does; empty for one without.
    pub(in crate::app) fn meter_button_keys(&self, ctx: &egui::Context, command: &str) -> String {
        let action = MeterAction::all().iter().find(|a| a.command() == command);
        action.map_or_else(String::new, |action| {
            let shortcut = crate::app::shortcuts::Shortcut::Meter(*action);
            self.keymap.keys(shortcut, ctx, &self.l10n)
        })
    }

    /// The buttons the reading column offers, with the reading they are
    /// offered for, or why it offers none: only when connected with
    /// measurement data and supported commands, in a session that draws
    /// them.
    pub(in crate::app) fn meter_row(&self) -> Result<MeterRow<'_>, Refusal> {
        if self.connection.state != ConnectionState::Connected {
            return Err(Refusal::NotConnected);
        }
        if !self.draws_meter_controls() {
            return Err(Refusal::Replay);
        }
        let reading = self.last_measurement.as_ref().ok_or(Refusal::NoReading)?;
        let commands = self.connection.supported_commands();
        if commands.is_empty() {
            return Err(Refusal::NoButton);
        }
        Ok(MeterRow {
            buttons: Buttons {
                commands,
                keys: self.connection.meter_keys(),
            },
            reading,
        })
    }

    /// The meter a button is named for while its key is shown or refused:
    /// the connected one, else the model picked in Device. `None` under
    /// Auto-detect with nothing connected.
    pub(in crate::app) fn named_meter(&self) -> Option<Buttons<'_>> {
        if self.connection.meter.is_some() {
            return Some(Buttons {
                commands: self.connection.supported_commands(),
                keys: self.connection.meter_keys(),
            });
        }
        let profile = *(self.selected_device()?.new_protocol)().profile();
        Some(Buttons {
            commands: profile.supported_commands,
            keys: profile.meter_keys,
        })
    }

    /// Press the meter's button for `command`, as a click on it would, or
    /// say why there is none to press. A press that goes out gets no toast,
    /// as a click gets none: the meter's flags are the answer.
    pub(in crate::app) fn press_meter_button(&mut self, command: &str) {
        let refusal = match self.meter_row().and_then(|row| row.press(command)) {
            Ok(send) => return self.send_command(send),
            Err(refusal) => refusal,
        };
        let l10n = self.l10n.clone();
        let button = self
            .named_meter()
            .unwrap_or(Buttons::GENERIC)
            .name(&l10n, command);
        let message = match refusal {
            Refusal::NotConnected => tr!(l10n, "shortcuts-meter-not-connected", button = &*button),
            Refusal::Replay => tr!(l10n, "shortcuts-meter-replay", button = &*button),
            Refusal::NoReading => tr!(l10n, "shortcuts-meter-no-reading", button = &*button),
            Refusal::NoButton => tr!(l10n, "shortcuts-meter-no-button", button = &*button),
            Refusal::NotNow => tr!(l10n, "shortcuts-meter-not-now", button = &*button),
        };
        self.toasts
            .push(crate::app::toast::Toast::info(message.into_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shortcuts::Shortcut;
    use crate::app::test_support::{
        a11y, click_frames, connected_to, headless_frame, node_rect, sent_commands, test_app,
    };
    use dmm_lib::flags::StatusFlags;
    use dmm_lib::measurement::MeasuredValue;
    use dmm_lib::protocol::command;
    use eframe::egui::{self, Key};

    /// The UT61E+'s mode bytes for a reading its Hz/% key applies to, and
    /// for one it doesn't.
    const AC_V: u16 = 0x00;
    const DC_V: u16 = 0x02;

    /// Give each `command`'s button a function key of its own, F13 on.
    fn bind(app: &mut App, commands: &[&str]) -> Vec<Key> {
        let keys = [Key::F13, Key::F14, Key::F15, Key::F16];
        for (command, key) in commands.iter().zip(keys) {
            app.settings
                .keybindings
                .insert(format!("meter:{command}"), vec![key.name().to_owned()]);
        }
        keys[..commands.len()].to_vec()
    }

    fn key_event(key: Key, pressed: bool, repeat: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn nix_context() -> egui::Context {
        let ctx = crate::app::styled_context();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        ctx
    }

    /// One frame of the key handler with `events`.
    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<egui::Event>) {
        headless_frame(ctx, None, None, events, |ui| {
            app.handle_keyboard_shortcuts(ui.ctx());
        });
    }

    fn tap(app: &mut App, key: Key) {
        let events = vec![key_event(key, true, false), key_event(key, false, false)];
        frame(&nix_context(), app, events);
    }

    /// Click the button the reading column draws under `label`.
    fn click(app: &mut App, label: &str) {
        let ctx = crate::app::styled_context();
        ctx.enable_accesskit();
        let mut draw = |events| {
            let out = headless_frame(&ctx, None, None, events, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    app.show_reading_column(ui, crate::app::layout::ContentLayout::Wide);
                });
            });
            a11y(&out).0
        };
        let nodes = draw(vec![]);
        let at = node_rect(&nodes, |n| n.label() == Some(label))
            .unwrap_or_else(|| panic!("{label:?} is drawn"))
            .center();
        for events in click_frames(at, egui::PointerButton::Primary) {
            draw(events);
        }
    }

    fn with_flags(mut app: App, flags: StatusFlags) -> App {
        app.last_measurement = Some(Measurement::test_fixture(
            MeasuredValue::Normal(1.234),
            "V",
            flags,
        ));
        app
    }

    fn toast(app: &App) -> Option<&str> {
        app.toasts.latest().map(|toast| toast.message.as_str())
    }

    /// A key presses what a click on its button presses, and says nothing,
    /// as the click says nothing: a shared button, the "x" of one, and a
    /// key the reading brings.
    #[test]
    fn a_bound_key_sends_what_a_click_sends() {
        let ac_v = || {
            let mut app = connected_to("ut61eplus");
            app.last_measurement.as_mut().expect("a reading").mode_raw = AC_V;
            app
        };
        let averaging = || {
            with_flags(
                connected_to("121gw"),
                StatusFlags {
                    avg: true,
                    ..Default::default()
                },
            )
        };
        let hz_percent = connected_to("ut61eplus").connection.meter_keys().context[0];
        assert_eq!(hz_percent.label, "Hz/%");
        let cases: [(&dyn Fn() -> App, &str, &str); 4] = [
            (&ac_v, command::HOLD, "HOLD"),
            (&averaging, command::MINMAX, "MIN/MAX/AVG"),
            (&averaging, command::EXIT_MINMAX, "Exit MIN/MAX/AVG mode"),
            (&ac_v, hz_percent.command, "Hz/%"),
        ];
        for (app, command, label) in cases {
            let mut clicked = app();
            let mut sent = sent_commands(&mut clicked);
            click(&mut clicked, label);
            assert_eq!(sent(), [command], "a click on {label}");

            let mut keyed = app();
            let mut sent = sent_commands(&mut keyed);
            let keys = bind(&mut keyed, &[command]);
            tap(&mut keyed, keys[0]);
            assert_eq!(sent(), [command], "the key of {label}");
            assert_eq!(toast(&keyed), None, "a press that went out");
        }
    }

    /// A function key is a pick in the mode readout's list, which presses
    /// the key's command whatever the reading: so does its key.
    #[test]
    fn a_bound_key_presses_a_function_key() {
        let mut tried = 0;
        for device in registry::DEVICES {
            let keys = (device.new_protocol)().profile().meter_keys;
            let Some(function) = keys.functions.first() else {
                continue;
            };
            tried += 1;
            let mut app = connected_to(device.id);
            let mut sent = sent_commands(&mut app);
            let bound = bind(&mut app, &[function.command]);
            tap(&mut app, bound[0]);
            assert_eq!(sent(), [function.command], "{}", device.id);
        }
        assert!(tried > 0, "no model lists a function key");
    }

    /// A key the reading doesn't bring has no button on the row: its key
    /// says so, under the meter's label, and sends nothing. The same for
    /// the "x" of a mode that is off.
    #[test]
    fn a_key_whose_button_does_not_apply_says_so() {
        let mut app = connected_to("ut61eplus");
        app.last_measurement.as_mut().expect("a reading").mode_raw = DC_V;
        let hz_percent = app.connection.meter_keys().context[0].command;
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[hz_percent, command::EXIT_MINMAX]);
        tap(&mut app, keys[0]);
        assert_eq!(
            toast(&app),
            Some("Hz/% does not apply to the reading on screen")
        );
        tap(&mut app, keys[1]);
        assert_eq!(
            toast(&app),
            Some("MAX/MIN \u{00D7} does not apply to the reading on screen")
        );
        assert_eq!(sent(), [""; 0]);
    }

    /// A key for a button the connected meter lacks says so, by the name
    /// the first model that has it gives it: the UT171's STORE, which is the
    /// UT181A's SAVE.
    #[test]
    fn a_key_for_a_button_the_meter_lacks_says_so() {
        let mut app = connected_to("ut61eplus");
        assert!(!app.connection.supported_commands().contains(&"save"));
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &["save", command::EXIT_REL]);
        tap(&mut app, keys[0]);
        assert_eq!(toast(&app), Some("This meter has no STORE button"));
        // REL is left with a second press here, so it has no "x".
        tap(&mut app, keys[1]);
        assert_eq!(toast(&app), Some("This meter has no REL \u{00D7} button"));
        assert_eq!(sent(), [""; 0]);
    }

    /// With no meter connected the key says to connect, naming the button
    /// as the model picked in Device does, or by the generic word.
    #[test]
    fn a_key_pressed_while_disconnected_says_to_connect() {
        let mut app = test_app();
        let keys = bind(&mut app, &[command::HOLD]);
        tap(&mut app, keys[0]);
        assert_eq!(toast(&app), Some("Connect to the meter to press HOLD"));

        app.settings.shared.device_family = "121gw".to_owned();
        tap(&mut app, keys[0]);
        assert_eq!(
            toast(&app),
            Some("Connect to the meter to press HOLD/AutoHOLD")
        );

        // A link that dropped draws no buttons either.
        let mut app = connected_to("ut61eplus");
        app.connection.state = ConnectionState::Reconnecting;
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[command::HOLD]);
        tap(&mut app, keys[0]);
        assert_eq!(toast(&app), Some("Connect to the meter to press HOLD"));
        assert_eq!(sent(), [""; 0]);
    }

    /// The row draws no buttons before the first reading or in a replay,
    /// so a key has none to press; the contributor flag that draws them in
    /// a replay lets the key through, to be refused as a click is.
    #[test]
    fn a_key_follows_the_row_before_a_reading_and_in_a_replay() {
        let mut app = connected_to("ut61eplus");
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[command::HOLD]);
        app.last_measurement = None;
        tap(&mut app, keys[0]);
        assert_eq!(
            toast(&app),
            Some("Wait for the meter's first reading to press HOLD")
        );

        let mut app = connected_to("ut61eplus");
        let keys = bind(&mut app, &[command::HOLD]);
        app.source.replay = Some(crate::ReplaySource::fixture());
        let mut replayed = sent_commands(&mut app);
        tap(&mut app, keys[0]);
        assert_eq!(
            toast(&app),
            Some("A replay takes no key presses: HOLD does nothing")
        );
        assert_eq!(replayed(), [""; 0]);
        app.source.replay = Some(crate::ReplaySource {
            draws_keys: true,
            ..crate::ReplaySource::fixture()
        });
        tap(&mut app, keys[0]);
        assert_eq!(replayed(), [command::HOLD]);
        assert_eq!(sent(), [""; 0]);
    }

    /// A pedal held down presses the button once: the repeats of a held
    /// key are not presses.
    #[test]
    fn a_held_key_presses_once() {
        let mut app = connected_to("ut61eplus");
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[command::HOLD]);
        // One context throughout: egui tells a repeat by the key being down
        // since an earlier frame.
        let ctx = nix_context();
        frame(&ctx, &mut app, vec![key_event(keys[0], true, false)]);
        for _ in 0..3 {
            frame(&ctx, &mut app, vec![key_event(keys[0], true, true)]);
        }
        frame(&ctx, &mut app, vec![key_event(keys[0], false, false)]);
        assert_eq!(sent(), [command::HOLD]);
        // Let go and pressed again, it presses again.
        frame(&ctx, &mut app, vec![key_event(keys[0], true, false)]);
        assert_eq!(sent(), [command::HOLD]);
    }

    /// The key does not reach the meter past the discard prompt, nor past
    /// the help, and is left for whatever is up.
    #[test]
    fn a_key_does_not_reach_past_a_prompt() {
        let mut app = connected_to("ut61eplus");
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[command::HOLD]);
        app.capture.recording.toggle(std::time::Instant::now());
        let reading = app.last_measurement.clone().expect("a reading");
        app.capture.recording.push(&reading, 0);
        app.toggle_recording();
        app.toggle_recording();
        assert!(!app.recording_panel_idle(), "the prompt is up");
        tap(&mut app, keys[0]);
        assert_eq!((sent(), toast(&app)), (vec![], None));

        let mut app = connected_to("ut61eplus");
        let mut sent = sent_commands(&mut app);
        let keys = bind(&mut app, &[command::HOLD]);
        app.shortcut_help.open = true;
        tap(&mut app, keys[0]);
        assert_eq!((sent(), toast(&app)), (vec![], None));
    }

    /// A button's hover names the keys bound to it after what it does, as
    /// the app's own buttons do; one without keys says what it does alone.
    #[test]
    fn a_buttons_hover_names_its_keys() {
        let ctx = nix_context();
        let mut app = connected_to("ut61eplus");
        bind(&mut app, &[command::HOLD]);
        app.sync_keymap(&ctx);
        assert_eq!(app.meter_button_keys(&ctx, command::HOLD), "F13");
        assert_eq!(app.meter_button_keys(&ctx, "rel"), "");
        let l10n = crate::l10n::english();
        let hover = |keys: &str| l10n.with_keys("Hold the reading".into(), keys).into_owned();
        assert_eq!(hover("F13"), "Hold the reading (F13)");
        assert_eq!(hover(""), "Hold the reading");
    }

    /// The help lists the keys given to the buttons of the meter the
    /// session is about, under that meter's labels, and nothing while no
    /// button has a key.
    #[test]
    fn the_help_lists_the_bound_buttons_of_the_current_meter() {
        let ctx = nix_context();
        let rows = |app: &mut App| -> Vec<(String, String)> {
            app.sync_keymap(&ctx);
            app.meter_help_rows(&ctx)
                .into_iter()
                .map(|(keys, action, inert)| {
                    assert!(!inert);
                    (keys, action.into_owned())
                })
                .collect()
        };
        let row = |keys: &str, action: &str| (keys.to_owned(), action.to_owned());
        assert_eq!(rows(&mut connected_to("121gw")), []);

        // Auto-detect with nothing connected: the shared buttons, by their
        // generic words.
        let bound = [command::HOLD, command::EXIT_MINMAX, "save"];
        let mut app = test_app();
        bind(&mut app, &bound);
        assert_eq!(
            rows(&mut app),
            [
                row("F13", "Press HOLD on the meter"),
                row("F14", "Press MAX/MIN \u{00D7} on the meter"),
            ]
        );
        // The model picked in Device: its buttons, as it labels them.
        app.settings.shared.device_family = "121gw".to_owned();
        assert_eq!(
            rows(&mut app),
            [
                row("F13", "Press HOLD/AutoHOLD on the meter"),
                row("F14", "Press MIN/MAX/AVG \u{00D7} on the meter"),
            ]
        );
        // The connected meter over the pick.
        let mut app = connected_to("ut181a");
        app.settings.shared.device_family = "121gw".to_owned();
        bind(&mut app, &bound);
        let listed = rows(&mut app);
        assert!(
            listed.contains(&row("F15", "Press SAVE on the meter")),
            "{listed:?}"
        );
        assert!(
            listed.contains(&row("F13", "Press HOLD on the meter")),
            "{listed:?}"
        );
    }

    /// The shared buttons' ids are a file format, as the app's own are;
    /// the registry's keys follow them.
    #[test]
    fn the_shared_buttons_come_first_under_stable_ids() {
        let ids: Vec<_> = MeterAction::all().iter().map(|a| a.id()).collect();
        assert_eq!(
            ids[..11],
            [
                "meter:hold",
                "meter:rel",
                "meter:exit_rel",
                "meter:range",
                "meter:auto",
                "meter:minmax",
                "meter:exit_minmax",
                "meter:peak",
                "meter:exit_peak",
                "meter:select",
                "meter:light",
            ]
        );
        assert!(ids.contains(&"meter:save"), "{ids:?}");
        for action in MeterAction::all() {
            assert_eq!(action.id(), format!("meter:{}", action.command()));
        }
    }

    /// Every button a model has can be given a key: each shared command a
    /// profile advertises and each key it lists resolves to an action, by
    /// the bare command, once however many models list it.
    #[test]
    fn every_button_in_the_registry_is_an_action() {
        let action = |command: &str| match Shortcut::from_id(&format!("meter:{command}")) {
            Some(Shortcut::Meter(action)) => Some(action),
            _ => None,
        };
        for device in registry::DEVICES {
            let protocol = (device.new_protocol)();
            let profile = protocol.profile();
            let keys = profile.meter_keys;
            let listed = keys.functions.iter().chain(keys.context);
            let buttons = profile
                .supported_commands
                .iter()
                .copied()
                .filter(|command| is_shared(command))
                .chain(listed.map(|key| key.command));
            for command in buttons {
                let action = action(command)
                    .unwrap_or_else(|| panic!("{}: {command} has no action", device.id));
                assert_eq!(action.command(), command);
            }
        }
        // And nothing else is: an action is a button some model has.
        for action in MeterAction::all() {
            let command = action.command();
            let somewhere = registry::DEVICES.iter().any(|device| {
                let protocol = (device.new_protocol)();
                let profile = protocol.profile();
                Buttons {
                    commands: profile.supported_commands,
                    keys: profile.meter_keys,
                }
                .find(command)
                .is_some()
            });
            assert!(somewhere, "no model has a button for {command}");
        }
        let ids: Vec<_> = Shortcut::all().map(Shortcut::id).collect();
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id), "{id} names two actions");
        }
    }
}
