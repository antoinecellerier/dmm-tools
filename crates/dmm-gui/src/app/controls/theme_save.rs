//! Save as theme: the colours on screen written to a theme file through the
//! save dialog, which opens in the user's themes folder.
//!
//! Offered only while the user has changed a colour: an unchanged palette is
//! already a preset or a theme. A file saved into the themes folder is a
//! theme at once — the Theme row offers it and switches to it, and one under
//! a built-in's name takes the built-in's place. Saved anywhere else it is a
//! file to share. The dialog asks before replacing the file it names, as it
//! does for Export…; a name typed without `.json` gets it added, and is not
//! saved over a file of that name the dialog never asked about.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dmm_shared::tr;
use eframe::egui::{self, Ui};

use crate::app::App;
use crate::app::task::Task;
use crate::app::toast::Toast;
use crate::settings::{PaletteOverrides, ThemeChoice, ThemeMode};
use crate::theme::named::{self, NamedTheme};

/// The save dialog, while it is open.
#[derive(Default)]
pub(in crate::app) struct ThemeSave {
    /// The path picked, `None` when cancelled.
    dialog: Option<Task<Option<PathBuf>>>,
}

impl App {
    /// Whether the colours on screen differ from the preset's or the
    /// theme's own.
    pub(super) fn has_color_changes(&self, dark: bool) -> bool {
        self.settings
            .color_tweaks(dark)
            .is_some_and(|t| *t != PaletteOverrides::default())
    }

    /// The Save as theme button, under the colour swatches.
    pub(super) fn show_theme_save_row(&mut self, ui: &mut Ui) {
        if ui
            .button(tr!(self.l10n, "colors-save"))
            .on_hover_text(tr!(self.l10n, "colors-save.hover"))
            .clicked()
        {
            self.choose_theme_file(ui.ctx());
        }
    }

    /// Open the save dialog on a thread of its own, in the themes folder,
    /// named after the theme in use.
    fn choose_theme_file(&mut self, ctx: &egui::Context) {
        if self.theme_save.dialog.is_some() {
            return;
        }
        let dir = named::user_dir();
        if let Some(dir) = &dir {
            // So the dialog can open there on a first save.
            let _ = std::fs::create_dir_all(dir);
        }
        let active = self.settings.active_theme();
        let own_file = active.and_then(|theme| theme.file.clone());
        #[cfg(target_os = "android")]
        let replaces_own = own_file.is_some();
        let file_name = own_file.unwrap_or_else(|| match active {
            Some(theme) => format!("{}.json", named::file_stem(&theme.name)),
            None => "my-theme.json".to_string(),
        });
        // Android's stand-in for the dialog saves under the name offered
        // without asking. Over the file of the user's theme in use, that is
        // saving it; any other name must be a free one, or the save would
        // put a file in a built-in's place, or over a theme not on screen.
        #[cfg(target_os = "android")]
        let file_name = match &dir {
            Some(dir) if !replaces_own => crate::file_dialog::unused(dir.join(&file_name))
                .file_name()
                .map_or(file_name, |f| f.to_string_lossy().into_owned()),
            _ => file_name,
        };
        let file_type = tr!(self.l10n, "colors-save-file-type").into_owned();
        self.theme_save.dialog = Some(Task::spawn("theme-save-dialog", ctx, move || {
            let mut dialog = crate::file_dialog::FileDialog::new()
                .set_file_name(file_name)
                .add_filter(file_type, &["json"]);
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
            dialog.save_file()
        }));
    }

    /// Take in the save dialog's answer, and save.
    pub(in crate::app) fn poll_theme_save(&mut self) {
        let Some(answer) = self.theme_save.dialog.as_ref().and_then(Task::poll) else {
            return;
        };
        // The colours on screen when the answer comes: the theme may have
        // changed while the dialog was open.
        let dark = self.applied.theme != Some(ThemeMode::Light);
        self.theme_save.dialog = None;
        match answer {
            Ok(Some(path)) => {
                let folder = named::user_dir();
                self.save_theme(path, dark, folder.as_deref());
            }
            Ok(None) => {}
            Err(why) => {
                log::error!("the theme's save dialog failed: {why}");
                let message = tr!(self.l10n, "colors-save-dialog-failed");
                self.toasts.push(Toast::error(message));
            }
        }
    }

