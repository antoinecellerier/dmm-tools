//! The command line: its flags and their help, parsed into what overrides the
//! settings for a session, and the recording `--replay` plays.

use crate::{app, settings, theme, version_string};
use clap::builder::{PossibleValue, ValueParser};
use clap::{CommandFactory, FromArgMatches, Parser, ValueEnum};
use dmm_lib::clock::ClockFlagError;
use dmm_lib::protocol::registry;
use dmm_lib::replay::Replay;
use dmm_shared::l10n::{Localizer, arg_errors, clap_help, help_layout};
use dmm_shared::session::{self, MockOnly, UnknownDevice};
use dmm_shared::tr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

/// The command line. Its doc comments are `--help`'s English, which
/// `gui-help.ftl` carries for translation; the help built as the run starts
/// is added by [`with_run_time_help`], never here, or it would land in that
/// file.
#[derive(Parser)]
#[command(
    name = "dmm-gui",
    version = version_string(),
    about = "GUI application for USB and Bluetooth digital multimeters"
)]
struct Args {
    /// Device to connect to [auto, ut61eplus, ut8803, ut171, ut181a, mock, ...]
    #[arg(long)]
    device: Option<String>,

    // Help from the shared catalog (`with_flag_help`): dmm-cli words it too.
    #[arg(long, value_parser = dmm_shared::help::MockModeParser)]
    mock_mode: Option<dmm_lib::mock::MockMode>,

    /// Theme override
    #[arg(long)]
    theme: Option<String>,

    /// Graphics renderer
    #[arg(long, value_enum)]
    renderer: Option<RendererFlag>,

    // `--adapter` and `--no-bluetooth` take their help from the shared
    // catalog at run time (`with_flag_help`): dmm-cli words them the same.
    #[arg(long, value_name = "SERIAL_PATH_OR_ADDRESS")]
    adapter: Option<String>,

    #[arg(long)]
    no_bluetooth: bool,

    /// Play back a file written by 'dmm-cli read --format replay' or by
    /// Export… → Replay…, instead of connecting to a meter
    #[arg(long, value_name = "FILE", conflicts_with_all = ["device", "mock_mode"])]
    replay: Option<PathBuf>,

    /// Open an exported CSV, JSON or replay file, with its markers, instead
    /// of connecting to a meter
    #[arg(
        long,
        value_name = "FILE",
        conflicts_with_all = ["device", "mock_mode", "replay", "mock_clock_scale", "mock_clock_preseed"]
    )]
    import: Option<PathBuf>,

    /// Print a shell completion script and exit
    #[arg(long, value_enum, value_name = "SHELL", exclusive = true)]
    completions: Option<clap_complete::Shell>,

    /// Run session time at FACTOR times real time (a simulated meter or a
    /// replay only). Hidden: a contributor tool for screenshots and
    /// performance runs, documented in docs/development.md.
    #[arg(long, hide = true, value_name = "FACTOR", value_parser = parse_clock_scale)]
    mock_clock_scale: Option<f64>,

    /// Start the session with SECS of history, produced instantly (a
    /// simulated meter or a replay only). Hidden for the same reason as
    /// --mock-clock-scale.
    #[arg(long, hide = true, value_name = "SECS")]
    mock_clock_preseed: Option<f64>,

    /// Draw the meter's buttons and dropdowns during a --replay, where a click
    /// is only refused. Hidden: a contributor tool for doc screenshots and for
    /// a look at the buttons of a meter nobody here owns.
    #[arg(long, hide = true, requires = "replay")]
    replay_draws_keys: bool,

    /// Show the update notice for TAG (`v0.8.0` or `dev-<hash>`) without
    /// asking GitHub or saving anything. Hidden: a contributor tool for
    /// screenshots, documented in docs/development.md.
    #[arg(long, hide = true, value_name = "TAG", value_parser = parse_update_notice)]
    update_notice: Option<app::update_check::Tag>,

    /// Count the replayed meter as one on the bench for the capture ask,
    /// which a replay otherwise never raises: its first reading is noted in
    /// the settings file and, a few days on, its capture asked for. Hidden:
    /// a contributor tool, documented in docs/development.md.
    #[arg(long, hide = true, requires = "replay")]
    replay_capture_ask: bool,

    /// Open no meter: every Connect finds none, and a Bluetooth scan hears
    /// COUNT made-up devices instead of the radio's. Hidden: a contributor
    /// tool for screenshots of the Bluetooth device choice, documented in
    /// docs/development.md.
    #[arg(long, hide = true, value_name = "COUNT")]
    bluetooth_scenario: Option<u8>,
}

