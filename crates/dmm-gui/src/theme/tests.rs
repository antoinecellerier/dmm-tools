use super::*;

/// Every palette the app ships, by a label for failure messages: each
/// preset in both modes, and each built-in named theme in its own. The
/// overrides are the theme's colours (none for a preset), for a test to
/// build the palette from or lay its own overrides over.
fn every_palette() -> Vec<(String, bool, ColorPreset, PaletteOverrides)> {
    let presets = [
        ColorPreset::Default,
        ColorPreset::HighContrast,
        ColorPreset::ColorblindSafe,
    ]
    .into_iter()
    .flat_map(|preset| {
        [true, false].map(|dark| {
            let mode = if dark { "dark" } else { "light" };
            let label = format!("{preset:?} {mode} mode");
            (label, dark, preset, PaletteOverrides::default())
        })
    });
    let themes = crate::theme::named::builtin().iter().map(|theme| {
        let label = format!("{} theme", theme.name);
        (label, theme.dark, theme.preset, theme.colors)
    });
    presets.chain(themes).collect()
}

/// Every field must resolve to a real colour. The old string-keyed
/// lookup fell through to TRANSPARENT, so a typo produced an invisible
/// swatch at runtime instead of a compile error.
#[test]
fn every_palette_field_resolves_to_a_colour() {
    for &dark in &[true, false] {
        let tc = ThemeColors::new(dark, ColorPreset::Default, &PaletteOverrides::default());
        for &field in PaletteField::ALL {
            assert_ne!(
                tc.effective_color(field),
                Color32::TRANSPARENT,
                "{field:?} resolves to transparent (dark={dark})"
            );
        }
    }
}

/// ALL drives the settings panel, so a field missing from it would be
/// uneditable even though the rest of the plumbing exists.
#[test]
fn all_lists_every_field_exactly_once() {
    let mut seen: Vec<PaletteField> = Vec::new();
    for &f in PaletteField::ALL {
        assert!(!seen.contains(&f), "{f:?} listed twice");
        seen.push(f);
    }
    // Bumping this is the reminder to place the new colour on the
    // settings panel — see `panel_rows_list_every_field_once`.
    assert_eq!(seen.len(), 27);
}

/// An override must come back from the field it was written to — the
/// point of pairing the slot with the field.
#[test]
fn override_slot_round_trips_per_field() {
    for &field in PaletteField::ALL {
        let mut overrides = PaletteOverrides::default();
        *field.override_slot(&mut overrides) = Some(HexColor(Color32::from_rgb(1, 2, 3)));
        let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
        assert_eq!(
            tc.effective_color(field),
            Color32::from_rgb(1, 2, 3),
            "{field:?} did not read back its own override"
        );
    }
}

#[test]
fn labels_and_tooltips_are_distinct_per_field() {
    let l10n = &crate::l10n::english();
    for &a in PaletteField::ALL {
        for &b in PaletteField::ALL {
            if a != b {
                assert_ne!(
                    a.tooltip(l10n),
                    b.tooltip(l10n),
                    "{a:?} and {b:?} share a tooltip"
                );
            }
        }
    }
}

#[test]
fn default_preset_matches_original_colors() {
    let tc = ThemeColors::new(true, ColorPreset::Default, &PaletteOverrides::default());
    assert_eq!(tc.status_ok(), Color32::from_rgb(60, 180, 75));
    assert_eq!(tc.graph_line(), Color32::from_rgb(220, 120, 120));
    assert_eq!(tc.graph_cursor(), Color32::from_rgb(255, 180, 100));
    assert_eq!(tc.background(), Color32::from_gray(27));

    let tc_light = ThemeColors::new(false, ColorPreset::Default, &PaletteOverrides::default());
    assert_eq!(tc_light.status_ok(), Color32::from_rgb(0, 120, 25));
    assert_eq!(tc_light.graph_line(), Color32::from_rgb(180, 40, 40));
    assert_eq!(tc_light.background(), Color32::from_gray(248));
}

