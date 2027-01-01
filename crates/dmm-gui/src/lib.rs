//! dmm-gui as a library: the desktop binary is `main.rs` calling [`run`], and
//! the Android build's shared library calls `run_android`.

mod a11y;
mod android;
mod app;
mod changelog;
mod cli;
#[cfg(target_os = "linux")]
mod desktop_entry;
mod display;
mod divider;
mod file_dialog;
mod graph;
mod l10n;
mod layout;
mod listbox;
mod markers;
mod recording;
mod settings;
mod specs;
mod text_marks;
mod theme;

#[cfg(target_os = "android")]
pub(crate) use android::take_cable_offer;
#[cfg(target_os = "android")]
pub use android::{
    AndroidApp, AndroidStart, CableOffer, FloatingWindow, FullScreen, Leave, run_android,
};
pub(crate) use android::{
    can_float, content_rect_px, floating_refused, is_floating, keep_on_top, leave_app,
    open_floating_settings, set_full_screen,
};
pub(crate) use cli::{CliOverrides, ReplaySource};
#[cfg(target_os = "android")]
pub use file_dialog::FilePicker;
use std::sync::Arc;

/// Placeholder string for missing/unavailable data values in the UI.
pub(crate) const NO_DATA: &str = "---";

fn version_string() -> &'static str {
    dmm_shared::help::version_string(env!("CARGO_PKG_VERSION"), env!("GIT_HASH"))
}

/// Version string for the app (shown in top bar, right side).
pub(crate) fn version_label() -> String {
    dmm_shared::help::version_label(env!("CARGO_PKG_VERSION"), env!("GIT_HASH"))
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
    let overrides = cli::parse_args(&l10n, &settings.shared);

    // After parsing: `--help`, `--version` and a bad flag exit there, so
    // running them leaves no `.bad` copy and, from a build tree, the desktop
    // entry alone.
    settings.load_problem = unreadable.map(settings::Unreadable::keep);
    #[cfg(target_os = "linux")]
    desktop_entry::install_desktop_integration();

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
        let fallback_overrides = cli::parse_args(&fallback_l10n, &fallback_settings.shared);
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