/// What `--renderer` takes.
#[derive(Clone, Copy, ValueEnum)]
enum RendererFlag {
    #[cfg(not(target_os = "android"))]
    Wgpu,
    Glow,
}

fn parse_update_notice(s: &str) -> Result<app::update_check::Tag, String> {
    app::update_check::Tag::parse(s).ok_or_else(|| "expected vX.Y.Z or dev-<hash>".to_string())
}

/// `--mock-clock-scale`'s factor. `max`, which `dmm-cli read` takes, is
/// refused by name rather than as a bad number: it would race a replay
/// through to its end before the window drew.
fn parse_clock_scale(s: &str) -> Result<f64, String> {
    if s == "max" {
        return Err("'max' is for converting a replay with dmm-cli read; \
                    the GUI would play the whole file at once, so give a factor"
            .to_string());
    }
    s.parse()
        .map_err(|_| format!("expected a number, got '{s}'"))
}

/// CLI overrides to apply on top of persisted settings for this session.
pub(crate) struct CliOverrides {
    pub device: Option<String>,
    pub mock_mode: Option<dmm_lib::mock::MockMode>,
    pub theme: Option<settings::ThemeChoice>,
    /// The user's themes folder, when `--theme` named a theme and so read it.
    pub(crate) user_themes: Option<theme::named::ThemeCatalog>,
    pub renderer: Option<eframe::Renderer>,
    pub adapter: Option<String>,
    /// `--no-bluetooth`: no Bluetooth scanning for this session, whatever the
    /// saved setting says.
    pub no_bluetooth: bool,
    /// Time base for this session's readings: real unless a `--mock-clock-*`
    /// flag was given. Under `--replay` the first Connect pins its origin to
    /// the recording's own start.
    pub clock: dmm_lib::Clock,
    /// The recording this session plays instead of opening a meter.
    pub replay: Option<ReplaySource>,
    /// `--import`: the file this session opens instead of a meter.
    pub import: Option<PathBuf>,
    /// `--update-notice`: the release the top bar links to, in place of
    /// asking GitHub.
    pub(crate) update_notice: Option<app::update_check::Tag>,
    /// `--bluetooth-scenario`: the made-up devices a scan hears.
    pub(crate) bluetooth_scenario: Option<usize>,
    /// The radius of the screen's rounded corners in pixels, where the
    /// window fills such a screen (a phone); 0 for a window on a desktop.
    pub(crate) screen_corner_px: f32,
}

#[cfg(any(test, target_os = "android"))]
impl CliOverrides {
    /// No flag given: every override unset, the clock real. Tests set the
    /// flag they are about with struct-update syntax.
    pub(crate) fn none() -> Self {
        Self {
            device: None,
            mock_mode: None,
            theme: None,
            user_themes: None,
            renderer: None,
            adapter: None,
            no_bluetooth: false,
            clock: dmm_lib::Clock::real(),
            replay: None,
            import: None,
            update_notice: None,
            bluetooth_scenario: None,
            screen_corner_px: 0.0,
        }
    }
}

/// A recording to play back, and the file it came from.
///
/// The parsed recording is shared rather than re-read: a Disconnect/Connect
/// re-opens it. The path is carried alongside because only the file name says
/// *which* session is on screen, and the recording itself does not know it.
pub(crate) struct ReplaySource {
    pub replay: Arc<Replay>,
    pub path: PathBuf,
    /// `--replay-draws-keys`: the recording's meter keeps its buttons and
    /// dropdowns on screen.
    pub draws_keys: bool,
    /// `--replay-capture-ask`: the recording's meter counts as one on the
    /// bench for the capture ask.
    pub asks_capture: bool,
    /// Wall time the recording started at, which the first Connect makes this
    /// session's zero.
    pub recorded: SystemTime,
}

