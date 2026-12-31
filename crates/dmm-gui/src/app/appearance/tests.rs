use super::*;
use crate::app::test_support::headless_run;
use crate::settings::{HexColor, PaletteOverrides, Settings};
use eframe::egui::Color32;

/// A read of the themes folder is taken in when it ends, unless the app
/// wrote to the folder meanwhile: then it may have missed that write.
#[test]
fn a_folder_read_started_before_a_save_is_dropped() {
    let catalog = crate::theme::named::ThemeCatalog {
        themes: Vec::new(),
        skipped: vec![(
            "a.json".to_string(),
            crate::theme::named::ThemeIssue::NotAFile,
        )],
    };
    for written in [false, true] {
        let (tx, task) = super::super::task::Task::by_hand();
        let mut scan = ThemeScan {
            read: Some(task),
            stale: false,
        };
        assert_eq!(scan.poll(), None, "no answer yet");
        if written {
            scan.folder_written();
        }
        tx.send(Ok(catalog.clone())).unwrap();
        let taken = scan.poll();
        assert!(scan.read.is_none());
        assert_eq!(
            taken,
            (!written).then(|| catalog.clone()),
            "written: {written}"
        );
    }
}

/// The state the first frame leaves in `Visuals`: an app whose current
/// mode carries `overrides`, after one theme and one override pass on a
/// fresh context.
fn themed_app(dark: bool, overrides: PaletteOverrides) -> (egui::Context, App) {
    let mut settings = Settings {
        theme: if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        ..Settings::default()
    };
    *settings.color_overrides.for_mode_mut(dark) = overrides;
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let ctx = crate::app::styled_context();
    app.apply_theme(&ctx);
    app.apply_color_overrides(&ctx);
    (ctx, app)
}

/// The zoom setting scales whichever monitor the window is on: dragged
/// from a 166 % monitor to a 100 % one, the window drops to the new
/// monitor's scale instead of keeping the one it started on.
#[test]
fn the_zoom_follows_the_monitor_scale() {
    let settings = Settings {
        zoom_pct: 150,
        ..Settings::default()
    };
    let mut app = App::from_settings(settings, dmm_lib::Clock::real());
    let ctx = crate::app::styled_context();
    for native in [1.66, 1.0, 2.0] {
        let mut raw = egui::RawInput::default();
        raw.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(native);
        // Twice: a zoom set during a pass applies from the next one.
        for _ in 0..2 {
            headless_run(&ctx, raw.clone(), |ui| app.apply_zoom(ui.ctx()));
        }
        assert!(
            (ctx.pixels_per_point() - native * 1.5).abs() < 1e-4,
            "{} on a {native} monitor",
            ctx.pixels_per_point(),
        );
    }
}

/// The colours egui draws warning and error text with are the palette's,
/// so the stats panel's "⚠ N gaps skipped" is the Warning colour: egui's
/// own orange measures 2.8:1 on the light panel, under the AA bar.
#[test]
fn warning_and_error_text_use_the_status_colours() {
    for dark in [true, false] {
        let (ctx, app) = themed_app(dark, PaletteOverrides::default());
        let tc = app.settings.theme_colors(dark);
        let visuals = &ctx.global_style().visuals;
        assert_eq!(visuals.warn_fg_color, tc.status_warning(), "dark={dark}");
        assert_eq!(visuals.error_fg_color, tc.status_error(), "dark={dark}");
    }
}

/// The scrollbar trough stays on egui's fill until Background is
/// customised. Compared against `Visuals`, never a literal, so the
/// fallback keeps tracking whatever egui ships.
#[test]
fn the_scrollbar_trough_tracks_egui_until_the_background_is_overridden() {
    for dark in [true, false] {
        let stock = crate::theme::egui_visuals(dark);
        let (ctx, _) = themed_app(dark, PaletteOverrides::default());
        assert_eq!(
            ctx.global_style().visuals.widgets.noninteractive.bg_fill,
            stock.widgets.noninteractive.bg_fill,
            "dark={dark}"
        );

        let picked = Color32::from_rgb(0x21, 0x30, 0x40);
        let (ctx, _) = themed_app(
            dark,
            PaletteOverrides {
                background: Some(HexColor(picked)),
                ..Default::default()
            },
        );
        assert_eq!(
            ctx.global_style().visuals.widgets.noninteractive.bg_fill,
            picked,
            "dark={dark}"
        );
    }
}