#[test]
fn override_takes_precedence() {
    let overrides = PaletteOverrides {
        graph_line: Some(HexColor(Color32::from_rgb(0, 0, 255))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(tc.graph_line(), Color32::from_rgb(0, 0, 255));
    assert_eq!(tc.graph_mean(), Color32::from_rgb(100, 200, 100));
}

#[test]
fn derived_colors_track_base() {
    let overrides = PaletteOverrides {
        graph_cursor: Some(HexColor(Color32::from_rgb(100, 200, 50))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(tc.graph_cursor_delta(), Color32::from_rgb(100, 200, 50));
    assert_eq!(
        tc.graph_cursor_dim(),
        Color32::from_rgba_premultiplied(100, 200, 50, 80)
    );
}

#[test]
fn overload_colors_derive_from_status_error() {
    let overrides = PaletteOverrides {
        status_error: Some(HexColor(Color32::from_rgb(200, 40, 40))),
        ..Default::default()
    };

    for &dark in &[true, false] {
        let tc = ThemeColors::new(dark, ColorPreset::Default, &overrides);
        assert_eq!(
            tc.graph_overload(),
            Color32::from_rgb(200, 40, 40),
            "border must be the error colour itself (dark={dark})"
        );

        // A tint, not an additive glow: every channel and the alpha scale
        // together, so the fill stays below the border on all of them.
        let fill = tc.graph_overload_fill();
        let [fr, fg, fb, fa] = fill.to_array();
        let [br, bg, bb, ba] = tc.graph_overload().to_array();
        assert!(fa < ba, "fill must be translucent (dark={dark})");
        assert!(
            fr <= br && fg <= bg && fb <= bb,
            "fill {fill:?} brighter than its border (dark={dark})"
        );
    }
}

/// The fill has to be visible against the plot area but weak enough to
/// read the grid and the trace through. `luminance()` ignores alpha, so
/// composite it by hand first — `Color32` is premultiplied, so the blend
/// is `src + dst * (1 - a)`.
#[test]
fn overload_fill_is_a_visible_but_weak_tint() {
    fn composite(src: Color32, dst: Color32) -> Color32 {
        let [sr, sg, sb, sa] = src.to_array();
        let [dr, dg, db, _] = dst.to_array();
        let inv = 1.0 - (sa as f32 / 255.0);
        Color32::from_rgb(
            sr.saturating_add((dr as f32 * inv) as u8),
            sg.saturating_add((dg as f32 * inv) as u8),
            sb.saturating_add((db as f32 * inv) as u8),
        )
    }

    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let bg = tc.plot_background();
        let banded = composite(tc.graph_overload_fill(), bg);
        let ratio = contrast(banded, bg);

        assert!(
            ratio > 1.10,
            "banded area {banded:?} is indistinguishable from the plot                      background {bg:?} ({ratio:.3}:1, {label})"
        );
        assert!(
            ratio < 3.0,
            "banded area {banded:?} is too strong against {bg:?}                      ({ratio:.3}:1) — the trace must stay readable through it                      ({label})"
        );
    }
}

/// `.claude/rules/gui.md` requires 3:1 for graphical elements. The band's
/// border is opaque so it can be checked directly; the fill is translucent
/// by design and `luminance()` ignores alpha, so it is not checked here.
#[test]
fn overload_border_meets_graphical_contrast_on_the_plot_area() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let ratio = contrast(tc.graph_overload(), tc.plot_background());
        assert!(
            ratio >= 3.0,
            "overload border {:?} on plot background {:?} is {ratio:.2}:1, below 3:1 ({label})",
            tc.graph_overload(),
            tc.plot_background()
        );
    }
}

/// The histogram on the plot background: its bars are graphics (3:1),
/// its corner shares text (4.5:1) in the text colour and, for the
/// cursors' period, the cursor colour; the hovered bar's outline, in the
/// strongest text colour, stands on a halo of the background, which is
/// what it has to stand off: a pale theme's bars can match it.
#[test]
fn histogram_colours_meet_contrast_on_the_plot_area() {
    let mut failures = Vec::new();
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let bg = tc.plot_background();
        for (name, fg, ground, least) in [
            ("bars", tc.graph_line(), bg, 3.0),
            ("corner text", tc.text(), bg, 4.5),
            ("A–B text", tc.graph_cursor(), bg, 4.5),
            ("hover outline", tc.strong_text(), bg, 3.0),
        ] {
            let ratio = contrast(fg, ground);
            if ratio < least {
                failures.push(format!(
                    "{label}: {name} {fg:?} on {ground:?} is {ratio:.2}:1"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Overlay traces are graphical elements on the plot area, so
/// `.claude/rules/gui.md` asks for 3:1 against it — in every preset and
/// both themes, the case that historically broke light mode.
#[test]
fn overlay_colors_meet_graphical_contrast_on_the_plot_area() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let bg = tc.plot_background();
        for k in 0..3 {
            let c = tc.graph_overlay(k);
            let ratio = contrast(c, bg);
            assert!(
                ratio >= 3.0,
                "overlay {k} {c:?} on plot background {bg:?} is {ratio:.2}:1, below 3:1 ({label})"
            );
        }
    }
}

/// A series colour stands in for an axis's text colour only where it
/// reads as text; the colour-blind palette's orange on the dark panel
/// falls back.
#[test]
fn a_series_colour_labels_an_axis_only_where_legible() {
    let dark_panel = Color32::from_gray(27);
    assert_eq!(
        legible_on(Color32::from_rgb(0, 200, 200), dark_panel),
        Some(Color32::from_rgb(0, 200, 200))
    );
    assert_eq!(legible_on(Color32::from_rgb(213, 94, 0), dark_panel), None);
}

/// A marker's number is text — in its flag on the plot and minimap
/// background, and in the list on the panel, its faint frame fill and a
/// text field — so it needs AA's 4.5:1 on each. The flag's label is the
/// plot background on the marker colour, the same pair.
#[test]
fn marker_color_meets_text_contrast_wherever_it_is_drawn() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let bg = tc.background();
        let faint = Color32::from_rgb(
            bg.r().saturating_add(5),
            bg.g().saturating_add(5),
            bg.b().saturating_add(5),
        );
        let fg = tc.graph_marker();
        for (name, ground) in [
            ("panel background", bg),
            ("faint frame fill", faint),
            ("plot / text-edit background", tc.plot_background()),
        ] {
            let ratio = contrast(fg, ground);
            assert!(
                ratio >= 4.5,
                "{label}: marker {fg:?} on {name} {ground:?} is {ratio:.2}:1"
            );
        }
        assert_ne!(fg, tc.graph_cursor(), "{label}");
        assert_ne!(fg, tc.graph_gap(), "{label}");
        assert_ne!(fg, tc.graph_line(), "{label}");
    }
}

/// The overlays and the plotted series are drawn on the same axes at the
/// same time. Line style tells them apart without colour, but two traces
/// sharing a colour *and* differing only in dash length is a needlessly
/// hard read — so the four have to be four distinct colours.
#[test]
fn overlay_colors_differ_from_each_other_and_the_data_line() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let line = tc.graph_line();
        for k in 0..3 {
            assert_ne!(
                tc.graph_overlay(k),
                line,
                "overlay {k} matches the data line ({label})"
            );
            for j in 0..k {
                assert_ne!(
                    tc.graph_overlay(k),
                    tc.graph_overlay(j),
                    "overlays {j} and {k} share a colour ({label})"
                );
            }
        }
    }
}