#[cfg(test)]
impl ReplaySource {
    /// A one-frame UT61E+ recording, for tests that only need the session to
    /// be a playback.
    pub(crate) fn fixture() -> Self {
        Self {
            replay: Arc::new(
                Replay::parse(
                    "# dmm-replay 1\n\
                     # device: ut61eplus\n\
                     # recorded: 2026-09-02T10:00:00Z\n\
                     0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n",
                )
                .expect("a well-formed recording"),
            ),
            path: PathBuf::from("bench.replay"),
            draws_keys: false,
            asks_capture: false,
            // The `# recorded:` line above, as the loader would parse it.
            recorded: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_788_343_200),
        }
    }
}

/// The command line, worded in `l`'s language: its `--help`, and the
/// errors that end the run before a window opens. `saved` is the settings
/// file's half, which `--device` overrides.
pub(super) fn parse_args(l: &Localizer, saved: &dmm_shared::SharedSettings) -> CliOverrides {
    match parse_from(l, saved, std::env::args_os()) {
        Ok(Parsed::Run(overrides)) => *overrides,
        Ok(Parsed::Completions(shell)) => {
            clap_complete::generate(
                shell,
                &mut completion_command(),
                "dmm-gui",
                &mut std::io::stdout(),
            );
            std::process::exit(0);
        }
        Err(e) => arg_errors::exit(e, l, &[]),
    }
}

/// What a command line asks for.
enum Parsed {
    /// `--completions`: a shell's completion script, and nothing else.
    Completions(clap_complete::Shell),
    /// A session, with the flags that override its settings.
    Run(Box<CliOverrides>),
}

/// [`parse_args`] on the command line `args`: what it asks for, or the
/// error that ends the run, worded in `l`'s language.
fn parse_from<I, T>(
    l: &Localizer,
    saved: &dmm_shared::SharedSettings,
    args: I,
) -> Result<Parsed, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let mut cmd = command(l);
    let matches = cmd.try_get_matches_from_mut(args)?;
    let args = Args::from_arg_matches(&matches)?;
    if let Some(shell) = args.completions {
        return Ok(Parsed::Completions(shell));
    }

    // A typed --device is stored under its listing row's id, so a sold-as
    // name (`ut217a`) keeps its own row rather than the maker's, as the
    // Settings row and `dmm-cli` do; a name nothing answers to ends the run.
    let pick = dmm_shared::session::resolve_device(args.device.as_deref(), Some(saved)).map_err(
        |UnknownDevice(raw)| {
            let reason = l.help().unknown_device().into_owned();
            arg_errors::refused(&cmd, "device", &raw, reason)
        },
    )?;
    // Only the typed one is an override: the saved one is already the
    // Settings row, and detection writes over it.
    let device = args.device.is_some().then(|| pick.id().to_string());

    // Parse --theme if provided. A named theme reads the user's themes
    // folder, whose files may replace a built-in; the modes never do.
    let mut user_themes = None;
    let theme = args
        .theme
        .as_deref()
        .map(|t| {
            use settings::{ThemeChoice, ThemeMode};
            Ok(match t {
                "dark" => ThemeChoice::Mode(ThemeMode::Dark),
                "light" => ThemeChoice::Mode(ThemeMode::Light),
                "system" => ThemeChoice::Mode(ThemeMode::System),
                other => {
                    let catalog = theme::named::discover_user();
                    let found = theme::named::find(other, &catalog.themes).map(|t| t.name.clone());
                    let Some(name) = found else {
                        let values = theme_values(&catalog.themes);
                        return Err(not_one_of(&cmd, "theme", other, values));
                    };
                    user_themes = Some(catalog);
                    ThemeChoice::Named(name)
                }
            })
        })
        .transpose()?;

    let renderer = args.renderer.map(|r| match r {
        #[cfg(not(target_os = "android"))]
        RendererFlag::Wgpu => eframe::Renderer::Wgpu,
        RendererFlag::Glow => eframe::Renderer::Glow,
    });

    let replay = args
        .replay
        .map(|path| {
            let typed = path.display().to_string();
            load_replay(path, args.replay_draws_keys, l)
                .map(|source| ReplaySource {
                    asks_capture: args.replay_capture_ask,
                    ..source
                })
                .map_err(|reason| arg_errors::refused(&cmd, "replay", &typed, reason))
        })
        .transpose()?;

    let (device, clock) = resolve_device_and_clock(
        l,
        device,
        pick.selection(),
        replay.as_ref().map(|source| source.replay.listing.id()),
        args.mock_mode.is_some(),
        args.mock_clock_scale,
        args.mock_clock_preseed,
    )
    .map_err(|r| {
        let typed = matches
            .get_raw(r.id)
            .into_iter()
            .flatten()
            .next()
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        arg_errors::refused(&cmd, r.id, &typed, r.reason)
    })?;

    Ok(Parsed::Run(Box::new(CliOverrides {
        device,
        mock_mode: args.mock_mode,
        theme,
        user_themes,
        renderer,
        adapter: args.adapter,
        no_bluetooth: args.no_bluetooth,
        clock,
        replay,
        import: args.import,
        update_notice: args.update_notice,
        bluetooth_scenario: args.bluetooth_scenario.map(usize::from),
        screen_corner_px: 0.0,
    })))
}