/// Same rule for the fill an open combo box draws itself with: egui's
/// until Button is customised, then the palette's.
#[test]
fn the_open_combo_box_tracks_egui_until_the_button_is_overridden() {
    for dark in [true, false] {
        let stock = crate::theme::egui_visuals(dark);
        let (ctx, _) = themed_app(dark, PaletteOverrides::default());
        assert_eq!(
            ctx.global_style().visuals.widgets.open.weak_bg_fill,
            stock.widgets.open.weak_bg_fill,
            "dark={dark}"
        );

        let picked = Color32::from_rgb(0x40, 0x30, 0x21);
        let (ctx, _) = themed_app(
            dark,
            PaletteOverrides {
                button: Some(HexColor(picked)),
                ..Default::default()
            },
        );
        assert_eq!(
            ctx.global_style().visuals.widgets.open.weak_bg_fill,
            picked,
            "dark={dark}"
        );
    }
}

/// Button captions and `.strong()` text keep egui's own colours until Text
/// is customised, then follow it. The stroke *widths* are egui's emphasis
/// on hover and press and must survive the recolour.
#[test]
fn button_captions_track_egui_until_the_text_is_overridden() {
    for dark in [true, false] {
        let stock = crate::theme::egui_visuals(dark);
        let (ctx, _) = themed_app(dark, PaletteOverrides::default());
        let style = ctx.global_style();
        let w = &style.visuals.widgets;
        assert_eq!(
            w.inactive.fg_stroke.color,
            crate::theme::default_button_text(dark),
            "dark={dark}"
        );
        assert_eq!(
            w.active.fg_stroke.color, stock.widgets.active.fg_stroke.color,
            "dark={dark}"
        );

        let picked = Color32::from_rgb(0x8A, 0xC0, 0xE0);
        let (ctx, app) = themed_app(
            dark,
            PaletteOverrides {
                text: Some(HexColor(picked)),
                ..Default::default()
            },
        );
        let tc = app.settings.theme_colors(dark);
        let style = ctx.global_style();
        let w = &style.visuals.widgets;
        assert_eq!(w.inactive.fg_stroke.color, picked, "dark={dark}");
        assert_eq!(w.open.fg_stroke.color, picked, "dark={dark}");
        assert_eq!(w.hovered.fg_stroke.color, tc.strong_text(), "dark={dark}");
        assert_eq!(w.active.fg_stroke.color, tc.strong_text(), "dark={dark}");
        for (name, got, want) in [
            (
                "inactive",
                w.inactive.fg_stroke.width,
                stock.widgets.inactive.fg_stroke.width,
            ),
            (
                "hovered",
                w.hovered.fg_stroke.width,
                stock.widgets.hovered.fg_stroke.width,
            ),
            (
                "active",
                w.active.fg_stroke.width,
                stock.widgets.active.fg_stroke.width,
            ),
        ] {
            assert_eq!(got, want, "{name} stroke width changed (dark={dark})");
        }
    }
}

/// Separators, panel edges and window frames stay on egui's grey under the
/// Default preset and follow the Border colour once it is customised —
/// hover emphasis included. The stroke *widths* are egui's and must
/// survive the recolour, the 0 on `inactive` above all: widening it would
/// put an outline round every resting button.
#[test]
fn borders_track_egui_until_the_border_is_overridden() {
    for dark in [true, false] {
        let stock = crate::theme::egui_visuals(dark);
        let (ctx, _) = themed_app(dark, PaletteOverrides::default());
        let style = ctx.global_style();
        let v = &style.visuals;
        assert_eq!(
            v.widgets.noninteractive.bg_stroke.color, stock.widgets.noninteractive.bg_stroke.color,
            "dark={dark}"
        );
        assert_eq!(
            v.window_stroke.color, stock.window_stroke.color,
            "dark={dark}"
        );
        assert_eq!(
            v.widgets.open.bg_stroke.color, stock.widgets.open.bg_stroke.color,
            "dark={dark}"
        );
        assert_eq!(
            v.widgets.hovered.bg_stroke.color, stock.widgets.hovered.bg_stroke.color,
            "dark={dark}"
        );
        drop(style);

        let picked = Color32::from_rgb(0x30, 0x90, 0xC0);
        let (ctx, app) = themed_app(
            dark,
            PaletteOverrides {
                border: Some(HexColor(picked)),
                ..Default::default()
            },
        );
        let tc = app.settings.theme_colors(dark);
        let style = ctx.global_style();
        let v = &style.visuals;
        assert_eq!(
            v.widgets.noninteractive.bg_stroke.color, picked,
            "dark={dark}"
        );
        assert_eq!(v.window_stroke.color, picked, "dark={dark}");
        assert_eq!(v.widgets.open.bg_stroke.color, picked, "dark={dark}");
        assert_eq!(v.widgets.hovered.bg_stroke.color, picked, "dark={dark}");
        assert_eq!(
            v.widgets.active.bg_stroke.color,
            tc.strong_text(),
            "dark={dark}"
        );
        for (name, got, want) in [
            (
                "noninteractive",
                v.widgets.noninteractive.bg_stroke.width,
                stock.widgets.noninteractive.bg_stroke.width,
            ),
            (
                "inactive",
                v.widgets.inactive.bg_stroke.width,
                stock.widgets.inactive.bg_stroke.width,
            ),
            (
                "hovered",
                v.widgets.hovered.bg_stroke.width,
                stock.widgets.hovered.bg_stroke.width,
            ),
            ("window", v.window_stroke.width, stock.window_stroke.width),
        ] {
            assert_eq!(got, want, "{name} stroke width changed (dark={dark})");
        }
    }
}

