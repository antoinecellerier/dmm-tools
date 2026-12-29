//! Help and version text shared by the `dmm-cli` and `dmm-gui` binaries.
//!
//! The lists come from the authorities on what exists (`dmm-lib`'s registry
//! for devices, [`MockMode::ALL`] for mock scenarios), so an addition there
//! reaches both binaries' `--help`. The prose (setup hint, experimental
//! warning) is here because the two copies had already drifted apart, and
//! comes from `i18n/<locale>/shared.ftl` through [`Help`], in the language
//! of the [`Localizer`] it is built on. The long name of a link stays in
//! `dmm-lib` ([`Link::full_name`]), whose error messages use it.
//!
//! The per-crate build values (`CARGO_PKG_VERSION`, `GIT_HASH`) are passed in
//! rather than read here: `env!` would capture *this* crate's values, not the
//! binary's.

use crate::l10n::{Localizer, Resource};
use crate::reopen::SeveralCables;
use crate::tr;
use dmm_lib::error::{BluetoothOnlyMiss, Error, ErrorKind, FrameRemedy, Rejected, WrongMeter};
use dmm_lib::list_devices;
use dmm_lib::mock::MockMode;
use dmm_lib::protocol::registry::SelectableDevice;
use dmm_lib::protocol::{Stability, registry};
use dmm_lib::text::TextKind;
use dmm_lib::transport::Link;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Version text for `--version`, with the git hash appended on dev builds.
///
/// Leaks on the dev path because clap's `version` attribute needs a
/// `&'static str`; it happens once per process.
pub fn version_string(version: &'static str, git_hash: &str) -> &'static str {
    if version.contains("-dev") {
        Box::leak(format!("{version} ({git_hash})").into_boxed_str())
    } else {
        version
    }
}

/// Short version label for display in a UI, e.g. `v0.6.0-dev (abc1234)`.
pub fn version_label(version: &str, git_hash: &str) -> String {
    if version.contains("-dev") {
        format!("v{version} ({git_hash})")
    } else {
        format!("v{version}")
    }
}

/// The project page, where the docs and the issue tracker are.
pub const PROJECT_URL: &str = "https://github.com/antoinecellerier/dmm-tools";

/// Where both binaries ask for a report: [`PROJECT_URL`]'s issue tracker.
pub fn issues_url() -> String {
    format!("{PROJECT_URL}/issues")
}

/// Where an owner of an unsupported meter opens an issue.
pub fn new_issue_url() -> String {
    format!("{PROJECT_URL}/issues/new")
}

/// The unsupported test instruments on USB
/// ([`dmm_lib::list_unsupported_instruments`]), safe to print: their names
/// are the devices' own text.
///
/// Lists the whole bus, so call it once a search has found nothing, off the
/// GUI's paint path.
pub fn unsupported_instruments() -> Vec<String> {
    dmm_lib::list_unsupported_instruments()
        .iter()
        .map(|line| crate::export::escape_controls(line).into_owned())
        .collect()
}

/// The command that runs a guided capture of the meter on `listing`, as both
/// binaries show it to the user of a meter short of verified.
pub fn capture_command(listing: registry::Listing) -> String {
    format!("dmm-cli --device {} capture", listing.id())
}

/// The setup guide, which the Linux cable help points a headless machine to.
#[cfg(target_os = "linux")]
const SETUP_GUIDE_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/docs/setup.md";

/// Where Windows gets the CP2110's driver.
#[cfg(target_os = "windows")]
const CP2110_DRIVER_URL: &str = "https://www.silabs.com/developers/usb-to-uart-bridge-vcp-drivers";

/// The device catalog, which lists the Bluetooth adapters and meters.
const CATALOG_URL: &str =
    "https://github.com/antoinecellerier/dmm-tools/blob/main/docs/supported-devices.md";

/// The messages of [`Help`]: `i18n/<locale>/shared.ftl`, in every language
/// the binaries ship.
pub const RESOURCES: &[Resource] = &[
    crate::ftl!("en-US", "shared.ftl"),
    crate::ftl!("fr", "shared.ftl"),
    crate::ftl!("pt-BR", "shared.ftl"),
    crate::ftl!("zh-CN", "shared.ftl"),
    crate::ftl!("es", "shared.ftl"),
    crate::ftl!("ja", "shared.ftl"),
];

/// The help in English, for what stays English whatever the language: shell
/// completions, and the docs' generated tables.
pub fn english() -> Help<'static> {
    static ENGLISH: OnceLock<Localizer> = OnceLock::new();
    Help(
        ENGLISH.get_or_init(|| Localizer::en_us(&[RESOURCES, crate::l10n::LIB_RESOURCES].concat())),
    )
}

impl Localizer {
    /// The help text in this localizer's language. Its resources must
    /// include [`RESOURCES`] and the library's names
    /// ([`LIB_RESOURCES`](crate::l10n::LIB_RESOURCES)), which the device
    /// list shows.
    pub fn help(&self) -> Help<'_> {
        Help(self)
    }
}

/// The help text both binaries print, in one language.
#[derive(Clone, Copy)]
pub struct Help<'a>(&'a Localizer);