/// An option's value refused after parsing: the option's id, and why in
/// the user's language.
#[derive(Debug, PartialEq)]
struct Refusal {
    id: &'static str,
    reason: String,
}

/// Resolve the device and the session clock from the flags that decide them.
///
/// Split out of [`parse_args`] because it holds two rules worth testing on
/// their own: the clock flags are validated like `--theme`, and the
/// mock-only flags are refused unless the session's device is simulated
/// ([`session::mock_flags_fit`]): a bent session clock would stamp a
/// USB-paced meter's readings with instants it never produced, and nothing
/// implies the mock.
///
/// `typed` is the canonical id `--device` resolved to, `None` when the flag
/// was not given; `session` is the device the session opens, typed or
/// saved. `replay_device` is the meter a `--replay` file names, which clap
/// has already refused `--device` and `--mock-mode` alongside: it is the
/// session's device, and takes the clock flags. The id returned is the one
/// to pin for the session, the replay's or the typed one. A refusal is
/// worded in `l`'s language.
fn resolve_device_and_clock(
    l: &Localizer,
    typed: Option<String>,
    session: registry::Selection,
    replay_device: Option<&'static str>,
    mock_mode_given: bool,
    scale: Option<f64>,
    preseed: Option<f64>,
) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
    let clock = dmm_lib::Clock::from_flags(scale, preseed).map_err(|e| Refusal {
        id: match e {
            ClockFlagError::ScaleNotPositive(_) => "mock_clock_scale",
            ClockFlagError::PreseedOutOfRange(_) => "mock_clock_preseed",
        },
        reason: l.clock_flag(&e),
    })?;
    if let Some(id) = replay_device {
        return Ok((Some(id.to_string()), clock));
    }
    let clock_given = scale.is_some() || preseed.is_some();
    session::mock_flags_fit(session, mock_mode_given, clock_given).map_err(|flag| Refusal {
        id: match flag {
            MockOnly::MockMode => "mock_mode",
            MockOnly::Clock if scale.is_some() => "mock_clock_scale",
            MockOnly::Clock => "mock_clock_preseed",
        },
        reason: l.help().mock_only(flag).into_owned(),
    })?;
    Ok((typed, clock))
}

/// Load `--replay`'s file, with the wall time its header says the recording
/// started at; why not, in `l`'s language, if it won't load.
///
/// A file that will not load is a bad flag value, reported the way a bad
/// `--device` is: at the command line, before a window exists to show it in.
pub(super) fn load_replay(
    path: PathBuf,
    draws_keys: bool,
    l: &Localizer,
) -> Result<ReplaySource, String> {
    let replay = dmm_shared::replay::load(&path).map_err(|e| l.error(&e))?;
    let recorded = dmm_shared::replay::recorded_at(&replay).map_err(|e| l.read_error(&e))?;
    Ok(ReplaySource {
        replay: Arc::new(replay),
        path,
        draws_keys,
        asks_capture: false,
        recorded,
    })
}