/// Only three overlay colours are defined; a fourth overlay wraps back to
/// the first and is distinguished by its line style.
#[test]
fn overlay_colors_cycle_after_three() {
    let tc = ThemeColors::new(true, ColorPreset::Default, &PaletteOverrides::default());
    assert_eq!(tc.graph_overlay(3), tc.graph_overlay(0));
    assert_eq!(tc.graph_overlay(4), tc.graph_overlay(1));
}

#[test]
fn minimap_line_derives_from_graph_line() {
    let overrides = PaletteOverrides {
        graph_line: Some(HexColor(Color32::from_rgb(50, 100, 200))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(
        tc.minimap_line(),
        Color32::from_rgba_premultiplied(50, 100, 200, 200)
    );
}

#[test]
fn recording_warning_derives_from_status_warning() {
    let overrides = PaletteOverrides {
        status_warning: Some(HexColor(Color32::from_rgb(255, 200, 0))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(tc.recording_full_warning(), Color32::from_rgb(255, 200, 0));
}

#[test]
fn different_presets_produce_different_colors() {
    let default = ThemeColors::new(true, ColorPreset::Default, &PaletteOverrides::default());
    let high_contrast = ThemeColors::new(
        true,
        ColorPreset::HighContrast,
        &PaletteOverrides::default(),
    );
    let colorblind = ThemeColors::new(
        true,
        ColorPreset::ColorblindSafe,
        &PaletteOverrides::default(),
    );

    assert_ne!(default.graph_line(), high_contrast.graph_line());
    assert_ne!(default.graph_line(), colorblind.graph_line());
    assert_ne!(high_contrast.graph_line(), colorblind.graph_line());
}

#[test]
fn ui_chrome_colors_resolve() {
    let overrides = PaletteOverrides {
        background: Some(HexColor(Color32::from_rgb(10, 20, 30))),
        text: Some(HexColor(Color32::from_rgb(200, 210, 220))),
        button: Some(HexColor(Color32::from_rgb(80, 80, 80))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(tc.background(), Color32::from_rgb(10, 20, 30));
    assert_eq!(tc.text(), Color32::from_rgb(200, 210, 220));
    assert_eq!(tc.button(), Color32::from_rgb(80, 80, 80));
}

/// Every color used to render text must meet WCAG 2.1 AA (>= 4.5:1)
/// against its preset's panel background, in both themes. Catches
/// dark-tuned colors that fail on light backgrounds — historically the
/// largest source of rework in this project.
///
/// The accent row covers a second case: `apply_color_overrides` fills a
/// selected toggle or chip with the accent and draws its caption in the
/// background colour, so accent-against-background is also the contrast of
/// selected text on the selection fill.
#[test]
fn text_colors_meet_wcag_aa_in_both_themes() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let text_colors = [
            ("text", tc.text()),
            ("reading", tc.reading()),
            ("heading", tc.heading()),
            ("status_ok", tc.status_ok()),
            ("status_warning", tc.status_warning()),
            ("status_error", tc.status_error()),
            ("status_inactive", tc.status_inactive()),
            ("accent", tc.accent()),
        ];
        // The top bar and the reading panel are on the frame; the rest
        // of the window, and the narrow and big-meter layouts, on the
        // background.
        for (ground_name, ground) in [("background", tc.background()), ("frame", tc.frame())] {
            for (name, fg) in text_colors {
                let ratio = contrast(fg, ground);
                assert!(
                    ratio >= 4.5,
                    "{label}: {name} {fg:?} on the {ground_name} {ground:?} is {ratio:.2}:1, below WCAG AA 4.5:1"
                );
            }
        }
        // An overload turns the reading the error colour, with "OL"
        // in place of the digits; the colour has to change for it to
        // count as a cue.
        assert_ne!(tc.reading(), tc.status_error(), "{label}");
    }
}

/// Secondary text has to clear AA too. `apply_color_overrides` pins
/// `Visuals::weak_text_color` to this, replacing egui's default of the
/// text colour at 60% alpha (~2.9:1 light on the panel; ~2.7:1 dark
/// before the primary text was lifted, ~3.8:1 after).
///
/// Three grounds, because weak text lands on all three:
/// - `background()` — panel and window fill, where most of it is drawn.
/// - the faint frame fill, which is `Visuals::faint_bg_color`
///   (`Color32::from_additive_luminance(5)`) painted over the panel, so it
///   composites to the background with 5 added to each channel. The
///   toolbar group frames in `graph.rs` use it.
/// - `plot_background()` — the App assigns it to `extreme_bg_color`, which
///   is also the `TextEdit` background, and egui draws `hint_text` in the
///   weak colour (the Y-axis / envelope / reference fields); an empty
///   plot's sentence stands on a patch of it too.
#[test]
fn weak_text_meets_wcag_aa_on_every_ground_it_lands_on() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        let bg = tc.background();
        let faint = Color32::from_rgb(
            bg.r().saturating_add(5),
            bg.g().saturating_add(5),
            bg.b().saturating_add(5),
        );
        let fg = tc.weak_text();
        for (name, ground) in [
            ("panel background", bg),
            ("faint frame fill", faint),
            ("plot / text-edit background", tc.plot_background()),
            ("frame surface", tc.frame()),
        ] {
            let ratio = contrast(fg, ground);
            assert!(
                ratio >= 4.5,
                "{label}: weak_text {fg:?} on {name} {ground:?} is {ratio:.2}:1, below WCAG AA 4.5:1"
            );
        }
    }
}

/// Weak text is picked, not derived: its own override wins over the
/// preset, and recolouring text or background moves the *other* two
/// fields only, leaving it on the AA-verified preset value until the user
/// tunes it themselves.
#[test]
fn weak_text_override_takes_precedence() {
    let picked = Color32::from_rgb(0x9A, 0x8C, 0x70);
    for (label, dark, preset, base) in every_palette() {
        let plain = ThemeColors::new(dark, preset, &base);
        let tc = ThemeColors::new(
            dark,
            preset,
            &layered(
                &base,
                &PaletteOverrides {
                    weak_text: Some(HexColor(picked)),
                    ..Default::default()
                },
            ),
        );
        assert_eq!(tc.weak_text(), picked, "{label}");

        let neighbours = ThemeColors::new(
            dark,
            preset,
            &layered(
                &base,
                &PaletteOverrides {
                    background: Some(HexColor(Color32::from_rgb(10, 20, 30))),
                    text: Some(HexColor(Color32::from_rgb(200, 210, 220))),
                    ..Default::default()
                },
            ),
        );
        assert_eq!(
            neighbours.weak_text(),
            plain.weak_text(),
            "{label}: weak_text followed another field's override"
        );
    }
}

/// Button captions and emphasised text stay on their defaults until the
/// user customises Text: [`default_button_text`], and egui's own value
/// for emphasis, read from `Visuals` so it keeps tracking egui.
#[test]
fn button_and_strong_text_keep_their_defaults_when_unset() {
    for preset in [
        ColorPreset::Default,
        ColorPreset::HighContrast,
        ColorPreset::ColorblindSafe,
    ] {
        for dark in [true, false] {
            let tc = ThemeColors::new(dark, preset, &PaletteOverrides::default());
            let stock = egui_visuals(dark);
            assert_eq!(
                tc.button_text(),
                default_button_text(dark),
                "{preset:?} dark={dark}: button captions left the default"
            );
            assert_eq!(
                tc.strong_text(),
                stock.widgets.active.fg_stroke.color,
                "{preset:?} dark={dark}: strong text left egui's value"
            );
        }
    }
}

/// Once Text is customised, captions are that colour and emphasised text
/// is derived from it — brighter in dark mode, darker in light, and still
/// the same hue. The second half is what `STRONG_TEXT_LIFT` is for: at 0.8
/// a saturated red (255,60,60) emphasised to (255,216,216), a pink no one
/// could tell from white, so the derivation has to keep most of the
/// channel spread it started with. Another field's override does not pull
/// either colour off egui's value.
#[test]
fn strong_text_derives_from_text_override() {
    /// Distance between the brightest and dimmest channel — how much of
    /// the colour is hue rather than brightness.
    fn spread(c: Color32) -> i32 {
        let [r, g, b, _] = c.to_array();
        i32::from(r.max(g).max(b)) - i32::from(r.min(g).min(b))
    }

    for picked in [
        Color32::from_rgb(0x8A, 0xC0, 0xE0),
        Color32::from_rgb(255, 60, 60),
    ] {
        for dark in [true, false] {
            let overrides = PaletteOverrides {
                text: Some(HexColor(picked)),
                ..Default::default()
            };
            let tc = ThemeColors::new(dark, ColorPreset::Default, &overrides);
            assert_eq!(tc.button_text(), picked, "dark={dark}");
            let strong = tc.strong_text();
            assert_ne!(strong, picked, "dark={dark}: strong text is not emphasised");
            let (ls, lp) = (luminance(strong), luminance(picked));
            if dark {
                assert!(
                    ls > lp,
                    "dark: strong text {strong:?} is not brighter than {picked:?}"
                );
            } else {
                assert!(
                    ls < lp,
                    "light: strong text {strong:?} is not darker than {picked:?}"
                );
            }
            assert!(
                spread(strong) * 2 >= spread(picked),
                "dark={dark}: strong text {strong:?} keeps only {} of {picked:?}'s {} channel spread — the hue has washed out",
                spread(strong),
                spread(picked)
            );
        }
    }

    for dark in [true, false] {
        let elsewhere = PaletteOverrides {
            background: Some(HexColor(Color32::from_rgb(10, 20, 30))),
            ..Default::default()
        };
        let tc = ThemeColors::new(dark, ColorPreset::Default, &elsewhere);
        let stock = egui_visuals(dark);
        assert_eq!(
            tc.button_text(),
            default_button_text(dark),
            "dark={dark}: a background override moved the button caption"
        );
        assert_eq!(
            tc.strong_text(),
            stock.widgets.active.fg_stroke.color,
            "dark={dark}: a background override moved the strong text"
        );
    }
}

/// Presets that pin no border keep the grey egui ships for separators.
/// Compared against `Visuals`, never a literal, so the fallback keeps
/// tracking whatever egui ships.
#[test]
fn border_tracks_egui_when_unset() {
    for preset in [ColorPreset::Default, ColorPreset::ColorblindSafe] {
        for dark in [true, false] {
            let tc = ThemeColors::new(dark, preset, &PaletteOverrides::default());
            assert_eq!(
                tc.border(),
                egui_visuals(dark).widgets.noninteractive.bg_stroke.color,
                "{preset:?} dark={dark}: border left egui's value"
            );
            assert!(
                !tc.border_pinned(),
                "{preset:?} dark={dark}: border reported as pinned"
            );
        }
    }
}

/// The reason the field exists: borders are a graphical element, so
/// `.claude/rules/gui.md` asks for 3:1 — against the panel they separate
/// and against the plot area they outline. Every palette that pins one is
/// held to it: High Contrast and the named themes. Default and
/// Colorblind defer to egui, whose grey is deliberately faint.
#[test]
fn a_pinned_border_meets_graphical_contrast() {
    for (label, dark, preset, base) in every_palette() {
        let tc = ThemeColors::new(dark, preset, &base);
        if !tc.border_pinned() {
            continue;
        }
        let border = tc.border();
        for (name, ground) in [
            ("panel background", tc.background()),
            ("plot background", tc.plot_background()),
        ] {
            let ratio = contrast(border, ground);
            assert!(
                ratio >= 3.0,
                "{label}: border {border:?} on {name} {ground:?} is {ratio:.2}:1, below 3:1"
            );
        }
    }
    for dark in [true, false] {
        let tc = ThemeColors::new(
            dark,
            ColorPreset::HighContrast,
            &PaletteOverrides::default(),
        );
        assert!(
            tc.border_pinned(),
            "dark={dark}: High Contrast pins no border"
        );
    }
}

/// An override wins over both the preset's own border and egui's grey, and
/// pins the field in either case.
#[test]
fn border_override_takes_precedence() {
    let picked = Color32::from_rgb(0x30, 0x90, 0xC0);
    for (label, dark, preset, base) in every_palette() {
        let overrides = PaletteOverrides {
            border: Some(HexColor(picked)),
            ..Default::default()
        };
        let tc = ThemeColors::new(dark, preset, &layered(&base, &overrides));
        assert_eq!(tc.border(), picked, "{label}");
        assert!(tc.border_pinned(), "{label}");
    }
}

/// A user's own pick is their own responsibility, but the *derivation*
/// must not itself lose contrast: feeding each preset's own text colour in
/// as an override has to leave captions readable on the button fills and
/// headings readable on the panel. This is also the floor on
/// `STRONG_TEXT_LIFT`, which trades emphasis for hue: lower it far enough
/// and the emphasised captions stop separating from the fills below them.
#[test]
fn overridden_text_meets_aa_on_button_fill() {
    for (label, dark, preset, base) in every_palette() {
        let plain = ThemeColors::new(dark, preset, &base);
        let overrides = PaletteOverrides {
            text: Some(HexColor(plain.text())),
            ..Default::default()
        };
        let tc = ThemeColors::new(dark, preset, &layered(&base, &overrides));
        let (hover, active) = tc.button_hover_active();

        for (name, fg, ground) in [
            (
                "button caption on the button fill",
                tc.button_text(),
                tc.button(),
            ),
            ("button caption on the hover fill", tc.button_text(), hover),
            ("hovered caption on the hover fill", tc.strong_text(), hover),
            // The pressed fill is only a momentary state, and light
            // mode drops it 65 per channel — the darkest ground a
            // caption lands on. It clears the full 4.5:1 anyway
            // (5.36:1 at the worst preset), so it is held to the text
            // bar rather than the 3:1 graphical one.
            (
                "pressed caption on the pressed fill",
                tc.strong_text(),
                active,
            ),
            ("heading on the panel", tc.strong_text(), tc.background()),
            ("heading on the frame", tc.strong_text(), tc.frame()),
        ] {
            let ratio = contrast(fg, ground);
            assert!(
                ratio >= 4.5,
                "{label}: {name} {fg:?} on {ground:?} is {ratio:.2}:1, below WCAG AA 4.5:1"
            );
        }
    }
}

#[test]
fn plot_colors_resolve() {
    let tc = ThemeColors::new(true, ColorPreset::Default, &PaletteOverrides::default());
    assert_eq!(tc.plot_background(), Color32::from_gray(10));
    assert_eq!(tc.graph_crosshair(), Color32::from_gray(200));

    let overrides = PaletteOverrides {
        plot_background: Some(HexColor(Color32::from_rgb(20, 20, 40))),
        graph_crosshair: Some(HexColor(Color32::from_rgb(255, 255, 0))),
        ..Default::default()
    };

    let tc = ThemeColors::new(true, ColorPreset::Default, &overrides);
    assert_eq!(tc.plot_background(), Color32::from_rgb(20, 20, 40));
    assert_eq!(tc.graph_crosshair(), Color32::from_rgb(255, 255, 0));
}
