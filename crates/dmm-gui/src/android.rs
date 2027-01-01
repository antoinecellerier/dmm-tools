//! The Android build's entry, `run_android`, beside the desktop's
//! [`crate::run`], and what passes between the window and the activity's Java
//! side. What the window calls on every system has a stand-in for other systems.

#[cfg(target_os = "android")]
use crate::{
    CliOverrides, FIRST_RENDERER, app,
    cli::load_replay,
    file_dialog::{self, FilePicker},
    l10n, read_themes_for_first_frame, settings,
};
#[cfg(target_os = "android")]
use std::{path::PathBuf, sync::Arc};

/// The handle `android_main` receives and [`run_android`] takes.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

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
    /// Leaves the application, as Home does, for a Back with nothing
    /// left to close.
    pub leave: Option<Leave>,
    /// The window floating over other applications, on a system that has
    /// that: the Keep the reading on top setting.
    pub floating: Option<FloatingWindow>,
}

/// The window floating over other applications, which the activity's Java
/// side does as picture-in-picture.
#[cfg(target_os = "android")]
pub struct FloatingWindow {
    /// Have the window float when the user leaves it, in a shape given as
    /// width to height, or not. Called on the window's thread.
    pub keep_on_top: Box<dyn Fn(Option<[i32; 2]>) + Send + Sync>,
    /// Whether it floats now. Called on the window's thread, every frame
    /// while the setting is on.
    pub is_floating: Box<dyn Fn() -> bool + Send + Sync>,
    /// Whether the user lets it float, which the system's settings can
    /// refuse. Called on the window's thread, as is `open_settings`.
    pub is_allowed: Box<dyn Fn() -> bool + Send + Sync>,
    /// Open the page of the system's settings that says so.
    pub open_settings: Box<dyn Fn() + Send + Sync>,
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
    if let Some(window) = start.floating {
        let _ = FLOATING.set(window);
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
            Ok(Box::new(app::App::new(cc, settings, overrides, l10n)))
        }),
    )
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

#[cfg(target_os = "android")]
static FLOATING: std::sync::OnceLock<FloatingWindow> = std::sync::OnceLock::new();

/// Whether the system can float the window ([`AndroidStart::floating`]);
/// never off Android.
pub(crate) fn can_float() -> bool {
    #[cfg(target_os = "android")]
    return FLOATING.get().is_some();
    #[cfg(not(target_os = "android"))]
    false
}

/// Have the window float when the user leaves it, in the shape width to
/// height, or not; nothing where it can't.
pub(crate) fn keep_on_top(shape: Option<[i32; 2]>) {
    #[cfg(target_os = "android")]
    if let Some(window) = FLOATING.get() {
        (window.keep_on_top)(shape);
    }
    #[cfg(not(target_os = "android"))]
    let _ = shape;
}

/// Whether the window floats over other applications now.
pub(crate) fn is_floating() -> bool {
    #[cfg(target_os = "android")]
    return FLOATING.get().is_some_and(|window| (window.is_floating)());
    #[cfg(not(target_os = "android"))]
    false
}

/// Whether the system's settings refuse to float the window; never where it
/// can't float.
pub(crate) fn floating_refused() -> bool {
    #[cfg(target_os = "android")]
    return FLOATING.get().is_some_and(|window| !(window.is_allowed)());
    #[cfg(not(target_os = "android"))]
    false
}

/// Open the system's settings where the user lets the window float.
pub(crate) fn open_floating_settings() {
    #[cfg(target_os = "android")]
    if let Some(window) = FLOATING.get() {
        (window.open_settings)();
    }
}

/// See [`AndroidStart::leave`]. Called on the window's thread.
#[cfg(target_os = "android")]
pub type Leave = Box<dyn Fn() + Send + Sync>;

#[cfg(target_os = "android")]
static LEAVE: std::sync::OnceLock<Leave> = std::sync::OnceLock::new();

/// Leave the application, as Home does ([`AndroidStart::leave`]);
/// nothing off Android.
pub(crate) fn leave_app() {
    #[cfg(target_os = "android")]
    if let Some(leave) = LEAVE.get() {
        leave();
    }
}