    /// Write the theme to `path`; into the themes `folder`, switch to it.
    fn save_theme(&mut self, mut path: PathBuf, dark: bool, folder: Option<&Path>) {
        // Only `*.json` is read back from the folder: a file named otherwise
        // would be a theme until the next read.
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".json");
            path.set_file_name(name);
            // The dialog asked about replacing the name as typed, not this.
            if path.exists() {
                let path = path.display().to_string();
                let message = tr!(self.l10n, "colors-save-exists", path = path);
                self.toasts.push(Toast::error(message));
                return;
            }
        }
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let in_folder = folder.is_some_and(|dir| same_dir(&path, dir));
        // Saving a theme back over its own file keeps its name; any other
        // file names the theme.
        let name = self
            .settings
            .active_theme()
            .filter(|t| in_folder && t.file.as_deref() == Some(&file))
            .map(|t| t.name.clone())
            .unwrap_or_else(|| named::name_from_file(&file));
        if in_folder
            && let Some(other) = self
                .settings
                .user_themes
                .themes
                .iter()
                .find(|t| named::same_name(&t.name, &name) && t.file.as_deref() != Some(&file))
        {
            let message = tr!(
                self.l10n,
                "colors-save-name-taken",
                name = &name,
                file = other.file.as_deref().unwrap_or_default(),
            );
            self.toasts.push(Toast::error(message));
            return;
        }
        let tc = self.settings.theme_colors(dark);
        let text = match named::to_json(&name, &tc) {
            Ok(text) => text,
            Err(why) => {
                let reason = why.text(&self.l10n);
                let message = tr!(self.l10n, "colors-save-invalid", reason = reason);
                self.toasts.push(Toast::error(message));
                return;
            }
        };
        if let Err(e) = dmm_shared::write_atomic(&path, text.as_bytes()) {
            let message = tr!(
                self.l10n,
                "colors-save-failed",
                path = path.display().to_string(),
                error = e.to_string(),
            );
            self.toasts.push(Toast::error(message));
            return;
        }
        if !in_folder {
            let message = tr!(self.l10n, "colors-saved-elsewhere", file = &file);
            self.toasts.push(Toast::info(message));
            return;
        }

        // The catalog takes the file at once, so the switch below lands on
        // it; the next read of the folder finds the same, and one already
        // under way, which might not, is dropped.
        self.theme_scan.folder_written();
        let mut catalog = (*self.settings.user_themes).clone();
        catalog.themes.retain(|t| t.file.as_deref() != Some(&file));
        catalog.skipped.retain(|(f, _)| *f != file);
        catalog.themes.push(NamedTheme {
            name: name.clone(),
            dark,
            preset: tc.preset(),
            colors: tc.overrides().clone(),
            file: Some(file.clone()),
        });
        catalog.themes.sort_by(|a, b| a.file.cmp(&b.file));
        self.settings.user_themes = Arc::new(catalog);

        // Tweaks to a theme of this name are in the file now.
        self.settings
            .color_overrides
            .set_for_theme(&name, PaletteOverrides::default());
        // After the push, so the theme is found and brings its mode.
        self.settings.pick_theme(ThemeChoice::Named(name.clone()));
        self.applied.ui_colors = None;
        self.toasts
            .push(Toast::info(tr!(self.l10n, "colors-saved", name = &name)));
    }
}