impl<'a> Help<'a> {
    /// What both binaries call the link to [`PROJECT_URL`].
    pub fn project_link(self) -> Cow<'a, str> {
        tr!(self.0, "project-link")
    }

    /// The `--help` footer line naming the project page.
    pub fn project_link_line(self) -> String {
        tr!(self.0, "project-link-line", url = PROJECT_URL).into_owned()
    }

    /// Long help for a `--device` flag: `intro`, then one line per known
    /// device, under its brand as the GUI's device list groups them
    /// ([`registry::brand_groups`]).
    ///
    /// `intro` is the only part that differs between the binaries — the
    /// CLI's is bare, the GUI's notes that the flag overrides saved settings.
    pub fn device_help(self, intro: &str) -> String {
        let rows = registry::listings().count();
        let mut help = String::with_capacity(intro.len() + rows * 48 + 160);
        help.push_str(intro);
        help.push_str("\n\n");
        help.push_str(&tr!(self.0, "device-list-heading"));
        help.push('\n');
        // The names line up past the longest id.
        let width = registry::listings()
            .map(|l| l.id().len())
            .max()
            .unwrap_or(0);
        // Leads the list: it is what the flag does when nothing names a
        // meter, and the one value the registry does not carry.
        help.push_str(&format!(
            "  {:<width$} {}\n",
            registry::AUTO_DEVICE_ID,
            tr!(self.0, "device-auto-default")
        ));
        // Brands and model names are proper nouns but for the simulated
        // ones, which the localizer translates; ids stay as typed.
        for (brand, rows) in registry::brand_groups() {
            help.push_str(&format!("\n  {}\n", self.0.brand(brand)));
            for row in rows {
                let tag = self
                    .device_tag(row.device, false)
                    .map_or(String::new(), |t| format!(" ({t})"));
                help.push_str(&format!(
                    "    {:<width$} {}{}\n",
                    row.id(),
                    self.0.label(TextKind::Model, row.model_name()),
                    tag
                ));
            }
        }
        help.push('\n');
        help.push_str(&tr!(self.0, "device-aliases"));
        help
    }

    /// What `auto` does: beside it in `--help`, a shell's completion menu
    /// and the CLI reference's table, and the GUI's Auto-detect hover.
    pub fn auto_description(self) -> Cow<'a, str> {
        tr!(self.0, "device-auto")
    }

    /// What a device listing says beside a device's name: that it needs no
    /// hardware, or how far its support is verified.
    ///
    /// `--help` leaves a verified meter untagged and `docs/cli-reference.md`'s
    /// table tags every row, so `verified_too` asks for that meter's tag too.
    /// Shared so the two cannot disagree about which devices are
    /// experimental.
    pub fn device_tag(self, device: &SelectableDevice, verified_too: bool) -> Option<Cow<'a, str>> {
        self.tag_text(DeviceTag::of(device), verified_too)
    }

    /// [`Help::device_tag`] for a tag worked out beforehand.
    pub fn tag_text(self, tag: DeviceTag, verified_too: bool) -> Option<Cow<'a, str>> {
        match tag {
            DeviceTag::NoHardware => Some(tr!(self.0, "device-no-hardware")),
            DeviceTag::Support(stability) => {
                (verified_too || !stability.is_verified()).then(|| self.stability(stability))
            }
        }
    }

    /// How far a meter's support is verified, as device lists tag it.
    pub fn stability(self, stability: Stability) -> Cow<'a, str> {
        match stability {
            Stability::Verified => tr!(self.0, "stability-verified"),
            Stability::PartlyVerified => tr!(self.0, "stability-partly-verified"),
            Stability::Experimental => tr!(self.0, "stability-experimental"),
        }
    }

    /// Long help for a `--mock-mode` flag: `intro`, the mode list, then
    /// `example`.
    ///
    /// The list is rendered from [`MockMode::ALL`] for the same reason the
    /// device list comes from the registry — the CLI's hardcoded copy had
    /// fallen four modes behind the mock. `intro` is the flag's help
    /// ([`Self::cli_mock_mode_flag`], [`Self::gui_mock_mode_flag`]), and
    /// `example` a command line that uses it.
    pub fn mock_mode_help(self, intro: &str, example: &str) -> String {
        format!(
            "{intro}\n\n{}\n\n{}",
            tr!(self.0, "mock-mode-list", modes = MockMode::label_list()),
            tr!(self.0, "mock-mode-example", example = example)
        )
    }

    /// `--adapter`'s help, the same in both binaries.
    pub fn adapter_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-adapter")
    }

    /// `--mock-mode`'s help in dmm-cli, on `read`, `get` and `set`; the long
    /// help adds the modes ([`Self::mock_mode_help`]).
    pub fn cli_mock_mode_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-mock-mode-cli")
    }

    /// `--mock-mode`'s help in dmm-gui.
    pub fn gui_mock_mode_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-mock-mode-gui")
    }

    /// `--no-bluetooth`'s help in dmm-cli, which names the 'list' it
    /// changes and dmm-gui's setting.
    pub fn cli_no_bluetooth_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-no-bluetooth-cli")
    }

    /// `--bluetooth`'s help in dmm-cli, naming dmm-gui's setting as
    /// `--no-bluetooth` does.
    pub fn cli_bluetooth_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-bluetooth-cli")
    }

    /// `--no-bluetooth`'s help in dmm-gui.
    pub fn gui_no_bluetooth_flag(self) -> Cow<'a, str> {
        tr!(self.0, "flag-no-bluetooth-gui")
    }

    /// What both binaries answer when a mock-only flag meets a session
    /// device that is not simulated ([`crate::session::mock_flags_fit`]).
    ///
    /// A replay takes the clock flags too: its readings are already
    /// recorded, so time can be run through them at any speed.
    pub fn mock_only(self, flag: crate::session::MockOnly) -> Cow<'a, str> {
        match flag {
            crate::session::MockOnly::MockMode => tr!(self.0, "mock-mode-mock-only"),
            crate::session::MockOnly::Clock => tr!(self.0, "mock-clock-mock-only"),
        }
    }

    /// The name of a transport's link
    /// ([`dmm_lib::transport::Transport::link`]) for a status line that
    /// already names the meter.
    ///
    /// "Bluetooth adapter" doubles the width of a UT61E+ label for a word
    /// the label around it no longer needs. The long form is the library's
    /// own [`Link::full_name`].
    pub fn short_name(self, link: Link) -> Cow<'a, str> {
        match link {
            Link::UsbCable => tr!(self.0, "link-usb-cable"),
            Link::Bluetooth => tr!(self.0, "link-bluetooth"),
        }
    }

    /// The GUI setting that lets an open search the radio, as its checkbox
    /// reads. The CLI reads the same saved setting, so its help names it
    /// too.
    pub fn bluetooth_setting(self) -> Cow<'a, str> {
        tr!(self.0, "bluetooth-setting")
    }

    /// What turns the radio search back on in the CLI, for a meter with the
    /// radio built in that was not looked for: `flag_given` when
    /// `--no-bluetooth` switched it off, else the saved setting did.
    pub fn cli_bluetooth_off_hint(self, flag_given: bool) -> Cow<'a, str> {
        if flag_given {
            tr!(self.0, "bluetooth-off-cli-instead")
        } else {
            tr!(self.0, "bluetooth-off-cli-config")
        }
    }

    /// A fact and what to do about it as one line, joined the way the
    /// language joins two sentences: Japanese and Chinese put no space
    /// after their full stop.
    pub fn sentences(self, first: &str, second: &str) -> String {
        tr!(self.0, "sentence-pair", first = first, second = second).into_owned()
    }

    /// That the meter reported `reported` as its name, not the `picked`
    /// model; each app follows it with what to pick.
    pub fn other_model(self, reported: &str, picked: &str) -> Cow<'a, str> {
        tr!(self.0, "other-model", reported = reported, picked = picked)
    }

    /// That the meter's packets are `named`'s, not `opened`'s; each app
    /// follows it with what to pick.
    pub fn other_data(self, named: &str, opened: &str) -> Cow<'a, str> {
        tr!(self.0, "other-data", named = named, opened = opened)
    }

    /// That `meter`, open and reading, goes by a Bluetooth name its entry
    /// does not list; each app follows it with how to report it.
    pub fn unlisted_bluetooth_name(self, meter: &str, name: &str) -> Cow<'a, str> {
        tr!(
            self.0,
            "unlisted-bluetooth-name",
            meter = meter,
            name = name
        )
    }

    /// That the meter sent data no parser knows, as `report` has it; each
    /// app follows it with how to report it.
    pub fn unrecognised_data(self, report: &dmm_lib::protocol::Unrecognised) -> Cow<'a, str> {
        let meter = registry::find_device(report.device)
            .map_or(Cow::Borrowed(report.device), |d| {
                self.0.label(TextKind::Model, d.display_name())
            });
        tr!(
            self.0,
            "unrecognised-data",
            meter = meter,
            detail = format!("{}: {}", report.what, report.value)
        )
    }

    /// [`Self::other_model`] when nothing was picked: detection opened the
    /// meter as `opened`.
    pub fn other_model_detected(self, reported: &str, opened: &str) -> Cow<'a, str> {
        tr!(
            self.0,
            "other-model-detected",
            reported = reported,
            picked = opened
        )
    }

    /// That `several` cables could have been opened and the first was: the
    /// notice both binaries give once a meter opens on one.
    pub fn cables_at_open(self, several: SeveralCables) -> Cow<'a, str> {
        tr!(
            self.0,
            "cables-at-open",
            count = several.count,
            host = host()
        )
    }

    /// That `count` Bluetooth peers matched equally well and the open took
    /// the first: the notice both binaries give once a meter opens on one.
    pub fn bluetooth_tied(self, count: usize) -> Cow<'a, str> {
        tr!(self.0, "bluetooth-tied", count = count, host = host())
    }

    /// After [`Self::cables_at_open`], when nothing tells the cables apart.
    pub fn cables_no_reconnect(self) -> Cow<'a, str> {
        tr!(self.0, "cables-no-reconnect", host = host())
    }

    /// What to check after the meter refused a switch of `setting` (its
    /// name as the command line takes it: `mode`, `range`, `hold`), or did
    /// not take it.
    pub fn switch_check_dial(self, setting: &str) -> Cow<'a, str> {
        tr!(self.0, "switch-check-dial", setting = setting)
    }

    /// That the settings file names `device`, which no entry answers to,
    /// so the session detects the meter instead
    /// ([`crate::session::DevicePick::unknown_saved`]).
    pub fn saved_device_unknown(self, device: &str) -> Cow<'a, str> {
        // No file, no saved id: the path is there whenever this is said.
        let path = crate::config_path()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        tr!(self.0, "saved-device-unknown", device = device, path = path)
    }

    /// That the settings file's `mock_mode` names no scenario, so the mock
    /// cycles through them all; each app follows it with what to do.
    pub fn saved_mock_mode_unknown(self, unknown: &crate::UnknownMockMode) -> Cow<'a, str> {
        tr!(
            self.0,
            "saved-mock-mode-unknown",
            given = unknown.given.as_str()
        )
    }

    /// Why a `--device` value was refused: no meter has that name. For
    /// [`crate::l10n::arg_errors::refused`].
    pub fn unknown_device(self) -> Cow<'a, str> {
        tr!(self.0, "device-unknown")
    }

    /// How to open the meter as the model it is, after a message saying it
    /// is another, as dmm-gui says it: an entry under the pick's brand, and
    /// Auto-detect as well unless nothing was `picked`, Auto-detect having
    /// opened it.
    pub fn gui_choose_meter(
        self,
        choice: MeterChoice,
        picked: Option<registry::Listing>,
    ) -> String {
        self.choose_meter(true, choice, picked)
    }

    /// [`Self::gui_choose_meter`] as dmm-cli says it.
    pub fn cli_choose_meter(
        self,
        choice: MeterChoice,
        picked: Option<registry::Listing>,
    ) -> String {
        self.choose_meter(false, choice, picked)
    }

    fn choose_meter(
        self,
        gui: bool,
        choice: MeterChoice,
        picked: Option<registry::Listing>,
    ) -> String {
        let (key, listing) = match choice {
            // Auto-detect opened it, so it is no way out.
            MeterChoice::Entry(device) if picked.is_none() => {
                ("entry-only", Some(device.listing()))
            }
            MeterChoice::Entry(device) => {
                ("entry", Some(registry::named_under_pick(picked, device)))
            }
            MeterChoice::AutoDetect => ("auto-detect", None),
            MeterChoice::OwnModel => ("own-model", None),
        };
        if gui {
            let model = listing.map_or(Cow::Borrowed(""), |l| {
                self.0.label(TextKind::Model, l.display_name())
            });
            tr!(self.0, "choose-meter-gui", choice = key, model = model)
        } else {
            let id = listing.map_or("", |l| l.id());
            tr!(self.0, "choose-meter-cli", choice = key, id = id)
        }
        .into_owned()
    }

    /// The same in the GUI, where ticking the setting also clears a
    /// `--no-bluetooth` given at start.
    pub fn gui_bluetooth_off_hint(self) -> Cow<'a, str> {
        tr!(self.0, "bluetooth-off-gui")
    }

    /// The line that says what was not found.
    ///
    /// No full stop: the CLI ends the sentence, the GUI's notice titles
    /// carry none.
    pub fn not_found_title(self, links: &LinksSearched<'_>) -> String {
        match *links {
            LinksSearched::Usb | LinksSearched::UsbBluetoothOff { .. } => {
                tr!(self.0, "not-found-usb").into_owned()
            }
            LinksSearched::UsbAndBluetooth { .. } => {
                tr!(self.0, "not-found-usb-or-bluetooth").into_owned()
            }
            LinksSearched::BluetoothAt(address) => {
                tr!(self.0, "not-found-bluetooth-at", address = address).into_owned()
            }
            LinksSearched::BluetoothOnly { model, .. } => {
                tr!(self.0, "not-found-bluetooth-only", model = model).into_owned()
            }
        }
    }

    /// The sections to print under that title, in the order they are
    /// printed.
    pub fn sections(self, links: &LinksSearched<'_>) -> Vec<SetupSection> {
        match *links {
            LinksSearched::Usb => vec![self.usb_section(None)],
            LinksSearched::UsbBluetoothOff { hint, own } => vec![
                self.usb_section(own),
                SetupSection {
                    link: self.short_name(Link::Bluetooth).into_owned(),
                    check: tr!(self.0, "setup-bluetooth-off-check").into_owned(),
                    steps: vec![hint.to_string()],
                },
            ],
            LinksSearched::UsbAndBluetooth { own: None } => vec![
                self.usb_section(None),
                self.bluetooth_section(vec![
                    Step::Prose(tr!(self.0, "setup-bluetooth-catalog")),
                    Step::Literal(CATALOG_URL),
                ]),
            ],
            // The meter the run named has the radio built in: its own steps
            // say how to wake it, and its cable steps go under the cable,
            // where they sit too when the radio was switched off.
            LinksSearched::UsbAndBluetooth {
                own: Some(activation),
            } => vec![
                self.usb_section(Some(activation)),
                self.bluetooth_meter_section(activation),
            ],
            // No cable was looked at, so nothing about cables applies — and
            // the address the user typed is the only thing that did not
            // answer.
            LinksSearched::BluetoothAt(_) => {
                vec![self.bluetooth_section(vec![Step::Prose(tr!(self.0, "setup-bluetooth-scan"))])]
            }
            // No adapter to wake, and the meter named: its own steps say how
            // to switch its radio on.
            LinksSearched::BluetoothOnly { activation, .. } => {
                vec![self.bluetooth_meter_section(activation)]
            }
        }
    }

    /// The Bluetooth section for a meter with the radio built in: its own
    /// activation steps, then the host's Bluetooth.
    fn bluetooth_meter_section(self, activation: &'static str) -> SetupSection {
        let activation = self.0.label(TextKind::Activation, activation);
        let (radio_steps, _) = split_activation(&activation);
        let steps = radio_steps
            .lines()
            .map(|l| l.to_string())
            .chain(self.bluetooth_host_steps().into_iter().map(Step::line))
            .collect();
        SetupSection {
            link: self.short_name(Link::Bluetooth).into_owned(),
            check: tr!(self.0, "setup-bluetooth-check", host = host()).into_owned(),
            steps,
        }
    }

    /// A section's label line, `<link>: <check>`. `link` is passed apart
    /// so the CLI can style it.
    pub fn section_label(self, link: &str, check: &str) -> String {
        tr!(self.0, "setup-label", link = link, check = check).into_owned()
    }

    /// The heading over [`unsupported_instruments`].
    pub fn unsupported_heading(self) -> Cow<'a, str> {
        tr!(self.0, "unsupported-heading")
    }

    /// Under them: scopes and supplies are listed too.
    pub fn unsupported_question(self) -> Cow<'a, str> {
        tr!(self.0, "unsupported-question")
    }

    /// What an owner can do past the report, last.
    pub fn unsupported_help(self) -> Cow<'a, str> {
        tr!(self.0, "unsupported-help")
    }

    /// A section as plain text, the steps indented under the label.
    pub fn section_text(self, section: &SetupSection) -> String {
        let mut out = self.section_label(&section.link, &section.check);
        for step in &section.steps {
            out.push_str("\n  ");
            out.push_str(step);
        }
        out
    }

    fn usb_section(self, own: Option<&'static str>) -> SetupSection {
        // A meter with a second link carries its cable steps as the
        // activation text's second paragraph; a meter whose activation has
        // no blank line has none.
        let cable_steps = own
            .map(|a| self.0.label(TextKind::Activation, a))
            .map(|a| split_activation(&a).1.to_owned())
            .unwrap_or_default();
        SetupSection {
            link: self.short_name(Link::UsbCable).into_owned(),
            check: tr!(self.0, "setup-usb-check").into_owned(),
            steps: cable_steps
                .lines()
                .map(|l| l.to_string())
                .chain(self.usb_steps().into_iter().map(Step::line))
                .collect(),
        }
    }

    #[cfg(target_os = "linux")]
    fn usb_steps(self) -> Vec<Step<'a>> {
        vec![
            Step::Prose(tr!(self.0, "setup-usb-linux-rule")),
            Step::Literal("sudo cp udev/70-dmm-tools.rules /etc/udev/rules.d/"),
            Step::Literal("sudo udevadm control --reload-rules"),
            Step::Prose(tr!(self.0, "setup-usb-linux-replug")),
            Step::Literal(SETUP_GUIDE_URL),
        ]
    }

    #[cfg(target_os = "windows")]
    fn usb_steps(self) -> Vec<Step<'a>> {
        vec![
            Step::Prose(tr!(self.0, "setup-usb-windows-open")),
            Step::Prose(tr!(self.0, "setup-usb-windows-cp2110")),
            Step::Prose(tr!(self.0, "setup-usb-windows-input")),
            Step::Prose(tr!(self.0, "setup-usb-windows-warning")),
            Step::Literal(CP2110_DRIVER_URL),
            Step::Prose(tr!(self.0, "setup-usb-windows-nothing")),
        ]
    }

    #[cfg(target_os = "macos")]
    fn usb_steps(self) -> Vec<Step<'a>> {
        vec![
            Step::Prose(tr!(self.0, "setup-usb-macos-auto")),
            Step::Prose(tr!(self.0, "setup-usb-macos-privacy")),
        ]
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    fn usb_steps(self) -> Vec<Step<'a>> {
        Vec::new()
    }

    /// The radio's section: wake the adapter (it stops advertising in
    /// standby, and its own power switch wakes it), what this computer's
    /// radio may need, then `closing`.
    fn bluetooth_section(self, closing: Vec<Step<'a>>) -> SetupSection {
        let steps = std::iter::once(Step::Prose(tr!(
            self.0,
            "setup-bluetooth-adapter",
            host = host()
        )))
        .chain(self.bluetooth_host_steps())
        .chain(closing)
        .map(Step::line)
        .collect();
        SetupSection {
            link: self.short_name(Link::Bluetooth).into_owned(),
            check: tr!(self.0, "setup-bluetooth-check", host = host()).into_owned(),
            steps,
        }
    }

    /// What this computer's radio may need, adapter or not.
    #[cfg(target_os = "macos")]
    fn bluetooth_host_steps(self) -> Vec<Step<'a>> {
        vec![Step::Prose(tr!(self.0, "setup-bluetooth-macos-privacy"))]
    }

    #[cfg(not(target_os = "macos"))]
    fn bluetooth_host_steps(self) -> Vec<Step<'a>> {
        Vec::new()
    }

    /// The title for a link where detection ran and no meter answered it.
    ///
    /// No full stop, like [`Help::not_found_title`]. Not the same claim as
    /// [`Help::no_response`]: here nothing was identified, there the meter
    /// in use has gone quiet.
    pub fn no_meter_answered(self) -> Cow<'a, str> {
        tr!(self.0, "no-meter-answered")
    }

    /// The title for a meter that was picked or found and is not answering.
    pub fn no_response(self) -> Cow<'a, str> {
        tr!(self.0, "no-response")
    }

    /// Why a lost link can't be reopened; each binary follows it with what
    /// to do about it.
    pub fn several_cables(self, several: SeveralCables) -> Cow<'a, str> {
        tr!(self.0, "several-cables", count = several.count)
    }

    /// Why a lost link is no longer being reopened: it stayed down for
    /// [`crate::RECONNECT_LIMIT`].
    pub fn reconnect_gave_up(self) -> Cow<'a, str> {
        let minutes = crate::RECONNECT_LIMIT.as_secs() / 60;
        tr!(self.0, "reconnect-gave-up", minutes = minutes)
    }

    /// Why a reopen is still waiting with another cable plugged in; each
    /// binary follows it with how to switch to that cable.
    pub fn waiting_for_own_cable(self) -> Cow<'a, str> {
        tr!(self.0, "waiting-for-own-cable")
    }

    /// What both binaries say under a reading the meter shows on its own
    /// screen only (`Measurement::screen_only`).
    pub fn screen_only_reading(self) -> Cow<'a, str> {
        tr!(self.0, "screen-only-reading")
    }

    /// The sentence both binaries use to say a protocol is not fully
    /// verified.
    ///
    /// Only the claim is shared: each site appends its own call to action
    /// (the CLI a `capture` command, the GUI a link), because they differ in
    /// what the user can do next.
    pub fn stability_warning(self, model_name: &str, stability: Stability) -> String {
        let stability = match stability {
            Stability::Verified => "verified",
            Stability::PartlyVerified => "partly-verified",
            Stability::Experimental => "experimental",
        };
        tr!(
            self.0,
            "stability-warning",
            model = model_name,
            stability = stability
        )
        .into_owned()
    }

    /// The lines both binaries print for what an `--adapter` selector could
    /// have matched, header included.
    ///
    /// No styling and no trailing hint — the CLI tells the user to re-run
    /// with a different `--adapter`, the GUI to restart with one, and only
    /// the list of what is plugged in is common to both.
    pub fn adapter_lines(self, adapters: &ConnectedAdapters) -> Vec<String> {
        match adapters {
            ConnectedAdapters::None => vec![tr!(self.0, "adapters-none").into_owned()],
            ConnectedAdapters::Listed(devices) => {
                let mut lines = Vec::with_capacity(devices.len() + 1);
                lines.push(tr!(self.0, "adapters-heading").into_owned());
                lines.extend(devices.iter().cloned());
                lines
            }
            ConnectedAdapters::Unavailable => {
                vec![tr!(self.0, "adapters-unavailable").into_owned()]
            }
        }
    }

    /// The line both binaries add when an `--adapter` value nothing matched
    /// is twelve hex digits — a Bluetooth address without its colons, the
    /// way Windows' Device Manager shows one.
    ///
    /// Only a hint: a USB cable's serial number can be the same twelve
    /// digits, so the value is not opened as an address. `None` for any
    /// other value, and in a build without the radio.
    pub fn colonless_address_hint(self, selector: &str) -> Option<String> {
        if !dmm_lib::BLUETOOTH_SUPPORTED
            || selector.len() != 12
            || !selector.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let pairs: Vec<String> = selector
            .as_bytes()
            .chunks(2)
            .map(|pair| String::from_utf8_lossy(pair).to_ascii_uppercase())
            .collect();
        Some(tr!(self.0, "colonless-address-hint", address = pairs.join(":")).into_owned())
    }
}

