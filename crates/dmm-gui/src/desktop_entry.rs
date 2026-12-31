//! The Linux desktop entry and icons dmm-gui installs for itself. The entry is
//! the shipped `assets/dmm-tools.desktop`, with its `Exec` pointed at the
//! running binary and its `Comment` in every language the app speaks.

use dmm_shared::l10n::{EN_US, Language, Localizer, Options, Resource};
use std::borrow::Cow;

/// The entry as it ships: the en-US text, and the source of every key.
const SHIPPED: &str = include_str!("../../../assets/dmm-tools.desktop");

/// Install icon and .desktop file so Wayland compositors (GNOME, etc.) can show
/// the app icon in alt-tab and the task bar. Runs once per launch; overwrites
/// stale files from older versions.
///
/// The .desktop `Exec` line is set to the current binary path so the entry is
/// valid whether the app is run via `cargo run` or from an installed location.
/// GNOME's `g_app_info_get_all()` silently drops entries whose `Exec` binary
/// doesn't exist, which would make the icon invisible.
pub(super) fn install_desktop_integration() {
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
                let desktop = contents(exe);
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
fn write_if_changed(path: &std::path::Path, content: &[u8]) -> bool {
    if std::fs::read(path).is_ok_and(|existing| existing == content) {
        return false;
    }
    dmm_shared::write_atomic(path, content).is_ok()
}

/// The entry for the binary at `exe`.
///
/// Each language other than en-US whose own `desktop-comment` differs from
/// the English adds a `Comment[<locale>]` line. Only the translations built
/// into the binary count: a draft under the override folder stays out of
/// the user's application list.
fn contents(exe: &str) -> String {
    let resources = crate::l10n::desktop_resources();
    let comments = comments(dmm_shared::l10n::languages(), &resources);
    render(SHIPPED, exe, &comments)
}

/// `(xdg locale, comment)` for each of `languages` with its own comment.
fn comments(languages: &'static [Language], resources: &[Resource]) -> Vec<(String, String)> {
    let english = Localizer::en_us(resources);
    let english = dmm_shared::tr!(english, "desktop-comment");
    languages
        .iter()
        .filter(|l| l.id != EN_US.id)
        .filter_map(|l| {
            let localizer = Localizer::new(l, resources, &Options::default());
            let text = dmm_shared::tr!(localizer, "desktop-comment");
            (text != english).then(|| (l.id.replace('-', "_"), text.into_owned()))
        })
        .collect()
}

/// `template` with its `Exec` value replaced by `exe` and the `comments`
/// after its `Comment` line.
fn render(template: &str, exe: &str, comments: &[(String, String)]) -> String {
    let mut out = String::with_capacity(template.len() + exe.len());
    for line in template.lines() {
        if line.starts_with("Exec=") {
            out.push_str("Exec=");
            out.push_str(&escape(&exec_arg(exe)));
        } else {
            out.push_str(line);
        }
        out.push('\n');
        if line.starts_with("Comment=") {
            for (locale, text) in comments {
                out.push_str(&format!("Comment[{locale}]={}\n", escape(text)));
            }
        }
    }
    out
}

/// `path` as the program of an `Exec` line, before the string escape every
/// value takes: in double quotes when it holds a character the spec reserves,
/// such as a space, with `"`, `` ` ``, `$` and `\` backslashed inside them,
/// and every `%` doubled, as `%` starts a field code. A plain path is
/// written as it is, so an entry already installed is left alone.
fn exec_arg(path: &str) -> Cow<'_, str> {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    let quote = path.contains(RESERVED);
    if !quote && !path.contains('%') {
        return Cow::Borrowed(path);
    }
    let mut out = String::with_capacity(path.len() + 4);
    if quote {
        out.push('"');
    }
    for c in path.chars() {
        match c {
            '%' => out.push_str("%%"),
            '"' | '`' | '$' | '\\' if quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    if quote {
        out.push('"');
    }
    Cow::Owned(out)
}

/// A desktop-entry string value: backslash, newline, tab and carriage
/// return escaped, so the value stays on its line.
fn escape(text: &str) -> Cow<'_, str> {
    if !text.contains(['\\', '\n', '\t', '\r']) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 4);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = "/opt/dmm-tools/dmm-gui";

    /// The keys of `entry`, checking it parses as a desktop entry: the
    /// `[Desktop Entry]` group first, every other line `key=value`, no key
    /// twice.
    fn keys(entry: &str) -> Vec<&str> {
        assert!(entry.ends_with('\n'), "{entry:?}");
        let mut lines = entry.lines();
        assert_eq!(lines.next(), Some("[Desktop Entry]"));
        let mut keys = Vec::new();
        for line in lines {
            let (key, _) = line.split_once('=').unwrap_or_else(|| panic!("{line:?}"));
            assert!(!keys.contains(&key), "`{key}` twice in {entry:?}");
            keys.push(key);
        }
        keys
    }

    /// The entry as it was before translation, plus one `Comment[xx]` line
    /// per shipped language.
    #[test]
    fn the_english_entry_is_the_one_written_before_translation() {
        let before = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=dmm-tools\n\
             Comment=Real-time display and plotting for digital multimeters\n\
             Exec={EXE}\n\
             Icon=dmm-tools\n\
             Categories=Utility;Electronics;\n\
             StartupWMClass=dmm-tools\n"
        );
        let entry = contents(EXE);
        let english: String = entry
            .lines()
            .filter(|l| !l.starts_with("Comment["))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(english, before);
        // A language that hasn't translated the comment yet has no line.
        let translated = |locale: &str| {
            crate::l10n::resources().iter().any(|r| {
                r.locale == locale && r.source.lines().any(|s| s.starts_with("desktop-comment ="))
            })
        };
        for l in dmm_shared::l10n::languages().iter().skip(1) {
            let key = format!("Comment[{}]=", l.id.replace('-', "_"));
            assert!(entry.contains(&key) || !translated(l.id), "no {key} line");
        }
    }

    #[test]
    fn the_written_entry_parses_and_runs_this_binary() {
        let entry = contents(EXE);
        let keys = keys(&entry);
        for key in ["Type", "Name", "Comment", "Exec", "Icon"] {
            assert!(keys.contains(&key), "no {key} in {entry:?}");
        }
        assert!(entry.contains(&format!("\nExec={EXE}\n")), "{entry:?}");
    }

    /// A path the `Exec` line would split or read as a field code is quoted
    /// and escaped as the Desktop Entry spec asks, the string escape last:
    /// a backslash quoted for `Exec` is doubled again in the file.
    #[test]
    fn an_awkward_path_is_quoted_on_the_exec_line() {
        let exec = |path: &str| {
            let entry = render(SHIPPED, path, &[]);
            keys(&entry);
            entry
                .lines()
                .find_map(|l| l.strip_prefix("Exec="))
                .expect("an Exec line")
                .to_string()
        };
        assert_eq!(exec(EXE), EXE, "a plain path as it is");
        assert_eq!(
            exec("/home/u/My Apps/dmm-gui"),
            r#""/home/u/My Apps/dmm-gui""#
        );
        assert_eq!(exec("/opt/100%/dmm-gui"), "/opt/100%%/dmm-gui");
        assert_eq!(exec("/opt/$x/dmm-gui"), r#""/opt/\\$x/dmm-gui""#);
        assert_eq!(exec(r#"/opt/a"b/dmm-gui"#), r#""/opt/a\\"b/dmm-gui""#);
        assert_eq!(exec(r"/opt/a\b/dmm-gui"), r#""/opt/a\\\\b/dmm-gui""#);
    }

    #[test]
    fn the_shipped_comment_is_the_english_message() {
        let english = Localizer::en_us(&crate::l10n::desktop_resources());
        let comment = format!(
            "\nComment={}\n",
            dmm_shared::tr!(english, "desktop-comment")
        );
        assert!(SHIPPED.contains(&comment), "{SHIPPED:?}");
    }

    #[test]
    fn a_translated_comment_follows_the_english_one_escaped() {
        static LANGS: &[Language] = &[
            EN_US,
            Language {
                id: "pt-BR",
                native_name: "Português (Brasil)",
                reviewed: false,
            },
            Language {
                id: "fr",
                native_name: "Français",
                reviewed: true,
            },
            Language {
                id: "de",
                native_name: "Deutsch",
                reviewed: false,
            },
        ];
        // The made-up translations stand alone: the shipped ones are left out.
        let mut resources: Vec<Resource> = crate::l10n::desktop_resources()
            .into_iter()
            .filter(|r| r.locale == dmm_shared::l10n::EN_US.id)
            .collect();
        resources.push(Resource {
            locale: "pt-BR",
            path: "gui/desktop.ftl",
            source: "desktop-comment = Leitura { \"\\\\\" } e{ \"\\u0009\" }gráfico\n",
        });
        resources.push(Resource {
            locale: "fr",
            path: "gui/desktop.ftl",
            source: "desktop-comment = Affichage\n    sur deux lignes\n",
        });
        // German has no file: it falls back to English and adds no line.
        let comments = comments(LANGS, &resources);
        let entry = render(SHIPPED, EXE, &comments);
        keys(&entry);
        let comment_lines: Vec<&str> = entry
            .lines()
            .skip_while(|l| !l.starts_with("Comment="))
            .take_while(|l| l.starts_with("Comment"))
            .skip(1)
            .collect();
        assert_eq!(
            comment_lines,
            [
                "Comment[pt_BR]=Leitura \\\\ e\\tgráfico",
                "Comment[fr]=Affichage\\nsur deux lignes",
            ]
        );
    }

    /// The desktop files are written only when they differ, and a data
    /// folder that can't take them stops nothing.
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