/// The fill behind a selected toggle or chip, the colour egui redraws
/// its caption in, and links stay on egui's blue until Accent is
/// customised. The stroke *width* is egui's and must survive the recolour.
#[test]
fn the_selection_tracks_egui_until_the_accent_is_overridden() {
    for dark in [true, false] {
        let stock = crate::theme::egui_visuals(dark);
        let (ctx, _) = themed_app(dark, PaletteOverrides::default());
        let style = ctx.global_style();
        let selection = &style.visuals.selection;
        assert_eq!(selection.bg_fill, stock.selection.bg_fill, "dark={dark}");
        assert_eq!(
            selection.stroke.color, stock.selection.stroke.color,
            "dark={dark}"
        );
        assert_eq!(
            style.visuals.hyperlink_color, stock.hyperlink_color,
            "dark={dark}"
        );
        drop(style);

        let picked = Color32::from_rgb(0x22, 0xC5, 0x5E);
        let (ctx, app) = themed_app(
            dark,
            PaletteOverrides {
                accent: Some(HexColor(picked)),
                ..Default::default()
            },
        );
        let tc = app.settings.theme_colors(dark);
        let style = ctx.global_style();
        let selection = &style.visuals.selection;
        assert_eq!(selection.bg_fill, picked, "dark={dark}");
        assert_eq!(selection.stroke.color, tc.background(), "dark={dark}");
        assert_eq!(style.visuals.hyperlink_color, picked, "dark={dark}");
        assert_eq!(
            selection.stroke.width, stock.selection.stroke.width,
            "selection stroke width changed (dark={dark})"
        );
    }
}