/// `--mock-mode`'s parser in both binaries: what `MockMode`'s own parser
/// takes (a label or an alias, in any letter case), and anything else
/// refused as clap refuses a value outside its list, which
/// [`arg_errors`](crate::l10n::arg_errors) words in the user's language.
/// `MockMode`'s own refusal is the library's English. It offers clap no
/// possible values: `--help` lists the modes itself
/// ([`Help::mock_mode_help`]).
#[derive(Clone, Copy, Debug)]
pub struct MockModeParser;

impl clap::builder::TypedValueParser for MockModeParser {
    type Value = MockMode;

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &std::ffi::OsStr,
    ) -> Result<MockMode, clap::Error> {
        if let Some(mode) = value.to_str().and_then(|s| s.parse().ok()) {
            return Ok(mode);
        }
        // A label is lower case, so the parse above took any that matches:
        // this only words the refusal.
        let labels = MockMode::ALL.iter().map(|m| m.label());
        clap::builder::PossibleValuesParser::new(labels)
            .try_map(|label| label.parse::<MockMode>())
            .parse_ref(cmd, arg, value)
    }
}

/// `cmd`, with the `--device` and `--mock-mode` flags on it and its
/// subcommands offering their values, for a completion script.
///
/// A bad `--device` gets our own error, and clap's possible values would
/// replace it with its own; `--mock-mode`'s would add a second list of the
/// modes to `--help`. So they are added only to the command a script is
/// generated from, never to the one that parses. Aliases are left out:
/// the ids cover every device, and `ut61e+` would need quoting. In English:
/// a completion script outlives the language it was generated in.
pub fn with_completion_values(mut cmd: clap::Command) -> clap::Command {
    use clap::builder::{PossibleValue, PossibleValuesParser};

    let subcommands: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    for name in subcommands {
        cmd = cmd.mut_subcommand(name, with_completion_values);
    }
    let auto = english().auto_description().into_owned();
    let devices = std::iter::once(PossibleValue::new(registry::AUTO_DEVICE_ID).help(auto))
        .chain(registry::listings().map(|l| PossibleValue::new(l.id()).help(l.display_name())));
    let modes = MockMode::ALL
        .iter()
        .map(|m| PossibleValue::new(m.label()).help(m.description()));
    let values: [(&str, Vec<PossibleValue>); 2] = [
        ("device", devices.collect()),
        ("mock_mode", modes.collect()),
    ];
    for (id, values) in values {
        if cmd.get_arguments().any(|a| a.get_id() == id) {
            cmd = cmd.mut_arg(id, |a| a.value_parser(PossibleValuesParser::new(values)));
        }
    }
    cmd
}

