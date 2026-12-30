//! dmm-gui as a library: the desktop binary is `main.rs` calling [`run`].

mod a11y;
mod app;
mod changelog;
#[cfg(target_os = "linux")]
mod desktop_entry;
mod display;
mod file_dialog;
mod graph;
mod l10n;
mod listbox;
mod markers;
mod recording;
mod settings;
mod specs;
#[cfg(any(test, target_os = "android"))]
mod talkback;
mod text_marks;
mod theme;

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

/// Placeholder string for missing/unavailable data values in the UI.
pub(crate) const NO_DATA: &str = "---";

fn version_string() -> &'static str {
    dmm_shared::help::version_string(env!("CARGO_PKG_VERSION"), env!("GIT_HASH"))
}

/// Version string for the app (shown in top bar, right side).
pub(crate) fn version_label() -> String {
    dmm_shared::help::version_label(env!("CARGO_PKG_VERSION"), env!("GIT_HASH"))
}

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

/// An option's value refused after parsing: the option's id, and why in
/// the user's language.
#[derive(Debug, PartialEq)]
struct Refusal {
    id: &'static str,
    reason: String,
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

/// Load `--replay`'s file, with the wall time its header says the recording
/// started at; why not, in `l`'s language, if it won't load.
///
/// A file that will not load is a bad flag value, reported the way a bad
/// `--device` is: at the command line, before a window exists to show it in.
fn load_replay(path: PathBuf, draws_keys: bool, l: &Localizer) -> Result<ReplaySource, String> {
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

/// The command `--completions` writes a script for: the parsing one, with
/// the device ids and mock modes a shell offers.
fn completion_command() -> clap::Command {
    let cmd = with_flag_help(Args::command(), &crate::l10n::english());
    dmm_shared::help::with_completion_values(cmd).mut_arg("theme", with_theme_list)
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

/// The command line, worded in `l`'s language: its `--help`, and the
/// errors that end the run before a window opens. `saved` is the settings
/// file's half, which `--device` overrides.
fn parse_args(l: &Localizer, saved: &dmm_shared::SharedSettings) -> CliOverrides {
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

/// Install icon and .desktop file so Wayland compositors (GNOME, etc.) can show
/// the app icon in alt-tab and the task bar. Runs once per launch; overwrites
/// stale files from older versions.
///
/// The .desktop `Exec` line is set to the current binary path so the entry is
/// valid whether the app is run via `cargo run` or from an installed location.
/// GNOME's `g_app_info_get_all()` silently drops entries whose `Exec` binary
/// doesn't exist, which would make the icon invisible.
#[cfg(target_os = "linux")]
fn install_desktop_integration() {
    use directories::BaseDirs;
    use std::fs;

    let Some(base_dirs) = BaseDirs::new() else {
        log::debug!("could not determine XDG base directories, skipping desktop integration");
        return;
    };
    let data_dir = base_dirs.data_dir();

    // Icon files (embedded at compile time).
    let icons: &[(&str, &[u8])] = &[
        (
            "icons/hicolor/256x256/apps/dmm-tools.png",
            include_bytes!("../../../assets/icon-256.png"),
        ),
        (
            "icons/hicolor/scalable/apps/dmm-tools.svg",
            include_bytes!("../../../assets/icon.svg"),
        ),
    ];
    // Only rewrite what actually differs. This runs before the window is
    // created on every launch, and unconditionally writing a 256x256 PNG, an
    // SVG and the .desktop file — then spawning gtk-update-icon-cache and
    // waiting for it to exit — is a visible blank period at startup, paid
    // every time to reproduce bytes that are already on disk.
    let mut icons_changed = false;
    for (rel_path, content) in icons {
        icons_changed |= write_if_changed(&data_dir.join(rel_path), content);
    }

    // Desktop entry — Exec points to whatever binary is currently running.
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| fs::canonicalize(p).ok());
    if let Some(exe_path) = exe {
        // A path that isn't UTF-8 can't be written into the entry as it is.
        match exe_path.to_str() {
            Some(exe) => {
                let desktop = desktop_entry::contents(exe);
                let desktop_path = data_dir.join("applications/dmm-tools.desktop");
                write_if_changed(&desktop_path, desktop.as_bytes());
            }
            None => log::debug!("no desktop entry: {} isn't UTF-8", exe_path.display()),
        }
    }

    // Update the GTK icon cache so GNOME can find the icon without a session
    // restart — but only when an icon actually changed. This spawns a process
    // and blocks until it exits, which is the bulk of the startup cost.
    if icons_changed {
        let icon_dir = data_dir.join("icons/hicolor");
        let _ = std::process::Command::new("gtk-update-icon-cache")
            .args(["-f", "-t"])
            .arg(&icon_dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        log::debug!("desktop integration files installed, icon cache refreshed");
    } else {
        log::debug!("desktop integration already up to date");
    }
}

/// Write `content` to `path` unless it is already exactly that.
///
/// Returns whether anything was written. Creates parent directories on
/// demand, and writes atomically: a launch killed mid-write leaves the old
/// entry or icon, never a cut one. Errors are ignored: desktop integration
/// is best-effort, and a read-only or absent data dir must not stop the GUI
/// starting.
#[cfg(target_os = "linux")]
fn write_if_changed(path: &std::path::Path, content: &[u8]) -> bool {
    if std::fs::read(path).is_ok_and(|existing| existing == content) {
        return false;
    }
    dmm_shared::write_atomic(path, content).is_ok()
}

/// Lets go of the console Windows opens beside the window when dmm-gui is
/// started from Explorer or a shortcut, whose closing would end the app. A
/// console holding this process alone was made for it; one a shell shares
/// stays, so a terminal launch keeps its help, redirection and logs
/// (docs/ux-design.md, "The console stays for terminal launches").
#[cfg(windows)]
#[expect(unsafe_code, reason = "three Win32 console calls, no other unsafe")]
fn free_own_console() {
    use windows_sys::Win32::System::Console::{
        FreeConsole, GetConsoleProcessList, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        SetStdHandle,
    };
    // Two entries tell "this process alone" from "shared": with more
    // attached, the call returns the count it would need, still above 1.
    let mut processes = [0u32; 2];
    // SAFETY: the buffer is valid for writes of the length passed, and
    // outlives the call.
    let attached = unsafe { GetConsoleProcessList(processes.as_mut_ptr(), processes.len() as u32) };
    if attached == 1 {
        // SAFETY: takes no arguments.
        unsafe { FreeConsole() };
        // The std handles still hold the freed console's handle values,
        // which a later file open can be handed again: null them, so a log
        // line is dropped by Rust's stdio instead of landing in that file.
        for handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: takes plain values; null is a valid "no handle".
            unsafe { SetStdHandle(handle, std::ptr::null_mut()) };
        }
    }
}

/// The renderer a session starts on unless `--renderer` names one.
#[cfg(not(target_os = "android"))]
const FIRST_RENDERER: eframe::Renderer = eframe::Renderer::Wgpu;
/// The Android build has glow alone.
#[cfg(target_os = "android")]
const FIRST_RENDERER: eframe::Renderer = eframe::Renderer::Glow;

/// The handle `android_main` receives and [`run_android`] takes.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

#[cfg(target_os = "android")]
pub use talkback::{News, ScreenReader, ScreenReaderLink, TreeSink};

#[cfg(target_os = "android")]
pub use file_dialog::FilePicker;

/// What the Android entry point decides before the window opens, in place
/// of a command line.
#[cfg(target_os = "android")]
pub struct AndroidStart {
    /// Open on the simulated meter, for a run with no meter at hand.
    pub mock: bool,
    /// A replay file to play back as `--replay` does, in place of the
    /// simulated meter or Settings' device.
    pub replay: Option<PathBuf>,
    /// `--replay-draws-keys`: the replay's meter keeps its buttons and
    /// dropdowns on screen. Nothing without `replay`.
    pub replay_draws_keys: bool,
    /// Whether Bluetooth may be used this session.
    pub bluetooth: bool,
    /// What Import… asks for its file: the system's picker, which only the
    /// activity's Java side can show.
    pub pick_file: Option<FilePicker>,
    /// The radius of the screen's rounded corners in pixels, 0 for square
    /// ones: the window is kept clear of them.
    pub screen_corner_px: f32,
    /// Whether the system's offer of a USB cable just plugged in was
    /// answered since this was last asked: the user gave the cable to the
    /// application, or turned the offer down. The window then connects if
    /// it has no session, which opens the cable or says why it does not
    /// open.
    pub cable_offered: Option<CableOffer>,
    /// Hides the system's status and navigation bars, or shows them again,
    /// which only the activity's Java side can do: the Full screen setting.
    pub full_screen: Option<FullScreen>,
    /// Connects the window to TalkBack and its like, which takes the
    /// activity's view.
    pub screen_reader: Option<ScreenReader>,
    /// Sends the application to the background, for a Back with nothing
    /// left to close.
    pub leave: Option<Leave>,
}

/// See [`AndroidStart::cable_offered`]. Called about once a second, on a
/// thread of its own ([`watch_the_activity`]).
#[cfg(target_os = "android")]
pub type CableOffer = Box<dyn Fn() -> bool + Send + Sync>;

#[cfg(target_os = "android")]
static CABLE_OFFER: std::sync::OnceLock<CableOffer> = std::sync::OnceLock::new();

/// Whether a cable's offer was answered since the last call
/// ([`AndroidStart::cable_offered`]).
#[cfg(target_os = "android")]
pub(crate) fn take_cable_offer() -> bool {
    CABLE_OFFERED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Set by [`watch_the_activity`] when the activity says an offer was
/// answered, for the window to take.
#[cfg(target_os = "android")]
static CABLE_OFFERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Wake the window when the activity has something for it that no event
/// brings: the part of the window the system leaves it changed (the soft
/// keyboard came or went, the system's bars did), or a USB cable's offer
/// was answered. The window draws no frame while nothing changes, so it
/// would not look; this thread looks for it, which costs a lock where a
/// frame costs a pass over the whole window.
///
/// Only while the activity has a window: in the background it looks once a
/// second, to see the window come back.
#[cfg(target_os = "android")]
fn watch_the_activity(ctx: egui::Context) {
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    /// How soon a keyboard's coming or going is seen.
    const LOOK: Duration = Duration::from_millis(150);
    /// How often the Java side is asked about a cable's offer, which is a
    /// call across to it, and how often a hidden activity is looked at.
    const ASK: Duration = Duration::from_secs(1);

    let watch = move || {
        let Some(app) = ANDROID_APP.get() else {
            return;
        };
        let mut seen = app.content_rect();
        let mut since_asked = Duration::ZERO;
        loop {
            if app.native_window().is_none() {
                std::thread::sleep(ASK);
                continue;
            }
            std::thread::sleep(LOOK);
            since_asked += LOOK;
            let now = app.content_rect();
            let mut wake = now != seen;
            seen = now;
            if since_asked >= ASK {
                since_asked = Duration::ZERO;
                if CABLE_OFFER.get().is_some_and(|offered| offered()) {
                    CABLE_OFFERED.store(true, Ordering::Relaxed);
                    wake = true;
                }
            }
            if wake {
                ctx.request_repaint();
            }
        }
    };
    let spawned = std::thread::Builder::new()
        .name("activity-watch".into())
        .spawn(move || {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(watch)).is_err() {
                log::error!(
                    "the activity watcher stopped: the window no longer follows the keyboard"
                );
            }
        });
    if let Err(e) = spawned {
        log::error!("no thread to watch the activity: {e}");
    }
}

/// See [`AndroidStart::full_screen`]. Called on the window's thread.
#[cfg(target_os = "android")]
pub type FullScreen = Box<dyn Fn(bool) + Send + Sync>;

#[cfg(target_os = "android")]
static FULL_SCREEN: std::sync::OnceLock<FullScreen> = std::sync::OnceLock::new();

/// Hide the system's bars, or show them again
/// ([`AndroidStart::full_screen`]); nothing off Android.
pub(crate) fn set_full_screen(on: bool) {
    #[cfg(target_os = "android")]
    if let Some(set) = FULL_SCREEN.get() {
        set(on);
    }
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

/// See [`AndroidStart::leave`]. Called on the window's thread.
#[cfg(target_os = "android")]
pub type Leave = Box<dyn Fn() + Send + Sync>;

#[cfg(target_os = "android")]
static LEAVE: std::sync::OnceLock<Leave> = std::sync::OnceLock::new();

/// Send the application to the background ([`AndroidStart::leave`]);
/// nothing off Android.
pub(crate) fn leave_app() {
    #[cfg(target_os = "android")]
    if let Some(leave) = LEAVE.get() {
        leave();
    }
}

/// The activity's handle, kept for [`content_rect_px`].
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<AndroidApp> = std::sync::OnceLock::new();

/// The part of the window the system leaves to the application, in
/// pixels: what its bars and the soft keyboard do not cover. `None` off
/// Android, where a window is all the application's.
///
/// Read every frame: the event that says it changed stops in winit, and
/// [`watch_the_activity`] asks for a frame when it does.
pub(crate) fn content_rect_px() -> Option<egui::Rect> {
    #[cfg(target_os = "android")]
    {
        let r = ANDROID_APP.get()?.content_rect();
        Some(egui::Rect::from_min_max(
            egui::pos2(r.left as f32, r.top as f32),
            egui::pos2(r.right as f32, r.bottom as f32),
        ))
    }
    #[cfg(not(target_os = "android"))]
    None
}

/// Where exports go on Android, which has no save dialog here: a
/// `dmm-tools` folder in the shared Documents, where a file manager shows
/// them, if the system lets the application write there (Android 11 and
/// later do, for files it makes itself); else the application's own folder
/// on shared storage.
#[cfg(target_os = "android")]
fn android_save_folder(app: &AndroidApp) -> Option<PathBuf> {
    let shared = std::env::var_os("EXTERNAL_STORAGE").map(PathBuf::from);
    let documents = shared.map(|root| root.join("Documents").join("dmm-tools"));
    documents
        .filter(|dir| std::fs::create_dir_all(dir).is_ok())
        .or_else(|| app.external_data_path())
}

/// Run the application in an Android activity. Call it once, from
/// `android_main`, after `dmm_shared::set_config_dir` and the logger: winit
/// builds one event loop per process, so there is no retry on another
/// renderer here.
#[cfg(target_os = "android")]
pub fn run_android(app: AndroidApp, start: AndroidStart) -> eframe::Result<()> {
    if let Some(dir) = android_save_folder(&app) {
        log::info!("exports are saved in {}", dir.display());
        file_dialog::set_save_folder(dir);
    }
    if let Some(picker) = start.pick_file {
        file_dialog::set_file_picker(picker);
    }
    if let Some(offered) = start.cable_offered {
        let _ = CABLE_OFFER.set(offered);
    }
    let _ = ANDROID_APP.set(app.clone());
    let (mut settings, unreadable) = settings::Settings::load();
    let l10n = Arc::new(l10n::startup(&settings.shared.language));
    l10n.log_load_report();
    settings.load_problem = unreadable.map(settings::Unreadable::keep);
    // No folder is remembered here (`App::remember_folder`); a build that
    // did may have left the import cache in the file.
    settings.last_folder = None;
    if settings.named_theme.is_some() {
        read_themes_for_first_frame(&mut settings, None);
    }
    if let Some(set) = start.full_screen {
        let _ = FULL_SCREEN.set(set);
    }
    if let Some(leave) = start.leave {
        let _ = LEAVE.set(leave);
    }
    if settings.full_screen {
        set_full_screen(true);
    }
    // No command line to refuse a bad file at: the log says why, in
    // English as every log line is, and the session starts as it would
    // without one.
    let replay = start.replay.and_then(|path| {
        load_replay(path, start.replay_draws_keys, &crate::l10n::english())
            .inspect_err(|reason| log::error!("debug.dmm.replay: {reason}"))
            .ok()
    });
    // A replay names its meter, as `resolve_device_and_clock` has it.
    let device = match &replay {
        Some(source) => Some(source.replay.listing.id().to_string()),
        None => start.mock.then(|| "mock".to_string()),
    };
    let overrides = CliOverrides {
        device,
        replay,
        no_bluetooth: !start.bluetooth,
        screen_corner_px: start.screen_corner_px,
        ..CliOverrides::none()
    };
    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: FIRST_RENDERER,
        system_font_fallback: false,
        ..Default::default()
    };
    eframe::run_native(
        "dmm-tools",
        options,
        Box::new(move |cc| {
            watch_the_activity(cc.egui_ctx.clone());
            if let Some(screen_reader) = start.screen_reader {
                talkback::install(&cc.egui_ctx, screen_reader);
            }
            Ok(Box::new(app::App::new(cc, settings, overrides, l10n)))
        }),
    )
}

/// Read the themes folder before the first frame, or take the `catalog`
/// already read from it. Only for a session that draws a named theme, which
/// may be one of the folder's files, so that frame is already in the right
/// colours; for any other, opening Settings is the first read.
fn read_themes_for_first_frame(
    settings: &mut settings::Settings,
    catalog: Option<theme::named::ThemeCatalog>,
) {
    let catalog = catalog.unwrap_or_else(theme::named::discover_user);
    theme::named::log_skipped(&catalog, None);
    settings.user_themes = std::sync::Arc::new(catalog);
}

/// Run the desktop application: the whole of the binary's `main`.
pub fn run() -> eframe::Result<()> {
    #[cfg(windows)]
    free_own_console();
    dmm_shared::logging::init();

    // Before the command line, so `--help` and its errors speak the language
    // the window will: the settings file's, else the system's. Loaded here,
    // not in `App::new`, as the window is built from them too. Loading
    // writes nothing: a file that won't load is reported, and kept as
    // `.bad`, once the command line has parsed.
    let (mut settings, unreadable) = settings::Settings::load();
    // The window keeps this one, so what loading it found is logged once.
    let l10n = Arc::new(l10n::startup(&settings.shared.language));
    l10n.log_load_report();
    let overrides = parse_args(&l10n, &settings.shared);

    // After parsing: `--help`, `--version` and a bad flag exit there, so
    // running them leaves no `.bad` copy and, from a build tree, the desktop
    // entry alone.
    settings.load_problem = unreadable.map(settings::Unreadable::keep);
    #[cfg(target_os = "linux")]
    install_desktop_integration();

    // Embedded icon for the window titlebar / taskbar. On Linux/Wayland the icon
    // is looked up from the .desktop file instead — see
    // install_desktop_integration(). Explorer reads the exe's resource icon
    // (build.rs), not this one.
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon-256.png"))
        .expect("failed to load app icon");

    let explicit_renderer = overrides.renderer.is_some();
    let renderer = overrides.renderer.unwrap_or(FIRST_RENDERER);

    let named = match &overrides.theme {
        Some(choice) => matches!(choice, settings::ThemeChoice::Named(_)),
        None => settings.named_theme.is_some(),
    };
    if named {
        read_themes_for_first_frame(&mut settings, overrides.user_themes.clone());
    }
    // eframe clamps the size to the largest monitor. The title bar is
    // hidden here rather than by the first frame's command, which on
    // Windows keeps the outer size and so grows the kept inner size on every
    // launch.
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_app_id("dmm-tools")
        .with_icon(std::sync::Arc::new(icon))
        .with_inner_size(
            settings
                .window_size
                .unwrap_or(settings::DEFAULT_WINDOW_SIZE),
        )
        .with_min_inner_size(settings::MIN_WINDOW_SIZE)
        .with_maximized(settings.window_maximized)
        .with_decorations(!settings.hide_decorations);
    let fallback_settings = settings.clone();
    let fallback_l10n = l10n.clone();

    let options = eframe::NativeOptions {
        viewport: viewport.clone(),
        renderer,
        // The app installs its own, picking shapes by its language rather
        // than the system's (`app/language.rs`).
        system_font_fallback: false,
        ..Default::default()
    };

    let result = eframe::run_native(
        "dmm-tools",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, settings, overrides, l10n)))),
    );

    // If wgpu failed and wasn't explicitly requested, retry with glow
    if result.is_err() && !explicit_renderer {
        log::warn!("wgpu renderer failed, falling back to glow");
        let fallback_options = eframe::NativeOptions {
            viewport,
            renderer: eframe::Renderer::Glow,
            system_font_fallback: false,
            ..Default::default()
        };
        let fallback_overrides = parse_args(&fallback_l10n, &fallback_settings.shared);
        return eframe::run_native(
            "dmm-tools",
            fallback_options,
            Box::new(move |cc| {
                Ok(Box::new(app::App::new(
                    cc,
                    fallback_settings,
                    fallback_overrides,
                    fallback_l10n,
                )))
            }),
        );
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The device and clock for `typed` (`--device`) over `saved` (the
    /// settings file's `device_family`), with `--mock-mode` given or not.
    fn resolve_with(
        typed: Option<&str>,
        saved: &str,
        mock_mode: bool,
        scale: Option<f64>,
        preseed: Option<f64>,
    ) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
        let l = crate::l10n::english();
        let file = dmm_shared::SharedSettings {
            device_family: saved.to_string(),
            ..Default::default()
        };
        let pick = session::resolve_device(typed, Some(&file)).expect("a known device");
        let typed = typed.map(|_| pick.id().to_string());
        resolve_device_and_clock(&l, typed, pick.selection(), None, mock_mode, scale, preseed)
    }

    fn resolve(
        device: Option<&str>,
        scale: Option<f64>,
        preseed: Option<f64>,
    ) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
        resolve_with(device, "", false, scale, preseed)
    }

    /// As [`resolve`], for a session playing back a recording of `device`.
    fn resolve_replay(
        device: &'static str,
        preseed: Option<f64>,
    ) -> Result<(Option<String>, dmm_lib::Clock), Refusal> {
        let l = crate::l10n::english();
        let auto = registry::Selection::Auto;
        resolve_device_and_clock(&l, None, auto, Some(device), false, None, preseed)
    }

    /// The refusal of a mock-only flag, against the flag `id`.
    fn mock_only(id: &'static str, flag: MockOnly) -> Refusal {
        Refusal {
            id,
            reason: crate::l10n::english().help().mock_only(flag).into_owned(),
        }
    }

    #[test]
    fn without_the_clock_flags_the_session_runs_on_wall_time() {
        let (device, clock) = resolve(None, None, None).expect("no flags");
        assert_eq!(device, None, "no flag implies no device");
        assert!(clock.is_real());
    }

    /// Nothing implies the mock: a mock-only flag with nothing named is
    /// refused against that flag, as under Auto-detect.
    #[test]
    fn a_mock_only_flag_alone_is_refused() {
        assert_eq!(
            resolve(None, Some(30.0), None).unwrap_err(),
            mock_only("mock_clock_scale", MockOnly::Clock)
        );
        assert_eq!(
            resolve(None, None, Some(90.0)).unwrap_err(),
            mock_only("mock_clock_preseed", MockOnly::Clock)
        );
        assert_eq!(
            resolve_with(None, "", true, None, None).unwrap_err(),
            mock_only("mock_mode", MockOnly::MockMode)
        );
    }

    /// A saved mock is the session's device as a typed one is, and pins
    /// nothing for the session: the Settings row keeps naming it.
    #[test]
    fn a_saved_mock_takes_the_mock_only_flags() {
        let (device, clock) =
            resolve_with(None, "mock", true, None, Some(90.0)).expect("saved mock");
        assert_eq!(device, None);
        assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
        // Another simulated meter takes the clock flags, not --mock-mode.
        assert!(resolve_with(None, "mock-zt5b", false, Some(5.0), None).is_ok());
        assert_eq!(
            resolve_with(None, "mock-zt5b", true, None, None).unwrap_err(),
            mock_only("mock_mode", MockOnly::MockMode)
        );
        // A saved meter on a cable refuses them, unless --device names the mock.
        assert_eq!(
            resolve_with(None, "ut61eplus", true, None, None).unwrap_err(),
            mock_only("mock_mode", MockOnly::MockMode)
        );
        assert!(resolve_with(Some("mock"), "ut61eplus", true, Some(5.0), None).is_ok());
    }

    #[test]
    fn an_explicit_mock_device_takes_the_clock_flags() {
        let (device, clock) = resolve(Some("mock"), None, Some(90.0)).expect("mock device");
        assert_eq!(device.as_deref(), Some("mock"));
        assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
    }

    /// Virtual time on a USB-paced meter would stamp readings with instants it
    /// never produced, so the flags are refused rather than ignored.
    #[test]
    fn a_hardware_device_refuses_the_clock_flags() {
        assert_eq!(
            resolve(Some("ut61eplus"), None, Some(90.0)).unwrap_err(),
            mock_only("mock_clock_preseed", MockOnly::Clock)
        );
        assert_eq!(
            resolve(Some("ut61eplus"), Some(30.0), None).unwrap_err(),
            mock_only("mock_clock_scale", MockOnly::Clock)
        );
        // Without the flags the same device is of course fine.
        assert!(resolve(Some("ut61eplus"), None, None).is_ok());
    }

    /// `auto` names no meter, but the one it finds is real hardware — so it
    /// takes the refusal, and is not mistaken for an unknown device that
    /// silently leaves the flags alone.
    #[test]
    fn auto_detect_is_hardware_for_the_clock_flags() {
        assert_eq!(
            resolve(Some("auto"), None, Some(90.0)).unwrap_err(),
            mock_only("mock_clock_preseed", MockOnly::Clock)
        );
        let (device, clock) = resolve(Some("auto"), None, None).expect("no clock flags");
        assert_eq!(device.as_deref(), Some("auto"));
        assert!(clock.is_real());
    }

    /// A recording is a hardware meter's frames, but no meter is on the cable
    /// and the file paces its own playback — so the clock flags apply, and a
    /// preseed can put a whole recording on screen at launch.
    #[test]
    fn a_replay_takes_the_clock_flags() {
        let (device, clock) = resolve_replay("ut61eplus", Some(90.0)).expect("replay");
        assert_eq!(device.as_deref(), Some("ut61eplus"));
        assert_eq!(clock.preseed(), std::time::Duration::from_secs(90));
    }

    /// The file says which meter it was recorded from, so that is the meter
    /// the session runs as — clap refuses a `--device` that would disagree.
    #[test]
    fn a_replay_names_its_own_device() {
        let (device, clock) = resolve_replay("ut181a", None).expect("replay");
        assert_eq!(device.as_deref(), Some("ut181a"));
        assert!(clock.is_real());
    }

    /// An import is loaded whole, not paced on the session clock, so the
    /// clock flags have nothing to bend: clap refuses them, as dmm-cli does.
    #[test]
    fn an_import_refuses_the_clock_flags() {
        for extra in [["--mock-clock-scale", "5"], ["--mock-clock-preseed", "5"]] {
            let err = Args::try_parse_from(
                ["dmm-gui", "--import", "readings.csv"]
                    .into_iter()
                    .chain(extra),
            )
            .err()
            .expect("an import is not paced");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{err}"
            );
        }
    }

    /// And the refusal is clap's, so it is spelled out before anything opens.
    #[test]
    fn a_replay_refuses_a_second_answer_to_which_meter() {
        for extra in [["--device", "mock"], ["--mock-mode", "dcv"]] {
            let err = Args::try_parse_from(
                ["dmm-gui", "--replay", "session.replay"]
                    .into_iter()
                    .chain(extra),
            )
            // `.err()`, not `expect_err`: `Args` is not `Debug`.
            .err()
            .expect("the recording already names the meter");
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "{err}"
            );
        }
    }

    #[test]
    fn the_args_are_well_formed() {
        Args::command().debug_assert();
    }

    /// `--completions` prints a script and exits, so a flag given with it
    /// would be silently dropped; clap refuses the pair instead.
    #[test]
    fn completions_take_no_other_flag() {
        let err = Args::try_parse_from(["dmm-gui", "--completions", "zsh", "--device", "mock"])
            .err()
            .expect("--completions stands alone");
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::ArgumentConflict,
            "{err}"
        );
    }

    /// The values are keyed on the flags' ids; a renamed field would drop
    /// them from the script without an error.
    #[test]
    fn completions_offer_devices_and_mock_modes() {
        let mut script = Vec::new();
        clap_complete::generate(
            clap_complete::Shell::Bash,
            &mut completion_command(),
            "dmm-gui",
            &mut script,
        );
        let script = String::from_utf8(script).unwrap();
        assert!(script.contains("auto ut61eplus"), "no device ids");
        assert!(script.contains("dcv acv"), "no mock modes");
    }

    /// `max` converts a replay in `dmm-cli read`; the GUI says so rather
    /// than calling it a bad number.
    #[test]
    fn the_max_clock_scale_is_refused_by_name() {
        let err = Args::try_parse_from(["dmm-gui", "--mock-clock-scale", "max"])
            .err()
            .expect("the GUI takes a factor");
        assert!(err.to_string().contains("dmm-cli read"), "{err}");
        assert!(Args::try_parse_from(["dmm-gui", "--mock-clock-scale", "20"]).is_ok());
    }

    /// The message clap prints has to say which flag was wrong; the reason
    /// comes from the shared validator.
    #[test]
    fn a_bad_value_is_reported_against_its_flag() {
        let err = resolve(None, Some(0.0), None).unwrap_err();
        assert_eq!(err.id, "mock_clock_scale");
        assert!(err.reason.contains("got '0'"), "{err:?}");
        let err = resolve(None, Some(2.0), Some(-1.0)).unwrap_err();
        assert_eq!(err.id, "mock_clock_preseed");
        assert!(err.reason.contains("got '-1'"), "{err:?}");
    }

    const GUI_HELP_PATH: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../i18n/en-US/gui-help.ftl");

    const GUI_HELP_HEADER: &str = "\
dmm-gui's --help: what the program and each option do.