/// A named theme's colours count as set, as the user's overrides do: its
/// mode wins over the Theme row's, and the chrome that waits for an
/// override — the trough, the open combo box, the selection, the borders
/// and captions — follows the theme instead of egui.
#[test]
fn a_named_theme_sets_its_mode_and_its_chrome() {
    for theme in crate::theme::named::builtin() {
        let settings = Settings {
            theme: if theme.dark {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            named_theme: Some(theme.name.clone()),
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let ctx = crate::app::styled_context();
        app.apply_theme(&ctx);
        app.apply_color_overrides(&ctx);
        let tc = app.settings.theme_colors(theme.dark);
        let style = ctx.global_style();
        let v = &style.visuals;
        let name = &theme.name;
        assert_eq!(v.dark_mode, theme.dark, "{name}");
        assert_eq!(v.panel_fill, tc.background(), "{name}");
        assert_eq!(v.widgets.noninteractive.bg_fill, tc.background(), "{name}");
        assert_eq!(v.widgets.open.weak_bg_fill, tc.button(), "{name}");
        assert_eq!(v.selection.bg_fill, tc.accent(), "{name}");
        assert_eq!(v.selection.stroke.color, tc.background(), "{name}");
        assert_eq!(v.hyperlink_color, tc.accent(), "{name}");
        assert_eq!(
            v.widgets.noninteractive.bg_stroke.color,
            tc.border(),
            "{name}"
        );
        assert_eq!(v.widgets.hovered.bg_stroke.color, tc.border(), "{name}");
        assert_eq!(v.widgets.inactive.fg_stroke.color, tc.text(), "{name}");
    }
}

/// Set to Light or Dark, the app keeps its theme and colours when the OS
/// flips the other way mid-session: egui follows the OS only while its
/// own theme preference is System.
#[test]
fn an_os_theme_flip_leaves_an_explicit_theme_alone() {
    for dark in [true, false] {
        let settings = Settings {
            theme: if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            ..Settings::default()
        };
        let mut app = App::from_settings(settings, dmm_lib::Clock::real());
        let ctx = crate::app::styled_context();
        let tc = app.settings.theme_colors(dark);
        let (same, flipped) = if dark {
            (egui::Theme::Dark, egui::Theme::Light)
        } else {
            (egui::Theme::Light, egui::Theme::Dark)
        };
        for os in [same, flipped] {
            let raw = egui::RawInput {
                system_theme: Some(os),
                ..Default::default()
            };
            headless_run(&ctx, raw, |ui| {
                app.apply_theme(ui.ctx());
                app.apply_color_overrides(ui.ctx());
            });
            let style = ctx.global_style();
            assert_eq!(style.visuals.dark_mode, dark, "dark={dark} os={os:?}");
            assert_eq!(
                style.visuals.panel_fill,
                tc.background(),
                "dark={dark} os={os:?}"
            );
        }
    }
}

/// Set to System, the app follows the OS both ways mid-session, and
/// pinning egui's theme never reaches the native window, which would
/// then stop reporting the OS's theme changes.
#[test]
fn an_os_theme_flip_moves_the_system_theme() {
    let mut app = App::from_settings(
        Settings {
            theme: ThemeMode::System,
            ..Settings::default()
        },
        dmm_lib::Clock::real(),
    );
    let ctx = crate::app::styled_context();
    assert!(!ctx.options(|o| o.sync_window_theme));
    for os in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
        let raw = egui::RawInput {
            system_theme: Some(os),
            ..Default::default()
        };
        let out = headless_run(&ctx, raw, |ui| {
            app.apply_theme(ui.ctx());
            app.apply_color_overrides(ui.ctx());
        });
        assert!(
            !out.viewport_output.values().any(|v| v
                .commands
                .iter()
                .any(|c| matches!(c, egui::ViewportCommand::SetTheme(_)))),
            "os={os:?}"
        );
        let dark = os == egui::Theme::Dark;
        let style = ctx.global_style();
        assert_eq!(style.visuals.dark_mode, dark, "os={os:?}");
        assert_eq!(
            style.visuals.panel_fill,
            app.settings.theme_colors(dark).background(),
            "os={os:?}"
        );
    }
}

/// Ubuntu-Light has no rightwards arrow, so without the monospace face in
/// the chain the Scale row and its toast render tofu boxes. It has to sit
/// *behind* the emoji fonts: ahead of them it also captured the symbols
/// they were already drawing (↗, ▶, ■, ⊞, ⊟) and changed their weight.
#[test]
fn the_proportional_family_falls_back_to_the_monospace_face_last() {
    let fonts = font_definitions();
    let proportional = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .expect("egui always defines the proportional family");
    let hack = proportional
        .iter()
        .position(|name| name == "Hack")
        .expect("monospace face is in the chain");
    let emoji = proportional
        .iter()
        .rposition(|name| name.contains("moji"))
        .expect("egui's defaults include the emoji fonts");
    assert!(hack > emoji, "got {proportional:?}");
    assert_eq!(hack, proportional.len() - 1, "got {proportional:?}");
    assert_eq!(
        proportional.first().map(String::as_str),
        Some("Ubuntu-Light")
    );
}

/// The arrows the histogram counts readings beyond its axis with, ↑ ↓
/// beside the plot and ← → under the minimap, draw from the bundled
/// faces rather than as the replacement box.
#[test]
fn the_arrows_have_glyphs() {
    crate::app::test_support::assert_glyphs_drawn(
        egui::FontId::proportional(12.0),
        &["\u{2191}", "\u{2193}", "\u{2190}", "\u{2192}"],
    );
}

/// `apply_theme` puts egui's stock visuals back, so it has to set the
/// compact corners again or a theme change brings back egui's 6 pt ones.
#[test]
fn widget_corners_stay_compact_through_a_theme_change() {
    for dark in [true, false] {
        let (ctx, _app) = themed_app(dark, PaletteOverrides::default());
        let widgets = &ctx.global_style().visuals.widgets;
        let same = egui::CornerRadius::same;
        assert_eq!(widgets.inactive.corner_radius, same(2), "dark: {dark}");
        assert_eq!(widgets.hovered.corner_radius, same(3), "dark: {dark}");
    }
}

/// The heights a button and a chip come to on `ctx` at `zoom`, in
/// native points (dp on Android): the zoom applies from the next frame,
/// so the second of two frames is the one measured.
fn control_heights(ctx: &egui::Context, zoom: f32) -> [f32; 2] {
    ctx.set_zoom_factor(zoom);
    let mut heights = [0.0; 2];
    for _ in 0..2 {
        headless_run(ctx, egui::RawInput::default(), |ui| {
            heights = [
                ui.button("HOLD").rect.height() * zoom,
                ui.selectable_label(true, "1m").rect.height() * zoom,
            ];
        });
    }
    heights
}

/// Touch's controls keep a finger's size whatever the zoom, down to the
/// point where zoomed text makes them bigger anyway; Compact's scale
/// with the zoom as they always did.
#[test]
fn touch_controls_keep_their_size_across_zoom_levels() {
    for zoom in [0.67, 1.0, 1.5] {
        let ctx = egui::Context::default();
        install_styles(&ctx, Density::Touch, zoom);
        let floor = TOUCH_CONTROL.max(ROW_HEIGHT * zoom);
        for height in control_heights(&ctx, zoom) {
            assert!(
                (height - floor).abs() <= 1.5,
                "zoom {zoom}: a control is {height} dp, not {floor}"
            );
        }
        let glyph = Sizing::of(&ctx).glyph() * zoom;
        assert!(
            (glyph.x - TOUCH_CONTROL).abs() < 0.01,
            "zoom {zoom}: {glyph:?}"
        );
    }
    let ctx = egui::Context::default();
    install_styles(&ctx, Density::Compact, 1.5);
    for height in control_heights(&ctx, 1.5) {
        assert!(
            (height - ROW_HEIGHT * 1.5).abs() <= 1.5,
            "Compact at 150%: {height}"
        );
    }
    assert_eq!(Sizing::of(&ctx).glyph(), egui::Vec2::ZERO);
}

/// Back to Compact gives egui's own spacing and click distance back,
/// not Touch's.
#[test]
fn compact_after_touch_restores_the_mouse_sizes() {
    let ctx = egui::Context::default();
    install_styles(&ctx, Density::Touch, 1.0);
    install_styles(&ctx, Density::Compact, 1.0);
    let style = ctx.global_style();
    assert_eq!(style.spacing.button_padding, BUTTON_PADDING);
    assert_eq!(
        style.spacing.icon_width,
        egui::style::Spacing::default().icon_width
    );
    assert_eq!(
        style.interaction.resize_grab_radius_side,
        egui::style::Interaction::default().resize_grab_radius_side
    );
    assert_eq!(
        ctx.options(|o| o.input_options.max_click_dist),
        egui::InputOptions::default().max_click_dist
    );
    assert_eq!(Sizing::of(&ctx), Sizing::COMPACT);
}

/// Touch sizes its targets against the zoom, so a zoom step installs
/// them again; under Compact the zoom leaves the styles alone.
#[test]
fn a_zoom_change_resizes_touch_controls_only() {
    let ctx = crate::app::styled_context();
    let mut app = App::from_settings(
        Settings {
            density: Some(Density::Touch),
            ..Settings::default()
        },
        dmm_lib::Clock::real(),
    );
    app.apply_density(&ctx);
    let at_100 = Sizing::of(&ctx).control;
    app.settings.zoom_pct = 150;
    app.apply_density(&ctx);
    assert!((Sizing::of(&ctx).control * 1.5 - at_100).abs() < 0.01);
    app.settings.density = Some(Density::Compact);
    app.apply_density(&ctx);
    app.settings.zoom_pct = 200;
    app.apply_density(&ctx);
    assert_eq!(Sizing::of(&ctx), Sizing::COMPACT);
    assert_eq!(app.applied.density, Some((Density::Compact, 100)));
}

/// Both themes, because egui keeps a `Style` per theme and `apply_theme`
/// swaps between them: raising only the active one would leave `.small()`
/// at egui's 9 pt after the first theme switch.
#[test]
fn small_text_style_meets_the_font_size_floor_in_both_themes() {
    let ctx = egui::Context::default();
    install_styles(&ctx, Density::Compact, 1.0);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let style = ctx.style_of(theme);
        assert_eq!(
            style.text_styles[&egui::TextStyle::Small].size,
            SMALL_TEXT_SIZE,
            "{theme:?} small text style is below the 11 pt floor"
        );
        assert_eq!(style.spacing.button_padding, BUTTON_PADDING, "{theme:?}");
        assert_eq!(style.spacing.interact_size.y, ROW_HEIGHT, "{theme:?}");
        assert_eq!(style.spacing.item_spacing.y, ROW_GAP, "{theme:?}");
    }
}