/// The meters on a bridge, grouped by the steps that switch their
/// transmission on.
///
/// Several entries share one instruction block — every UT61+/UT161 model, the
/// UT8802 and the UT8803 — so a list per device would print the same four
/// lines six times over. Registry order is kept, and a group is named by the
/// meters that share it, the brand once per run of its models: "UNI-T UT61E+,
/// UT61B+".
pub fn activation_groups(
    devices: &[&'static SelectableDevice],
) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut groups: Vec<(&'static str, Vec<&'static SelectableDevice>)> = Vec::new();
    for &device in devices {
        match groups
            .iter_mut()
            .find(|(instructions, _)| *instructions == device.activation_instructions)
        {
            Some((_, members)) => members.push(device),
            None => groups.push((device.activation_instructions, vec![device])),
        }
    }
    groups
        .into_iter()
        .map(|(instructions, members)| {
            let names = members
                .iter()
                .enumerate()
                .map(|(i, d)| match i.checked_sub(1).map(|p| members[p].brand) {
                    Some(brand) if brand == d.brand => d.model,
                    _ => d.display_name(),
                })
                .collect();
            (instructions, names)
        })
        .collect()
}

/// What a device listing tags a device with, worked out once: finding a
/// meter's level builds its protocol, too much to do per frame for a list
/// of every meter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTag {
    /// A simulated meter.
    NoHardware,
    /// A real meter, and how far its support is verified.
    Support(Stability),
}

impl DeviceTag {
    pub fn of(device: &SelectableDevice) -> Self {
        if device.requires_hardware {
            Self::Support((device.new_protocol)().profile().stability)
        } else {
            Self::NoHardware
        }
    }
}

/// One step of a setup section: prose to translate, or a command line or
/// address that stays as written.
enum Step<'a> {
    Prose(Cow<'a, str>),
    Literal(&'static str),
}

impl Step<'_> {
    /// The step as [`SetupSection::steps`] holds it: a command or address
    /// starts with a space, which tells the renderers to set it apart.
    fn line(self) -> String {
        match self {
            Step::Prose(text) => text.into_owned(),
            Step::Literal(text) => format!("  {text}"),
        }
    }
}

/// One link's worth of "nothing found" help: a label line, then its steps.
///
/// Keyed by the link the user knows it by, so the two links never interleave
/// and a third (LAN, for the bench meters) is another section rather than
/// more lines in this one. The CLI prints `link` bold and dims the steps that
/// are commands or URLs; the GUI draws the label line bold above them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupSection {
    /// The link, as the user names it: "USB cable", "Bluetooth".
    pub link: String,
    /// The rest of the label line ([`Help::section_label`]).
    pub check: String,
    /// One step per line, which the renderer indents. A step that starts with
    /// a space of its own is a command to run or a URL to open.
    pub steps: Vec<String>,
}

/// Which links a failed open looked at — what the help is allowed to talk
/// about, and what its title says was not found.
///
/// Narrowed by what the user asked for: a meter that only ships with a cable,
/// or Bluetooth switched off, gets the cable section alone, and an address on
/// `--adapter` gets the radio alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinksSearched<'a> {
    /// The USB cables alone.
    Usb,
    /// Both links, which is what an unnamed meter gets. `own` carries the
    /// activation steps of the meter the run named, when it has the radio
    /// built in: they replace the catalog's in the Bluetooth section.
    UsbAndBluetooth {
        /// The picked meter's steps, or none under Auto-detect and for a
        /// meter the radio does not reach.
        own: Option<&'static str>,
    },
    /// One Bluetooth adapter, named by address or peripheral id.
    BluetoothAt(&'a str),
    /// The USB cables alone, because searching the radio was switched off
    /// for a meter it could have found: the app's way to switch it on.
    /// `own` is as in [`LinksSearched::UsbAndBluetooth`] — the named
    /// meter's cable steps go under the cable section here too.
    UsbBluetoothOff {
        /// The app's way to switch the radio's search on.
        hint: &'a str,
        /// The picked meter's activation steps, or none when `list` named
        /// nothing.
        own: Option<&'static str>,
    },
    /// The radio alone, for a meter with Bluetooth built in: its name as
    /// the help shows it, and the registry's steps that switch its radio
    /// on, in English: [`Help::sections`] looks them up.
    BluetoothOnly {
        model: &'a str,
        activation: &'static str,
    },
}

impl LinksSearched<'_> {
    /// What a failed open searched, from whether it reached the radio.
    pub fn from_usb_failure(bluetooth_searched: bool) -> Self {
        if bluetooth_searched {
            Self::UsbAndBluetooth { own: None }
        } else {
            Self::Usb
        }
    }
}

/// Whether the dial position (and, for a range, the input) is the likely
/// reason for a switch the meter refused, so the help says to check it
/// ([`Help::switch_check_dial`]). Not for a reason that names its own way out
/// (leave MIN/MAX, leave REL), nor one no dial cures (a replay, another
/// model, a model this tool doesn't read).
pub fn dial_explains(reason: &Rejected) -> bool {
    match reason {
        Rejected::DidNothing { .. }
        | Rejected::NeverAppeared { .. }
        | Rejected::GaveUp { .. }
        | Rejected::ModeChanged { .. }
        | Rejected::AutoDidNothing { .. }
        | Rejected::ExitDidNothing { .. }
        | Rejected::SwitchDidNothing { .. }
        | Rejected::ByMeter(_) => true,
        Rejected::StartedIn { reason, .. } => dial_explains(reason),
        Rejected::ZeroNeedsCapacitance
        | Rejected::RelNeedsReading
        | Rejected::RelIsOn
        | Rejected::OtherModel { .. }
        | Rejected::UnknownModel { .. }
        | Rejected::ModelUnread { .. }
        | Rejected::MinMaxLocksRange
        | Rejected::Replay(_) => false,
    }
}

/// Whether a failed open skipped the radio only because searching it was
/// switched off (`searching` false): no `--adapter` named a device, and the
/// meter `picked`, or any under Auto-detect, could have answered there.
pub fn bluetooth_switched_off(
    searching: bool,
    adapter: Option<&str>,
    picked: Option<&SelectableDevice>,
) -> bool {
    !searching && adapter.is_none() && dmm_lib::searches_bluetooth(picked)
}

/// An activation text's two paragraphs: the radio's steps, then — after the
/// blank line a meter with a second link carries — the cable's steps. A
/// text with no blank line is all radio steps and has no cable steps. A
/// note that follows the cable steps may serve both links; the cable
/// section is the one a two-link meter's help always prints.
fn split_activation(activation: &str) -> (&str, &str) {
    activation.split_once("\n\n").unwrap_or((activation, ""))
}

/// What the bus held when an `--adapter` selector matched nothing.
///
/// Both binaries print the same lines ([`Help::adapter_lines`]), and attach
/// their "pick another adapter" hint on [`Self::offers_choice`]. Naming the
/// three answers keeps that decision off a line count.
#[derive(Debug)]
pub enum ConnectedAdapters {
    /// Nothing is plugged in.
    None,
    /// One `  [i] dev` line per device, without the header.
    Listed(Vec<String>),
    /// HID enumeration itself failed, so there is nothing to list.
    Unavailable,
}

impl ConnectedAdapters {
    /// Whether there is a list to pick another adapter from. "Nothing is
    /// connected" and "couldn't look" are complete on their own.
    pub fn offers_choice(&self) -> bool {
        matches!(self, Self::Listed(_))
    }
}

/// What is on the bus, for the "adapter not found" error both binaries print.
///
/// Walks every HID device on the system, so call it once when the error
/// arrives rather than from a render path. The answer is a snapshot either
/// way: acting on it means restarting with a different selector.
pub fn connected_adapters() -> ConnectedAdapters {
    match list_devices() {
        Ok(devices) if devices.is_empty() => ConnectedAdapters::None,
        Ok(devices) => ConnectedAdapters::Listed(
            devices
                .iter()
                .enumerate()
                .map(|(i, dev)| format!("  [{i}] {dev}"))
                .collect(),
        ),
        // The HID API itself failed, so there is nothing to list; `list` says
        // the same thing with the setup help attached.
        Err(_) => ConnectedAdapters::Unavailable,
    }
}