/// `value` of the option `id`, refused after parsing as none of `values`:
/// worded as clap words a value outside the ones it lists.
fn not_one_of(cmd: &clap::Command, id: &str, value: &str, values: Vec<String>) -> clap::Error {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    let arg = cmd
        .get_arguments()
        .find(|a| a.get_id() == id)
        .map_or_else(|| format!("--{id}"), ToString::to_string);
    let mut e = clap::Error::new(ErrorKind::InvalidValue).with_cmd(cmd);
    e.insert(ContextKind::InvalidArg, ContextValue::String(arg));
    e.insert(
        ContextKind::InvalidValue,
        ContextValue::String(value.to_string()),
    );
    e.insert(ContextKind::ValidValue, ContextValue::Strings(values));
    e
}

/// The command line as `l` words its help: the doc comments through
/// `gui-help.ftl` ([`clap_help`]), then the help built at run time, and
/// clap's own words ([`help_layout`]). What [`parse_args`] parses with and
/// prints `--help` from.
fn command(l: &Localizer) -> clap::Command {
    let cmd = clap_help::translate(Args::command(), l, &no_described_values);
    help_layout::localize(with_run_time_help(cmd, l), l)
}

/// The values parser [`clap_help::translate`] asks for: none, as the only
/// values dmm-gui lists, the shells, say nothing about themselves.
fn no_described_values(_: &str, _: Vec<PossibleValue>, _: bool) -> Option<ValueParser> {
    None
}

/// The help made as the run starts, in `l`'s language: the device and mock
/// mode lists, which come from the registry and the mock, the themes, and
/// the project link after the options.
fn with_run_time_help(cmd: clap::Command, l: &Localizer) -> clap::Command {
    with_flag_help(cmd, l)
        .after_long_help(l.help().project_link_line())
        .mut_arg("device", |a| a.long_help(build_device_help(l)))
        .mut_arg("theme", with_theme_list)
}

/// The help of the flags both binaries take, worded once in the shared
/// catalog rather than from a doc comment each.
fn with_flag_help(cmd: clap::Command, l: &Localizer) -> clap::Command {
    let help = l.help();
    let mock_mode = help.gui_mock_mode_flag();
    let mock_mode_long = help.mock_mode_help(&mock_mode, "dmm-gui --device mock --mock-mode dcv");
    cmd.mut_arg("mock_mode", |a| {
        a.help(mock_mode.into_owned()).long_help(mock_mode_long)
    })
    .mut_arg("adapter", |a| a.help(help.adapter_flag().into_owned()))
    .mut_arg("no_bluetooth", |a| {
        a.help(help.gui_no_bluetooth_flag().into_owned())
    })
}

/// `--theme`'s help followed by the themes, which only exist at run time:
/// `--help` shows them, and the completion scripts offer them.
fn with_theme_list(arg: clap::Arg) -> clap::Arg {
    let help = arg.get_help().map(ToString::to_string).unwrap_or_default();
    arg.help(format!("{help} [{}]", theme_values(&[]).join(", ")))
}

/// Build long help text for --device from the registry.
fn build_device_help(l: &Localizer) -> String {
    l.help().device_help(&tr!(l, "command-line-device-intro"))
}

/// What `--theme` accepts, as `--help` and the error for a bad value list it:
/// the modes, then the themes as the Theme row lists them, `user` files
/// included and each name once.
fn theme_values(user: &[theme::named::NamedTheme]) -> Vec<String> {
    let named = theme::named::listed(user)
        .into_iter()
        .map(|t| theme::named::flag_name(&t.name));
    ["dark", "light", "system"]
        .map(String::from)
        .into_iter()
        .chain(named)
        .collect()
}

/// The command `--completions` writes a script for: the parsing one, with
/// the device ids and mock modes a shell offers.
fn completion_command() -> clap::Command {
    let cmd = with_flag_help(Args::command(), &crate::l10n::english());
    dmm_shared::help::with_completion_values(cmd).mut_arg("theme", with_theme_list)
}

#[cfg(test)]
mod tests;