Generated from the doc comments in crates/dmm-gui/src/lib.rs by
`UPDATE_L10N=1 cargo test -p dmm-gui gui_help_ftl`: edit those, not this
file. The run names each ID whose English changed. When the meaning changed
too, delete that message from every language's gui-help.ftl, so it shows in
English until it is translated again.

IDs follow the options: dmm-gui--replay.help is what --replay does. clap
wraps each paragraph to the terminal's width: keep a paragraph on one line.
Option names (--device), values (auto, mock) and command lines ('dmm-cli
list') stay as they are. The help built as the program runs is in
gui/command-line.ftl, and clap's own words around these texts (Usage:,
Options:, [possible values: …]) are in shared.ftl.";

    /// `gui-help.ftl` holds the doc comments as they are now.
    #[test]
    fn gui_help_ftl_follows_the_doc_comments() {
        use std::io::Write;
        let path = std::path::Path::new(GUI_HELP_PATH);
        let current = std::fs::read_to_string(path).unwrap_or_default();
        let rendered = clap_help::render(&Args::command(), GUI_HELP_HEADER);
        if rendered == current {
            return;
        }
        let changes = clap_help::changes(&current, &rendered);
        let summary = format!(
            "English changed: {:?}\nadded: {:?}\nremoved: {:?}",
            changes.changed, changes.added, changes.removed
        );
        if std::env::var_os("UPDATE_L10N").is_some() {
            dmm_shared::write_atomic(path, rendered.as_bytes()).expect("write gui-help.ftl");
            // Past the test harness's capture, so a passing run shows it.
            let _ = writeln!(
                std::io::stderr(),
                "i18n/en-US/gui-help.ftl regenerated.\n{summary}"
            );
        } else {
            panic!(
                "i18n/en-US/gui-help.ftl is out of date; run \
                 `UPDATE_L10N=1 cargo test -p dmm-gui gui_help_ftl` and commit it.\n{summary}"
            );
        }
    }

    /// No option's values say what they do, so none needs a parser of its
    /// own to carry their translated help.
    #[test]
    fn no_value_is_described() {
        let unmapped = clap_help::unmapped_values(Args::command(), &no_described_values);
        assert!(unmapped.is_empty(), "{unmapped:?}");
    }

    /// `-h` or `--help`, as `cmd` prints it.
    fn page(cmd: clap::Command, flag: &str) -> String {
        match cmd.try_get_matches_from(["dmm-gui", flag]) {
            Ok(_) => panic!("{flag} printed no help"),
            Err(e) => e.render().to_string(),
        }
    }

    /// Walked in English, the help reads as the doc comments and the run
    /// time's help alone write it, byte for byte.
    #[test]
    fn the_english_walk_leaves_the_help_as_it_was() {
        let l = crate::l10n::english();
        for flag in ["-h", "--help"] {
            assert_eq!(
                page(command(&l), flag),
                page(with_run_time_help(Args::command(), &l), flag),
                "{flag}"
            );
        }
    }

    /// Laid out by the shared help layout in English, the help reads
    /// exactly as clap's own.
    #[test]
    fn english_layout_is_claps() {
        let l = crate::l10n::english();
        let differences = help_layout::english_layout_differences(command(&l), &l);
        assert!(differences.is_empty(), "{}", differences.join("\n\n"));
    }

    /// Under the pseudo-locale, which marks every translated word, no
    /// heading or note of clap's is left in English.
    #[test]
    fn no_english_layout_is_left() {
        use dmm_shared::l10n::{EN_US, Options};
        let options = Options {
            pseudo: true,
            ..Options::default()
        };
        let l = Localizer::new(&EN_US, &crate::l10n::resources(), &options);
        let left = help_layout::english_left(command(&l), &l);
        assert!(left.is_empty(), "{}", left.join("\n\n"));
    }

    /// What clap prints for `args`, and what the shared renderer makes of
    /// the same error in English.
    fn both(args: &[&str]) -> (String, String) {
        let l = crate::l10n::english();
        let e = command(&l)
            .try_get_matches_from(args)
            .expect_err("an error");
        let ours = arg_errors::render(&e, &l, &[]).to_string();
        (e.render().to_string(), ours)
    }

    /// Mistakes users make on dmm-gui read as clap words them.
    #[test]
    fn errors_match_clap() {
        for args in [
            &["dmm-gui", "--renderer", "vulkan"][..],
            &["dmm-gui", "--rendrer", "glow"],
            &["dmm-gui", "--renderer"],
            &["dmm-gui", "--mock-mode", "volts"],
            &["dmm-gui", "--replay", "a.replay", "--device", "mock"],
            &["dmm-gui", "--completions", "fish", "--no-bluetooth"],
            &["dmm-gui", "--mock-clock-scale", "max"],
            &["dmm-gui", "--update-notice", "nonsense"],
            &["dmm-gui", "extra"],
        ] {
            let (clap, ours) = both(args);
            assert_eq!(ours, clap, "{args:?}");
        }
    }

    /// A value refused after parsing reads as one clap's own parser
    /// refuses, and in English as clap words it.
    #[test]
    fn a_value_refused_after_parsing_reads_as_claps() {
        let l = crate::l10n::english();
        let mut cmd = command(&l);
        cmd.build();
        for (e, first) in [
            (
                arg_errors::refused(&cmd, "device", "ut62", "why".to_string()),
                "error: invalid value 'ut62' for '--device <DEVICE>': why",
            ),
            (
                not_one_of(&cmd, "theme", "sepia", theme_values(&[])),
                "error: invalid value 'sepia' for '--theme <THEME>'",
            ),
        ] {
            let ours = arg_errors::render(&e, &l, &[]).to_string();
            assert_eq!(ours, e.render().to_string());
            assert!(ours.starts_with(first), "{ours}");
        }
    }

    /// A replay file holding [`ReplaySource::fixture`]'s recording, with
    /// `recorded` as its `# recorded:` line.
    fn replay_file(dir: &std::path::Path, recorded: &str) -> PathBuf {
        let path = dir.join("bench.replay");
        let text = format!(
            "# dmm-replay 1\n# device: ut61eplus\n# recorded: {recorded}\n\
             0 02 30 20 31 2E 36 31 30 39 03 02 30 30 30\n"
        );
        std::fs::write(&path, text).unwrap();
        path
    }

    /// `args` after `dmm-gui`, parsed in English against a settings file
    /// that names no meter.
    fn parse(args: &[&str]) -> Result<Parsed, clap::Error> {
        let l = crate::l10n::english();
        let saved = dmm_shared::SharedSettings::default();
        parse_from(
            &l,
            &saved,
            std::iter::once("dmm-gui").chain(args.iter().copied()),
        )
    }

    fn session(args: &[&str]) -> CliOverrides {
        match parse(args) {
            Ok(Parsed::Run(overrides)) => *overrides,
            Ok(Parsed::Completions(shell)) => panic!("{args:?}: completions for {shell}"),
            Err(e) => panic!("{args:?}: {}", e.render()),
        }
    }

    fn refusal(args: &[&str]) -> String {
        match parse(args) {
            Err(e) => e.render().to_string(),
            Ok(_) => panic!("{args:?} was taken"),
        }
    }

    /// The flags a session takes, each as it overrides the settings.
    #[test]
    fn the_command_line_sets_the_sessions_overrides() {
        let none = session(&[]);
        assert_eq!(none.device, None);
        assert_eq!(none.theme, None);

        let typed = session(&["--device", "ut61eplus", "--theme", "light"]);
        assert_eq!(typed.device.as_deref(), Some("ut61eplus"));
        assert_eq!(
            typed.theme,
            Some(settings::ThemeChoice::Mode(settings::ThemeMode::Light))
        );
        assert!(typed.user_themes.is_none(), "a mode reads no folder");

        let builtin = &theme::named::builtin()[0];
        let named = session(&["--theme", &theme::named::flag_name(&builtin.name)]);
        assert_eq!(
            named.theme,
            Some(settings::ThemeChoice::Named(builtin.name.clone()))
        );
        assert!(named.user_themes.is_some(), "a theme reads the folder");

        let notice = session(&["--update-notice", "v0.8.0"]);
        assert_eq!(
            notice.update_notice,
            app::update_check::Tag::parse("v0.8.0")
        );

        let dir = tempfile::tempdir().unwrap();
        let path = replay_file(dir.path(), "2026-09-02T10:00:00Z");
        let path = path.to_str().unwrap();
        let replay = session(&["--replay", path, "--replay-capture-ask"]);
        assert_eq!(
            replay.device.as_deref(),
            Some("ut61eplus"),
            "the file's meter"
        );
        let source = replay.replay.expect("the replay");
        assert!(source.asks_capture);
        assert!(!source.draws_keys);
        assert!(!session(&["--replay", path]).replay.unwrap().asks_capture);

        assert!(matches!(
            parse(&["--completions", "bash"]),
            Ok(Parsed::Completions(clap_complete::Shell::Bash))
        ));
    }

    /// A value refused after parsing names its flag and the value typed.
    #[test]
    fn the_command_line_refuses_what_no_session_takes() {
        let device = refusal(&["--device", "ut62"]);
        assert!(
            device.starts_with("error: invalid value 'ut62' for '--device <DEVICE>'"),
            "{device}"
        );
        let theme = refusal(&["--theme", "sepia"]);
        assert!(
            theme.starts_with("error: invalid value 'sepia' for '--theme <THEME>'"),
            "{theme}"
        );
        let builtin = theme::named::flag_name(&theme::named::builtin()[0].name);
        assert!(theme.contains(&builtin), "the themes listed: {theme}");
        let scale = refusal(&["--device", "ut61eplus", "--mock-clock-scale", "5"]);
        assert!(
            scale.starts_with("error: invalid value '5' for '--mock-clock-scale <FACTOR>'"),
            "{scale}"
        );
        let notice = refusal(&["--update-notice", "nonsense"]);
        assert!(notice.contains("'nonsense'"), "{notice}");

        let dir = tempfile::tempdir().unwrap();
        let path = replay_file(dir.path(), "yesterday");
        let path = path.to_str().unwrap();
        let replay = refusal(&["--replay", path]);
        assert!(
            replay.starts_with(&format!("error: invalid value '{path}' for '--replay")),
            "{replay}"
        );
    }

    /// A replay starts at the wall time its header gives; a header that
    /// gives none is refused.
    #[test]
    fn a_replay_starts_at_its_recorded_time() {
        let l = crate::l10n::english();
        let dir = tempfile::tempdir().unwrap();
        let path = replay_file(dir.path(), "2026-10-14T08:30:05Z");
        let source = load_replay(path.clone(), true, &l).unwrap();
        assert_eq!(
            source.recorded,
            dmm_shared::replay::recorded_at(&source.replay).unwrap()
        );
        assert_eq!(
            source.recorded,
            SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_791_966_605)
        );
        assert_eq!(source.path, path);
        assert!(source.draws_keys);

        let bad = replay_file(dir.path(), "yesterday");
        assert!(load_replay(bad, false, &l).is_err());
        assert!(load_replay(dir.path().join("none.replay"), false, &l).is_err());
    }

    /// The desktop files are written only when they differ, and a data
    /// folder that can't take them stops nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_files_are_written_only_when_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("icons/hicolor/dmm-tools.svg");
        assert!(write_if_changed(&path, b"one"), "first write");
        assert_eq!(std::fs::read(&path).unwrap(), b"one");
        assert!(!write_if_changed(&path, b"one"), "unchanged");
        assert!(write_if_changed(&path, b"two"), "changed");
        assert_eq!(std::fs::read(&path).unwrap(), b"two");

        let blocked = dir.path().join("a-file");
        std::fs::write(&blocked, b"").unwrap();
        assert!(!write_if_changed(&blocked.join("entry.desktop"), b"x"));
    }
}