/// Which help a failed open or command gets: the one classification of a
/// [`Error`] both binaries word, each in its own layout — the CLI as lines
/// under its `Error:`, the GUI as a notice in the reading column.
///
/// Data only, so a notice can be worded again in another language: a
/// renderer takes the error's own words (what the Bluetooth stack said, the
/// selector that matched nothing) from the error beside it, and the rest
/// from [`Help`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diagnosis {
    /// Nothing answered on the links the open searched.
    NotFound { bluetooth_searched: bool },
    /// `--adapter` named a Bluetooth address and nothing answered at it.
    NothingAtAddress { address: String },
    /// A meter with the radio built in, and nothing in range carried its
    /// name: the name it was picked by, and its steps that switch the radio
    /// on.
    BluetoothOnlyNotFound {
        model: &'static str,
        activation: &'static str,
    },
    /// `--adapter` named a USB device that nothing matched, or a path that
    /// is not one: the error says which ([`Localizer::adapter_named`]). What
    /// the bus holds is for the caller to list ([`connected_adapters`]): it
    /// walks every HID device.
    AdapterNotFound,
    /// The cable is there and nothing on it answered the detection probe.
    NotIdentified {
        bridge: &'static str,
        built_in_radio: bool,
    },
    /// The stack could not reach the Bluetooth adapter `--adapter` named —
    /// most often one paired but asleep.
    AdapterUnreachable { address: String },
    /// The stack could not search for the picked meter with the radio
    /// built in: radio off, permission denied.
    BluetoothOnlyUnreachable {
        model: &'static str,
        activation: &'static str,
    },
    /// A meter with the radio built in, and the radio was not searched: the
    /// name it was picked by, and why ([`Localizer::bluetooth_only`]).
    /// Never [`BluetoothOnlyMiss::NotInRange`].
    BluetoothNotSearched {
        model: &'static str,
        miss: BluetoothOnlyMiss,
    },
    /// The meter on the link is another than the one chosen: what to pick
    /// instead.
    OtherMeter(MeterChoice),
    /// The meter stopped answering.
    NoResponse,
    /// The meter answered with data that could not be read.
    BadData,
    /// Nothing to add to the error's own words.
    Other,
}

/// What to pick for a meter that is another than the one chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeterChoice {
    /// The entry the meter names.
    Entry(&'static SelectableDevice),
    /// Detection finds it.
    AutoDetect,
    /// Nothing says which model it is: the user has to pick it.
    OwnModel,
}

impl MeterChoice {
    /// The entry registry id `id` names, which an error carries.
    fn entry(id: &str) -> Option<Self> {
        registry::find_device(id).map(Self::Entry)
    }

    /// What a refused command's `reason` says to pick, when it is the
    /// meter being another model.
    pub fn for_rejected(reason: &Rejected) -> Option<Self> {
        match reason {
            Rejected::OtherModel { id, .. } => Self::entry(id),
            _ => None,
        }
    }

    /// What `reason` says to pick, when it says anything.
    fn for_wrong_meter(reason: &WrongMeter) -> Option<Self> {
        match reason {
            WrongMeter::OtherFrame { id, .. } | WrongMeter::OtherSeries { id, .. } => {
                Self::entry(id)
            }
            WrongMeter::OtherFrameKind { remedy, .. } => Some(match remedy {
                FrameRemedy::AutoDetect => Self::AutoDetect,
                FrameRemedy::OwnModel => Self::OwnModel,
            }),
            WrongMeter::NoFifteenByteFrames => Some(Self::AutoDetect),
            WrongMeter::UnreadModel { .. }
            | WrongMeter::NoSixByteFrames
            | WrongMeter::UntoldFrameKind => None,
        }
    }
}

/// The address `err` is explained by, as [`Diagnosis::of`]'s `adapter`:
/// the one on `--adapter`, else a chosen Bluetooth device's, as an address on
/// `--adapter` is, when the error is about that device. A radio that is off
/// or missing is explained as for any open.
pub fn explaining_address<'a>(
    err: &Error,
    adapter: Option<&'a str>,
    chosen: Option<&'a str>,
) -> Option<&'a str> {
    let about_the_radio = matches!(err, Error::Bluetooth(issue) if issue.is_about_the_radio());
    adapter.or(chosen.filter(|_| !about_the_radio))
}

impl Diagnosis {
    /// Classify `err`, for a session given `adapter` on `--adapter` and with
    /// `picked` the meter the user chose (`None` under Auto-detect).
    ///
    /// Matched by variant rather than by [`ErrorKind`]: the help needs what
    /// each one carries, and the coarse kind carries none of it. Only
    /// unreadable data, which needs no more than its text, goes by kind.
    pub fn of(err: &Error, adapter: Option<&str>, picked: Option<registry::Listing>) -> Self {
        // A meter with the radio built in, by the name it was picked by when
        // the pick is that entry; the error names the maker's.
        let named = |model: &'static str| {
            picked
                .filter(|l| l.device.display_name() == model)
                .map_or(model, |l| l.display_name())
        };
        match err {
            // An address is explained by the link it named, not by the USB
            // bus: nothing on the bus could have answered it.
            Error::AdapterNotFound(selector) if dmm_lib::is_bluetooth_selector(selector) => {
                Self::NothingAtAddress {
                    address: selector.clone(),
                }
            }
            Error::AdapterNotFound(_) | Error::NotAnAdapter(_) => Self::AdapterNotFound,
            Error::NoTransportFound {
                bluetooth_searched, ..
            } => Self::NotFound {
                bluetooth_searched: *bluetooth_searched,
            },
            // A `Timeout` kind too, but no quiet meter: no meter was found.
            Error::DeviceNotIdentified {
                bridge,
                built_in_radio,
            } => Self::NotIdentified {
                bridge,
                built_in_radio: *built_in_radio,
            },
            Error::Bluetooth(_) => {
                if let Some(address) = adapter.filter(|a| dmm_lib::is_bluetooth_selector(a)) {
                    Self::AdapterUnreachable {
                        address: address.to_string(),
                    }
                } else if let Some(picked) = picked.filter(|l| l.device.bluetooth_only()) {
                    Self::BluetoothOnlyUnreachable {
                        model: picked.display_name(),
                        activation: picked.device.activation_instructions,
                    }
                } else {
                    Self::Other
                }
            }
            Error::BluetoothOnly {
                model,
                activation,
                miss: BluetoothOnlyMiss::NotInRange,
            } => Self::BluetoothOnlyNotFound {
                model: named(model),
                activation,
            },
            Error::BluetoothOnly { model, miss, .. } => Self::BluetoothNotSearched {
                model: named(model),
                miss: *miss,
            },
            // Unreadable as the entry chosen, but saying which to choose.
            Error::WrongMeter { reason, .. } => {
                MeterChoice::for_wrong_meter(reason).map_or(Self::BadData, Self::OtherMeter)
            }
            Error::CommandRejected(reason)
                if let Some(choice) = MeterChoice::for_rejected(reason) =>
            {
                Self::OtherMeter(choice)
            }
            // The variant, not the kind: a pulled cable's HID error names a
            // timeout too, and detection finding nothing is that kind.
            Error::Timeout => Self::NoResponse,
            _ if err.kind() == ErrorKind::Protocol => Self::BadData,
            _ => Self::Other,
        }
    }
}