/// Whether `path` is a file directly in `dir`, through any links either
/// takes.
fn same_dir(path: &Path, dir: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    path.parent()
        .is_some_and(|parent| canon(parent) == canon(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{HexColor, Settings, ThemeMode};
    use eframe::egui::Color32;

    /// Light mode with its accent changed.
    fn customized_app() -> App {
        let mut settings = Settings {
            theme: ThemeMode::Light,
            auto_connect: false,
            ..Settings::default()
        };
        settings.color_overrides.light.accent = Some(HexColor(Color32::from_rgb(0x7A, 0x00, 0x62)));
        App::from_settings(settings, dmm_lib::Clock::real())
    }

    #[test]
    fn a_save_into_the_folder_becomes_the_theme_in_use() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.settings.theme = ThemeMode::Dark;
        app.save_theme(folder.path().join("plum-light"), false, Some(folder.path()));

        let text = std::fs::read_to_string(folder.path().join("plum-light.json")).unwrap();
        assert!(text.contains("\"name\": \"Plum Light\""), "{text}");
        let theme = app
            .settings
            .active_theme()
            .expect("switched to the saved theme");
        assert_eq!(theme.name, "Plum Light");
        assert!(!theme.dark);
        // Its own mode is the fallback should its file go, as when it is
        // picked on the Theme row.
        assert_eq!(app.settings.theme, ThemeMode::Light);
        assert_eq!(
            app.settings.theme_colors(false).accent(),
            Color32::from_rgb(0x7A, 0x00, 0x62)
        );
        assert!(app.toasts.latest().is_some_and(|t| !t.is_error()));
    }

    #[test]
    fn a_save_elsewhere_only_writes_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.save_theme(
            elsewhere.path().join("share.json"),
            false,
            Some(folder.path()),
        );

        assert!(elsewhere.path().join("share.json").is_file());
        assert_eq!(app.settings.active_theme(), None);
        let toast = app.toasts.latest().unwrap();
        assert!(
            toast.message.contains("Copy it into your themes folder"),
            "{}",
            toast.message
        );
    }

    /// Two files may not carry one theme name: the folder would skip one.
    #[test]
    fn a_save_under_another_files_theme_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.save_theme(folder.path().join("plum.json"), false, Some(folder.path()));
        let saved = std::fs::read(folder.path().join("plum.json")).unwrap();
        app.settings.named_theme = None;
        app.settings.color_overrides.light.accent = Some(HexColor(Color32::from_rgb(1, 2, 3)));
        app.save_theme(folder.path().join("PLUM.json"), false, Some(folder.path()));
        assert!(app.toasts.latest().is_some_and(|t| t.is_error()));
        // Listed rather than probed: on a case-insensitive file system
        // (Windows, macOS) `PLUM.json` names `plum.json`.
        let files: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(files, ["plum.json"]);
        assert_eq!(
            std::fs::read(folder.path().join("plum.json")).unwrap(),
            saved
        );
    }

    /// Saving a tweaked theme back over its own file keeps its name and
    /// puts the tweaks in the file.
    #[test]
    fn a_save_over_its_own_file_folds_the_tweaks_in() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.save_theme(folder.path().join("plum.json"), false, Some(folder.path()));
        app.settings.color_overrides.named.insert(
            "Plum".into(),
            PaletteOverrides {
                text: Some(HexColor(Color32::from_rgb(0x20, 0x10, 0x40))),
                ..Default::default()
            },
        );
        app.save_theme(folder.path().join("plum.json"), false, Some(folder.path()));
        assert!(app.settings.color_overrides.named.is_empty());
        assert_eq!(app.settings.active_theme().unwrap().name, "Plum");
        assert_eq!(
            app.settings.theme_colors(false).text(),
            Color32::from_rgb(0x20, 0x10, 0x40)
        );
    }

    /// The dialog's answer is saved in the mode on screen when it comes;
    /// a cancel saves nothing and says nothing, and a dialog that failed
    /// says so.
    #[test]
    fn the_dialogs_answer_is_saved_in_the_mode_on_screen() {
        let elsewhere = tempfile::tempdir().unwrap();
        let path = elsewhere.path().join("share.json");
        let mut app = customized_app();
        app.applied.theme = Some(ThemeMode::Light);
        let answer = |app: &mut App, answer| {
            let (tx, dialog) = Task::by_hand();
            app.theme_save.dialog = Some(dialog);
            tx.send(answer).unwrap();
            app.poll_theme_save();
            assert!(app.theme_save.dialog.is_none());
        };

        answer(&mut app, Ok(None));
        assert!(app.toasts.latest().is_none(), "cancelled");

        answer(&mut app, Ok(Some(path.clone())));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"mode\": \"light\""), "{text}");
        assert!(text.contains("#7A0062"), "the light accent: {text}");
        assert!(app.toasts.latest().is_some_and(|t| !t.is_error()));

        answer(&mut app, Err("no portal".to_string()));
        let toast = app.toasts.latest().unwrap();
        assert!(toast.is_error());
        assert!(
            toast.message.contains("save dialog failed"),
            "{}",
            toast.message
        );
    }

    /// A file that can't be written is reported, and the theme in use
    /// stays: nothing was saved to switch to.
    #[test]
    fn a_save_that_cannot_be_written_switches_nothing() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("plum.json")).unwrap();
        let mut app = customized_app();
        app.save_theme(folder.path().join("plum.json"), false, Some(folder.path()));
        let toast = app.toasts.latest().unwrap();
        assert!(toast.is_error());
        assert!(
            toast.message.starts_with("Could not save"),
            "{}",
            toast.message
        );
        assert_eq!(app.settings.active_theme(), None);
        assert!(app.settings.user_themes.themes.is_empty());
        assert!(folder.path().join("plum.json").is_dir());
    }

    /// A file named after a mode would name the theme after it, which the
    /// Theme row's own chips go by: refused, and nothing written.
    #[test]
    fn a_save_named_after_a_mode_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.save_theme(folder.path().join("dark.json"), false, Some(folder.path()));
        let toast = app.toasts.latest().unwrap();
        assert!(toast.is_error());
        assert!(toast.message.starts_with("Not saved:"), "{}", toast.message);
        assert!(!folder.path().join("dark.json").exists());
        assert_eq!(app.settings.active_theme(), None);
    }

    /// A name typed without `.json` is saved with it — but not over a file
    /// of that name, which the dialog never asked to replace.
    #[test]
    fn a_name_without_json_never_replaces_a_file_unasked() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = customized_app();
        app.save_theme(folder.path().join("plum"), false, Some(folder.path()));
        let saved = std::fs::read(folder.path().join("plum.json")).unwrap();

        app.settings.color_overrides.light.accent = Some(HexColor(Color32::from_rgb(1, 2, 3)));
        app.save_theme(folder.path().join("plum"), false, Some(folder.path()));
        assert_eq!(
            std::fs::read(folder.path().join("plum.json")).unwrap(),
            saved
        );
        assert!(app.toasts.latest().is_some_and(|t| t.is_error()));
    }
}