/// What the app runs on: a message selects on `phone` or `computer` where
/// the reader has to tell it from the meter, or where only a computer has
/// the command line a sentence points to.
fn host() -> &'static str {
    if cfg!(target_os = "android") {
        "phone"
    } else {
        "computer"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dmm_lib::error::BluetoothIssue;

    /// Two sentences take the space English puts between them, and none in
    /// a language whose full stop needs none after it.
    #[test]
    fn two_sentences_join_as_the_language_writes_them() {
        assert_eq!(english().sentences("One.", "Two."), "One. Two.");
        let resources = [RESOURCES, crate::l10n::LIB_RESOURCES].concat();
        for id in ["ja", "zh-CN"] {
            let language = crate::l10n::find(id).expect("a shipped language");
            let l = Localizer::new(language, &resources, &crate::l10n::Options::default());
            assert_eq!(Help(&l).sentences("一。", "二。"), "一。二。", "{id}");
        }
    }

    /// Every message this crate looks up exists in en-US with the variables
    /// it is given, and every message in its hand-written files is used.
    /// The generated `lib.ftl` and `lib-specs.ftl` are looked up by text, not
    /// by `tr!`.
    #[test]
    fn the_shared_messages_match_their_uses() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let resources = [RESOURCES, crate::l10n::LIB_RESOURCES].concat();
        let owned = [
            "shared.ftl",
            "lib-names.ftl",
            "lib-errors.ftl",
            "lib-alarm.ftl",
        ];
        let problems = crate::l10n::check::check(&src, &resources, &owned);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn release_version_has_no_hash() {
        assert_eq!(version_string("0.5.0", "abc1234"), "0.5.0");
        assert_eq!(version_label("0.5.0", "abc1234"), "v0.5.0");
    }

    #[test]
    fn dev_version_carries_the_hash() {
        assert_eq!(
            version_string("0.6.0-dev", "abc1234"),
            "0.6.0-dev (abc1234)"
        );
        assert_eq!(
            version_label("0.6.0-dev", "abc1234"),
            "v0.6.0-dev (abc1234)"
        );
    }

    /// Both flags get their values wherever they sit, a subcommand included,
    /// as `dmm-cli read --mock-mode` does.
    #[test]
    fn completion_values_reach_the_flags_on_subcommands() {
        let cmd = clap::Command::new("t")
            .arg(clap::Arg::new("device").long("device"))
            .subcommand(
                clap::Command::new("read").arg(clap::Arg::new("mock_mode").long("mock-mode")),
            );
        let mut cmd = with_completion_values(cmd);
        let values = |cmd: &clap::Command, id: &str| -> Vec<String> {
            let arg = cmd.get_arguments().find(|a| a.get_id() == id).unwrap();
            arg.get_possible_values()
                .iter()
                .map(|v| v.get_name().to_string())
                .collect()
        };
        let devices = values(&cmd, "device");
        assert_eq!(devices[0], registry::AUTO_DEVICE_ID);
        assert_eq!(devices.len(), registry::listings().count() + 1);
        let read = cmd.find_subcommand_mut("read").unwrap();
        assert_eq!(values(read, "mock_mode").len(), MockMode::ALL.len());
    }

    /// `--mock-mode` takes what `MockMode`'s parser takes, and refuses the
    /// rest as a value outside clap's list, which `arg_errors` words: no
    /// English reason from the library, and no list in `--help`.
    #[test]
    fn mock_mode_parser_takes_aliases_and_words_a_refusal() {
        let cmd = || {
            clap::Command::new("t").arg(
                clap::Arg::new("mock_mode")
                    .long("mock-mode")
                    .value_parser(MockModeParser),
            )
        };
        let parse = |value: &str| {
            cmd()
                .try_get_matches_from(["t", "--mock-mode", value])
                .map(|m| *m.get_one::<MockMode>("mock_mode").unwrap())
        };
        for value in ["dcv", "DCV", "Dc-V", "ohms", "OVERLOAD", "acv-hz"] {
            assert_eq!(parse(value).ok(), value.parse::<MockMode>().ok(), "{value}");
            assert!(parse(value).is_ok(), "{value}");
        }
        let e = parse("volts").unwrap_err();
        assert_eq!(e.kind(), clap::error::ErrorKind::InvalidValue);
        let rendered = crate::l10n::arg_errors::render(&e, english().0, &[]);
        let rendered = rendered.to_string();
        assert!(
            rendered.starts_with(&format!(
                "error: invalid value 'volts' for '--mock-mode <mock_mode>'\n  \
                 [possible values: {}]\n",
                MockMode::label_list()
            )),
            "{rendered}"
        );
        assert!(!rendered.contains("unknown mock mode"), "{rendered}");
        assert!(
            cmd()
                .get_arguments()
                .all(|a| a.get_possible_values().is_empty())
        );
    }

    #[test]
    fn device_help_lists_every_registry_device() {
        let help = english().device_help("Device to connect to.");
        assert!(help.starts_with("Device to connect to.\n\nDevices:\n"));
        // Auto is not a registry entry, so nothing below would list it — and
        // it leads, being what a user who names nothing gets.
        let listing = help.split("Devices:\n").nth(1).expect("device list");
        assert!(
            listing.starts_with("  auto          Detect the connected meter (default)\n"),
            "{listing}"
        );
        for row in registry::listings() {
            assert!(help.contains(row.id()), "missing {}", row.id());
            assert!(
                help.contains(row.model_name()),
                "missing {}",
                row.display_name()
            );
        }
        assert!(help.contains("Also accepts aliases"));
    }

    /// Each device sits under its brand's heading, by its model name: the
    /// heading carries the brand the name would otherwise repeat.
    #[test]
    fn device_help_groups_devices_under_their_brand() {
        let help = english().device_help("x");
        let mut brand = None;
        let mut seen = 0;
        for line in help.split("Devices:\n").nth(1).unwrap().lines() {
            if let Some(heading) = line.strip_prefix("  ").filter(|l| !l.starts_with(' ')) {
                brand = registry::brand_groups()
                    .into_iter()
                    .find(|(b, _)| b.name() == heading);
                continue;
            }
            let Some(entry) = line.strip_prefix("    ") else {
                continue;
            };
            let (_, rows) = brand.as_ref().expect("an entry before any heading");
            let id = entry.split_whitespace().next().unwrap();
            let row = rows.iter().find(|l| l.id() == id).expect(line);
            assert!(entry.contains(row.model_name()), "{line}");
            seen += 1;
        }
        assert_eq!(seen, registry::listings().count());
        assert!(
            help.contains("\n  Voltcraft\n    vc650bt       VC650BT"),
            "{help}"
        );
        assert!(help.contains("\n  UNI-T\n"), "{help}");
        assert!(help.contains("    ut217a        UT217A"), "{help}");
    }

    #[test]
    fn only_a_list_offers_a_choice_of_adapter() {
        assert!(ConnectedAdapters::Listed(vec!["  [0] one".into()]).offers_choice());
        assert!(!ConnectedAdapters::None.offers_choice());
        assert!(!ConnectedAdapters::Unavailable.offers_choice());
    }

    /// Both binaries render these lines verbatim, so the header and the empty
    /// and unavailable wordings are part of their output, not an internal
    /// detail.
    #[test]
    fn connected_adapter_lines_match_each_outcome() {
        let lines = |a: ConnectedAdapters| english().adapter_lines(&a);
        assert_eq!(
            lines(ConnectedAdapters::None),
            ["No devices currently connected."]
        );
        assert_eq!(
            lines(ConnectedAdapters::Listed(vec![
                "  [0] one".into(),
                "  [1] two".into()
            ])),
            ["Connected devices:", "  [0] one", "  [1] two"]
        );
        assert_eq!(
            lines(ConnectedAdapters::Unavailable),
            ["Run 'dmm-cli list' to see connected devices."]
        );
    }

    /// A Bluetooth address typed the way Device Manager shows it gets the
    /// colon form back; anything else that is not twelve hex digits gets
    /// nothing. A build without the radio gets nothing either.
    #[test]
    fn a_colonless_address_is_shown_its_colon_form() {
        if !dmm_lib::BLUETOOTH_SUPPORTED {
            assert!(english().colonless_address_hint("123456789abc").is_none());
            return;
        }
        assert_eq!(
            english().colonless_address_hint("123456789abc").as_deref(),
            Some("If that is a Bluetooth address, write it 12:34:56:78:9A:BC.")
        );
        assert!(
            english()
                .colonless_address_hint("12:34:56:78:9A:BC")
                .is_none()
        );
        assert!(english().colonless_address_hint("123456789AB").is_none());
        assert!(english().colonless_address_hint("123456789ABCD").is_none());
        assert!(english().colonless_address_hint("12345678ZABC").is_none());
        assert!(english().colonless_address_hint("/dev/hidraw0").is_none());
        // Twelve bytes but not hex: no pair may split a character.
        assert!(english().colonless_address_hint("éééééé").is_none());
    }

    /// The CLI's copy of this list went four modes stale; rendering it from
    /// the table is only worth it if every mode really reaches the help.
    #[test]
    fn mock_mode_help_lists_every_mode() {
        let help = english().mock_mode_help("Pin the mock.", "--mock-mode dcv");
        assert!(help.starts_with("Pin the mock.\n\nModes: "));
        for mode in MockMode::ALL {
            assert!(help.contains(mode.label()), "missing {}", mode.label());
        }
        assert!(help.ends_with("Example: --mock-mode dcv"));
    }

    /// Both binaries render these lines verbatim: the CLI dims the indented
    /// ones, the GUI joins them with newlines, so a blank line would show up
    /// as a gap in the middle of a section.
    #[test]
    fn every_section_is_printable_on_every_platform() {
        for links in [
            LinksSearched::Usb,
            LinksSearched::UsbAndBluetooth { own: None },
            opendm40(),
            LinksSearched::BluetoothAt("12:34:56:78:9A:BC"),
            ut60bt(),
        ] {
            for section in english().sections(&links) {
                assert!(!section.link.is_empty());
                assert!(section.check.ends_with('.'), "{}", section.check);
                assert!(section.steps.iter().all(|line| !line.trim().is_empty()));
            }
        }
    }

    /// The help covers the links the open path actually tried, and no others:
    /// a cable-only meter, a build without the feature and a switched-off
    /// radio all reach the cable section alone.
    #[test]
    fn the_sections_are_the_links_that_were_searched() {
        let links = |l: LinksSearched| -> Vec<String> {
            english().sections(&l).into_iter().map(|s| s.link).collect()
        };
        assert_eq!(links(LinksSearched::Usb), ["USB cable"]);
        assert_eq!(
            links(LinksSearched::UsbAndBluetooth { own: None }),
            ["USB cable", "Bluetooth"]
        );
        assert_eq!(links(opendm40()), ["USB cable", "Bluetooth"]);
        assert_eq!(links(LinksSearched::BluetoothAt("4C:3C")), ["Bluetooth"]);
        assert_eq!(links(ut60bt()), ["Bluetooth"]);
    }

    /// A two-link meter's activation text carries its cable steps as the
    /// second paragraph: they print under the cable section, with or
    /// without the radio searched, and the Bluetooth section holds the
    /// radio's steps alone.
    #[test]
    fn a_two_link_meters_cable_steps_go_under_the_cable() {
        let activation = registry::find_device("opendm40")
            .expect("registry entry")
            .activation_instructions;
        let links = LinksSearched::UsbBluetoothOff {
            hint: "Pass --bluetooth in place of --no-bluetooth.",
            own: Some(activation),
        };
        let sections = english().sections(&links);
        assert!(sections[0].steps[0].starts_with("Over USB"));
        assert!(!sections[0].steps.iter().any(|s| s.contains("phone app")));
        // The radio is switched off, so its section is the hint alone.
        assert_eq!(
            sections[1].steps,
            ["Pass --bluetooth in place of --no-bluetooth."]
        );

        let links = LinksSearched::UsbAndBluetooth {
            own: Some(activation),
        };
        let sections = english().sections(&links);
        assert!(sections[0].steps.iter().any(|s| s.starts_with("Over USB")));
        assert!(sections[1].steps[0].starts_with("Over Bluetooth"));
        assert!(sections[1].steps.iter().all(|s| !s.trim().is_empty()));
    }

    /// A meter with the radio built in, as the binaries build its help from
    /// its registry entry.
    fn ut60bt() -> LinksSearched<'static> {
        let device = registry::find_device("ut60bt").expect("registry entry");
        LinksSearched::BluetoothOnly {
            model: device.display_name(),
            activation: device.activation_instructions,
        }
    }

    /// A meter with the radio built in and a link besides it — the DM40 has
    /// USB too — as the binaries build its help from its registry entry.
    fn opendm40() -> LinksSearched<'static> {
        let device = registry::find_device("opendm40").expect("registry entry");
        LinksSearched::UsbAndBluetooth {
            own: Some(device.activation_instructions),
        }
    }

    /// A meter with the radio built in is sent to its own switch, not to an
    /// adapter's, and not to the catalog: the user already named it.
    #[test]
    fn a_bluetooth_only_meter_gets_its_own_steps() {
        let links = ut60bt();
        assert_eq!(
            english().not_found_title(&links),
            "No UNI-T UT60BT found over Bluetooth"
        );
        let text = english().section_text(&english().sections(&links)[0]);
        assert!(
            text.starts_with(
                "Bluetooth: turn on Bluetooth on this computer and data transmission on the meter.\n  \
                 1. Turn the meter on\n  2. Long press SEL"
            ),
            "{text}"
        );
        assert!(!text.contains("adapter"), "{text}");
        assert!(!text.contains("supported-devices.md"), "{text}");
    }

    /// A meter with the radio built in and a link besides it is sent to its
    /// own steps in the Bluetooth section, with the cable section kept:
    /// both links were searched, and the app holding the meter's one
    /// Bluetooth connection is the likely reason nothing answered.
    #[test]
    fn a_two_link_meter_gets_its_own_steps_beside_the_cable_section() {
        let links = opendm40();
        assert_eq!(
            english().not_found_title(&links),
            "No meter found over USB or Bluetooth"
        );
        let sections = english().sections(&links);
        assert_eq!(sections.len(), 2, "the cable section stays");
        let text = english().section_text(&sections[1]);
        assert!(text.contains("Alientek phone app"), "{text}");
        assert!(!text.contains("supported-devices.md"), "{text}");
    }

    /// The titles are the user's first line of both binaries' help, and the
    /// GUI's notice title on top of that.
    #[test]
    fn the_title_names_what_was_looked_for() {
        assert_eq!(
            english().not_found_title(&LinksSearched::Usb),
            "No USB cable found"
        );
        assert_eq!(
            english().not_found_title(&LinksSearched::UsbAndBluetooth { own: None }),
            "No meter found over USB or Bluetooth"
        );
        assert_eq!(
            english().not_found_title(&LinksSearched::BluetoothAt("12:34:56:78:9A:BC")),
            "No Bluetooth device found at 12:34:56:78:9A:BC"
        );
        assert_eq!(
            LinksSearched::from_usb_failure(true),
            LinksSearched::UsbAndBluetooth { own: None }
        );
        assert_eq!(LinksSearched::from_usb_failure(false), LinksSearched::Usb);
    }

    /// An address nobody answered is answered with the scan, not with the
    /// catalog: the user already knows which adapter they meant.
    #[test]
    fn a_named_address_is_sent_to_the_scan() {
        let selected = english().sections(&LinksSearched::BluetoothAt("4C:3C"));
        let text = english().section_text(&selected[0]);
        assert!(text.contains("dmm-cli list"), "{text}");
        assert!(!text.contains("supported-devices.md"), "{text}");

        let unnamed = english().sections(&LinksSearched::UsbAndBluetooth { own: None });
        let text = english().section_text(&unnamed[1]);
        assert!(text.contains("supported-devices.md"), "{text}");
        assert!(!text.contains("dmm-cli list"), "{text}");
    }

    /// No product name in either binary: which adapters work is the catalog's
    /// business, and a message that names one dates the moment a second is
    /// supported.
    #[test]
    fn the_sections_name_no_product() {
        for links in [
            LinksSearched::Usb,
            LinksSearched::UsbAndBluetooth { own: None },
            opendm40(),
            LinksSearched::BluetoothAt("4C:3C"),
            ut60bt(),
        ] {
            for section in english().sections(&links) {
                let text = english().section_text(&section);
                assert!(!text.contains("UT-D07"), "{text}");
            }
        }
    }

    /// Each binary names its own way to turn the search back on, and the
    /// GUI's checkbox by the label it draws.
    #[test]
    fn each_binary_names_its_own_bluetooth_switch() {
        assert_eq!(
            english().cli_bluetooth_off_hint(true),
            "Pass --bluetooth in place of --no-bluetooth."
        );
        assert_eq!(
            english().cli_bluetooth_off_hint(false),
            "Pass --bluetooth, or run 'dmm-cli config set bluetooth on' to search on every run."
        );
        assert_eq!(
            english().gui_bluetooth_off_hint(),
            "Tick \"Look for Bluetooth devices\" in Settings (\u{2699})."
        );
    }

    /// The radio skipped only for its switch: a meter it could have found,
    /// no adapter named, searching off. The help then adds a Bluetooth
    /// section whose step is the app's own way to switch it on.
    #[test]
    fn a_switched_off_search_says_so_under_the_cable_help() {
        let entry = |id| registry::find_device(id).expect("registry entry");
        let ut61eplus = Some(entry("ut61eplus"));
        assert_eq!(
            bluetooth_switched_off(false, None, ut61eplus),
            dmm_lib::BLUETOOTH_SUPPORTED
        );
        assert_eq!(
            bluetooth_switched_off(false, None, None),
            dmm_lib::BLUETOOTH_SUPPORTED
        );
        assert!(!bluetooth_switched_off(true, None, ut61eplus));
        assert!(!bluetooth_switched_off(false, Some("00C5B27A"), ut61eplus));
        assert!(!bluetooth_switched_off(false, None, Some(entry("bm86x"))));

        let links = LinksSearched::UsbBluetoothOff {
            hint: "Pass --bluetooth in place of --no-bluetooth.",
            own: None,
        };
        assert_eq!(english().not_found_title(&links), "No USB cable found");
        let sections = english().sections(&links);
        let labels: Vec<&str> = sections.iter().map(|s| s.link.as_str()).collect();
        assert_eq!(labels, ["USB cable", "Bluetooth"]);
        assert_eq!(sections[1].check, "not searched.");
        assert_eq!(
            sections[1].steps,
            ["Pass --bluetooth in place of --no-bluetooth."]
        );
    }

    /// The short form drops the word the status line no longer needs; the
    /// full form is the one the errors use.
    #[test]
    fn the_two_forms_of_a_link_name() {
        assert_eq!(english().short_name(Link::Bluetooth), "Bluetooth");
        assert_eq!(Link::Bluetooth.full_name(false), "Bluetooth adapter");
        assert_eq!(english().short_name(Link::UsbCable), "USB cable");
        assert_eq!(Link::UsbCable.full_name(false), "USB cable");
    }

    /// The "no meter answered" help lists what to switch on, once per set of
    /// steps: every UT61+/UT161 model shares one block, and so do the UT8802
    /// and the UT8803.
    #[test]
    fn activation_help_lists_each_set_of_steps_once() {
        let devices = dmm_lib::devices_on_bridge("CP2110");
        assert!(devices.len() > 1, "CP2110 carries several meters");
        let groups = activation_groups(&devices);
        assert!(groups.len() < devices.len(), "nothing was grouped");

        let instructions: Vec<&str> = groups.iter().map(|(i, _)| *i).collect();
        let mut unique = instructions.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), instructions.len(), "a block is listed twice");

        // Every meter is named exactly once, under its own block.
        let named: Vec<&str> = groups.iter().flat_map(|(_, names)| names.clone()).collect();
        assert_eq!(named.len(), devices.len());
        let ut61 = groups
            .iter()
            .find(|(_, names)| names.contains(&"UNI-T UT61E+"))
            .expect("the UT61E+ is on the CP2110");
        assert!(ut61.1.contains(&"UT61B+"), "{:?}", ut61.1);
        assert!(ut61.0.contains("USB/Hz"), "{}", ut61.0);
    }

    #[test]
    fn stability_warning_names_the_model_and_the_level() {
        assert_eq!(
            english().stability_warning("UNI-T UT8803", Stability::Experimental),
            "UNI-T UT8803 support is experimental (unverified against real hardware)."
        );
        assert_eq!(
            english().stability_warning("UNI-T UT181A", Stability::PartlyVerified),
            "UNI-T UT181A support is partly verified (some modes and commands unconfirmed on real hardware)."
        );
    }

    /// The mock needs no hardware and the families short of verified carry
    /// their level; the tags tell the user what to expect before they plug
    /// anything in.
    #[test]
    fn device_help_tags_mock_and_unverified_devices() {
        let help = english().device_help("x");
        let mock_line = help
            .lines()
            .find(|l| l.trim_start().starts_with("mock"))
            .expect("mock listed");
        assert!(mock_line.contains("(no hardware required)"), "{mock_line}");
        assert!(help.contains("(experimental)"));
        assert!(help.contains("(partly verified)"));
    }

    /// The row `id` names, as Settings or `--device` would pick it.
    fn pick(id: &str) -> Option<registry::Listing> {
        Some(registry::resolve_listing(id).expect("a registry row"))
    }

    #[test]
    fn the_capture_command_names_the_row_picked() {
        assert_eq!(
            capture_command(pick("ut8803").expect("a row")),
            "dmm-cli --device ut8803 capture"
        );
    }

    const ADDRESS: &str = "12:34:56:78:9A:BC";

    /// Each failure a user can act on gets its own help, and the selector
    /// decides which link explains an adapter that matched nothing.
    #[test]
    fn each_open_failure_gets_its_own_diagnosis() {
        let of = |e: &Error| Diagnosis::of(e, None, None);
        assert_eq!(
            of(&Error::NoTransportFound {
                cables: vec![],
                bluetooth_searched: true
            }),
            Diagnosis::NotFound {
                bluetooth_searched: true
            }
        );
        assert_eq!(
            of(&Error::AdapterNotFound(ADDRESS.into())),
            Diagnosis::NothingAtAddress {
                address: ADDRESS.into()
            }
        );
        assert_eq!(
            of(&Error::AdapterNotFound("00C5B27A".into())),
            Diagnosis::AdapterNotFound
        );
        // A path is never an address, whatever it reads like.
        assert_eq!(
            of(&Error::NotAnAdapter("/dev/hidraw3".into())),
            Diagnosis::AdapterNotFound
        );
        assert_eq!(
            of(&Error::DeviceNotIdentified {
                bridge: "CP2110",
                built_in_radio: false
            }),
            Diagnosis::NotIdentified {
                bridge: "CP2110",
                built_in_radio: false
            }
        );
        assert_eq!(of(&Error::Timeout), Diagnosis::NoResponse);
        assert_eq!(
            of(&Error::InvalidResponse {
                message: "bad frame".into(),
                raw: vec![]
            }),
            Diagnosis::BadData
        );
        assert_eq!(
            of(&Error::NoTransportFound {
                cables: vec![],
                bluetooth_searched: false
            }),
            Diagnosis::NotFound {
                bluetooth_searched: false
            }
        );
        assert_eq!(of(&Error::LinkLost), Diagnosis::Other);
        // A read a signal cut short is the cable's error, not bad data.
        assert_eq!(of(&Error::interrupted()), Diagnosis::Other);
        // An address on `--adapter` explains only what the stack said.
        assert_eq!(
            Diagnosis::of(&Error::LinkLost, Some(ADDRESS), None),
            Diagnosis::Other
        );
    }

    /// Only the timeout variant is a quiet meter: a pulled cable's HID error
    /// names a timeout in its text, and must keep its own words.
    #[test]
    fn a_pulled_cable_is_not_a_quiet_meter() {
        let pulled = Error::cable_pulled();
        assert!(pulled.to_string().contains("timeout"), "{pulled}");
        assert_eq!(Diagnosis::of(&pulled, None, None), Diagnosis::Other);
    }

    /// A stack failure is explained by a Bluetooth address on `--adapter`
    /// first, then by a picked meter with the radio built in; a meter behind
    /// an adapter, or a USB selector, keeps the bare error.
    #[test]
    fn a_stack_failure_is_explained_by_what_it_was_reaching() {
        let stack = Error::Bluetooth(BluetoothIssue::Stack("Timed out after 10s".into()));
        assert_eq!(
            Diagnosis::of(&stack, Some(ADDRESS), pick("ut60bt")),
            Diagnosis::AdapterUnreachable {
                address: ADDRESS.into()
            }
        );
        let ut60bt = pick("ut60bt").expect("a row");
        assert_eq!(
            Diagnosis::of(&stack, Some("00C5B27A"), pick("ut60bt")),
            Diagnosis::BluetoothOnlyUnreachable {
                model: ut60bt.display_name(),
                activation: ut60bt.device.activation_instructions,
            }
        );
        assert_eq!(
            Diagnosis::of(&stack, None, pick("ut61eplus")),
            Diagnosis::Other
        );
        assert_eq!(Diagnosis::of(&stack, None, None), Diagnosis::Other);
    }

    /// A chosen device explains a failure about itself, not one about the
    /// radio; `--adapter` explains either, and comes first.
    #[test]
    fn a_chosen_device_explains_a_failure_about_itself() {
        let stack = Error::Bluetooth(BluetoothIssue::Stack("Timed out after 10s".into()));
        let off = Error::Bluetooth(BluetoothIssue::PoweredOff);
        let typed = "AB:CD:EF:01:23:45";
        assert_eq!(
            explaining_address(&stack, None, Some(ADDRESS)),
            Some(ADDRESS)
        );
        assert_eq!(explaining_address(&off, None, Some(ADDRESS)), None);
        assert_eq!(
            explaining_address(&stack, Some(typed), Some(ADDRESS)),
            Some(typed)
        );
        assert_eq!(
            explaining_address(&off, Some(typed), Some(ADDRESS)),
            Some(typed)
        );
        assert_eq!(
            explaining_address(&Error::Timeout, None, Some(ADDRESS)),
            Some(ADDRESS)
        );
    }

    /// A meter that is another than the one chosen says what to pick: the
    /// entry it names, or Auto-detect, or its own model; one that names
    /// nothing to pick stays unreadable data.
    #[test]
    fn another_meter_says_what_to_pick() {
        let wrong = |reason| Error::WrongMeter {
            reason,
            raw: Vec::new(),
        };
        let entry = |id| MeterChoice::Entry(registry::find_device(id).expect("an entry"));
        let of = |e: &Error| Diagnosis::of(e, None, None);
        assert_eq!(
            of(&wrong(WrongMeter::OtherSeries {
                found: "Brymen BM82x",
                opened: "Brymen BM86x",
                id: "bm82x",
            })),
            Diagnosis::OtherMeter(entry("bm82x"))
        );
        assert_eq!(
            of(&wrong(WrongMeter::OtherFrameKind {
                sent: 15,
                expected: 6,
                opened: "OWON B35T+",
                remedy: FrameRemedy::OwnModel,
            })),
            Diagnosis::OtherMeter(MeterChoice::OwnModel)
        );
        assert_eq!(
            of(&wrong(WrongMeter::NoFifteenByteFrames)),
            Diagnosis::OtherMeter(MeterChoice::AutoDetect)
        );
        assert_eq!(
            of(&wrong(WrongMeter::OtherFrame {
                code: 87,
                model: "Voltcraft VC871",
                frame: 15,
                opened: "OWON B35T+",
                id: "vc871",
            })),
            Diagnosis::OtherMeter(entry("vc871"))
        );
        assert_eq!(
            of(&wrong(WrongMeter::OtherFrameKind {
                sent: 6,
                expected: 15,
                opened: "Voltcraft VC871",
                remedy: FrameRemedy::AutoDetect,
            })),
            Diagnosis::OtherMeter(MeterChoice::AutoDetect)
        );
        for nothing_to_pick in [
            WrongMeter::NoSixByteFrames,
            WrongMeter::UntoldFrameKind,
            WrongMeter::UnreadModel {
                code: 83,
                why: dmm_lib::error::Unread::NotYet,
            },
        ] {
            assert_eq!(of(&wrong(nothing_to_pick)), Diagnosis::BadData);
        }
        assert_eq!(
            of(&Error::CommandRejected(Rejected::RelIsOn)),
            Diagnosis::Other
        );
        assert_eq!(
            of(&Error::CommandRejected(Rejected::OtherModel {
                code: 61,
                model: "OWON CMS061",
                opened: "OWON B35T+",
                id: "cms061",
            })),
            Diagnosis::OtherMeter(entry("cms061"))
        );
    }

    /// A switch the meter didn't take is the dial's to explain, wrapped in
    /// where the walk started or not; a reason that names its own way out
    /// is not.
    #[test]
    fn the_dial_explains_a_switch_not_taken() {
        let not_taken = Rejected::NeverAppeared {
            target: "22V".into(),
            now: "220V".into(),
            kind: TextKind::Range,
        };
        assert!(dial_explains(&not_taken));
        assert!(dial_explains(&Rejected::StartedIn {
            reason: Box::new(not_taken),
            mode: "DC V".into(),
        }));
        assert!(!dial_explains(&Rejected::MinMaxLocksRange));
        assert!(!dial_explains(&Rejected::StartedIn {
            reason: Box::new(Rejected::RelIsOn),
            mode: "DC V".into(),
        }));
        assert!(!dial_explains(&Rejected::Replay("range".into())));
    }

    /// Each app says what to pick in its own terms, by the name the pick's
    /// brand sells the meter under.
    #[test]
    fn each_app_says_what_to_pick_in_its_terms() {
        let cms061 = MeterChoice::Entry(registry::find_device("cms061").expect("an entry"));
        let help = english();
        assert_eq!(
            help.gui_choose_meter(cms061, pick("b35t+")),
            "Pick OWON CMS061 or Auto-detect in Settings (\u{2699})."
        );
        assert_eq!(
            help.cli_choose_meter(cms061, pick("b35t+")),
            "Pass --device cms061, or --device auto."
        );
        // Under Auto-detect, which opened it, only the entry.
        assert_eq!(
            help.gui_choose_meter(cms061, None),
            "Pick OWON CMS061 in Settings (\u{2699})."
        );
        assert_eq!(help.cli_choose_meter(cms061, None), "Pass --device cms061.");
        assert_eq!(
            help.gui_choose_meter(MeterChoice::OwnModel, None),
            "Pick the meter's own model in Settings (\u{2699})."
        );
        assert_eq!(
            help.cli_choose_meter(MeterChoice::OwnModel, None),
            "Pass --device with the meter's own model; --help lists them."
        );
        assert_eq!(
            help.gui_choose_meter(MeterChoice::AutoDetect, None),
            "Pick Auto-detect in Settings (\u{2699})."
        );
        let sold_as = pick("ut217a");
        assert_eq!(
            help.gui_choose_meter(cms061, sold_as),
            "Pick UNI-T UT217A or Auto-detect in Settings (\u{2699})."
        );
        assert_eq!(
            help.cli_choose_meter(cms061, sold_as),
            "Pass --device ut217a, or --device auto."
        );
        assert_eq!(
            help.cli_choose_meter(MeterChoice::AutoDetect, None),
            "Pass --device auto."
        );
        assert_eq!(
            help.other_model("UT161E", "UNI-T UT61E+"),
            "The meter reports \"UT161E\", not the UNI-T UT61E+ selected."
        );
    }

    /// A meter with the radio built in, not found or not looked for, goes by
    /// the name it was picked by, a sold-as name included; with no pick, or
    /// a pick of another meter since, by the error's.
    #[test]
    fn a_radio_meter_goes_by_its_pick() {
        let missed = |miss| Error::BluetoothOnly {
            model: "OWON CMS061",
            activation: "steps",
            miss,
        };
        let sold_as = pick("ut217a").expect("a row");
        assert_ne!(sold_as.display_name(), "OWON CMS061");
        assert_eq!(
            Diagnosis::of(&missed(BluetoothOnlyMiss::NotInRange), None, Some(sold_as)),
            Diagnosis::BluetoothOnlyNotFound {
                model: sold_as.display_name(),
                activation: "steps",
            }
        );
        assert_eq!(
            Diagnosis::of(&missed(BluetoothOnlyMiss::NotInRange), None, None),
            Diagnosis::BluetoothOnlyNotFound {
                model: "OWON CMS061",
                activation: "steps",
            }
        );
        for miss in [
            BluetoothOnlyMiss::SwitchedOff,
            BluetoothOnlyMiss::NotBuilt,
            BluetoothOnlyMiss::UsbAdapter,
        ] {
            assert_eq!(
                Diagnosis::of(&missed(miss), None, Some(sold_as)),
                Diagnosis::BluetoothNotSearched {
                    model: sold_as.display_name(),
                    miss
                }
            );
            assert_eq!(
                Diagnosis::of(&missed(miss), None, None),
                Diagnosis::BluetoothNotSearched {
                    model: "OWON CMS061",
                    miss
                }
            );
        }
        // Settings now naming another meter does not rename this one.
        assert_eq!(
            Diagnosis::of(
                &missed(BluetoothOnlyMiss::SwitchedOff),
                None,
                pick("ut60bt")
            ),
            Diagnosis::BluetoothNotSearched {
                model: "OWON CMS061",
                miss: BluetoothOnlyMiss::SwitchedOff
            }
        );
    }
}
