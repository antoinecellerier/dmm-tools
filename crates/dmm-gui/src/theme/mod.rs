use eframe::egui::{self, Color32};

pub(crate) mod links;
pub(crate) mod named;
mod presets;

use crate::settings::{ColorPreset, HexColor, PaletteOverrides};
use dmm_shared::l10n::Localizer;
use dmm_shared::tr;
use presets::{ColorPair, PresetColors, preset_colors};
use std::borrow::Cow;

/// One user-customisable colour in the palette.
///
/// Replaces the `&str` keys that four parallel lists matched on — the
/// effective-colour lookup, the tooltip table, the settings-panel label and
/// the `PaletteOverrides` field passed alongside it. A typo produced a
/// transparent swatch with a generic tooltip at runtime; now the compiler
/// catches it, and a new colour can't be half-added.
///
/// CLAUDE.md: "Prefer enums over string-typed status/state values."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PaletteField {
    Background,
    Frame,
    Text,
    Reading,
    WeakText,
    Heading,
    Button,
    Border,
    Accent,
    GraphLine,
    GraphGap,
    GraphMean,
    GraphRef,
    GraphCrossing,
    GraphCursor,
    GraphEnvelope,
    GraphOverlay1,
    GraphOverlay2,
    GraphOverlay3,
    PlotBackground,
    GraphCrosshair,
    GraphMarker,
    StatusOk,
    StatusWarning,
    StatusError,
    StatusInactive,
    MinimapViewport,
}

impl PaletteField {
    /// Every field, in settings-panel order.
    pub(crate) const ALL: &'static [PaletteField] = &[
        PaletteField::Background,
        PaletteField::Frame,
        PaletteField::Text,
        PaletteField::Reading,
        PaletteField::WeakText,
        PaletteField::Heading,
        PaletteField::Button,
        PaletteField::Border,
        PaletteField::Accent,
        PaletteField::GraphLine,
        PaletteField::GraphGap,
        PaletteField::GraphMean,
        PaletteField::GraphRef,
        PaletteField::GraphCrossing,
        PaletteField::GraphCursor,
        PaletteField::GraphEnvelope,
        PaletteField::GraphOverlay1,
        PaletteField::GraphOverlay2,
        PaletteField::GraphOverlay3,
        PaletteField::PlotBackground,
        PaletteField::GraphCrosshair,
        PaletteField::GraphMarker,
        PaletteField::StatusOk,
        PaletteField::StatusWarning,
        PaletteField::StatusError,
        PaletteField::StatusInactive,
        PaletteField::MinimapViewport,
    ];

    /// Short label shown next to the swatch.
    pub(crate) fn label(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Self::Background => tr!(l10n, "colors-swatch-background"),
            Self::Frame => tr!(l10n, "colors-swatch-frame"),
            Self::Text => tr!(l10n, "colors-swatch-text"),
            Self::Reading => tr!(l10n, "colors-swatch-reading"),
            Self::WeakText => tr!(l10n, "colors-swatch-weak-text"),
            Self::Heading => tr!(l10n, "colors-swatch-heading"),
            Self::Button => tr!(l10n, "colors-swatch-button"),
            Self::Border => tr!(l10n, "colors-swatch-border"),
            Self::Accent => tr!(l10n, "colors-swatch-accent"),
            Self::GraphLine => tr!(l10n, "colors-swatch-data-line"),
            Self::GraphGap => tr!(l10n, "colors-swatch-gap"),
            Self::GraphMean => tr!(l10n, "colors-swatch-mean"),
            Self::GraphRef => tr!(l10n, "colors-swatch-ref"),
            Self::GraphCrossing => tr!(l10n, "colors-swatch-crossing"),
            Self::GraphCursor => tr!(l10n, "colors-swatch-cursor"),
            Self::GraphEnvelope => tr!(l10n, "colors-swatch-envelope"),
            Self::GraphOverlay1 => tr!(l10n, "colors-swatch-overlay-1"),
            Self::GraphOverlay2 => tr!(l10n, "colors-swatch-overlay-2"),
            Self::GraphOverlay3 => tr!(l10n, "colors-swatch-overlay-3"),
            Self::PlotBackground => tr!(l10n, "colors-swatch-plot-background"),
            Self::GraphCrosshair => tr!(l10n, "colors-swatch-crosshair"),
            Self::GraphMarker => tr!(l10n, "colors-swatch-marker"),
            Self::StatusOk => tr!(l10n, "colors-swatch-connected"),
            Self::StatusWarning => tr!(l10n, "colors-swatch-warning"),
            Self::StatusError => tr!(l10n, "colors-swatch-error"),
            Self::StatusInactive => tr!(l10n, "colors-swatch-inactive"),
            Self::MinimapViewport => tr!(l10n, "colors-swatch-viewport"),
        }
    }

    /// Hover text for the swatch.
    pub(crate) fn tooltip(self, l10n: &Localizer) -> Cow<'_, str> {
        match self {
            Self::Background => tr!(l10n, "colors-swatch-background.hover"),
            Self::Frame => tr!(l10n, "colors-swatch-frame.hover"),
            Self::Text => tr!(l10n, "colors-swatch-text.hover"),
            Self::Reading => tr!(l10n, "colors-swatch-reading.hover"),
            Self::WeakText => tr!(l10n, "colors-swatch-weak-text.hover"),
            Self::Heading => tr!(l10n, "colors-swatch-heading.hover"),
            Self::Button => tr!(l10n, "colors-swatch-button.hover"),
            Self::Border => tr!(l10n, "colors-swatch-border.hover"),
            Self::Accent => tr!(l10n, "colors-swatch-accent.hover"),
            Self::GraphLine => tr!(l10n, "colors-swatch-data-line.hover"),
            Self::GraphGap => tr!(l10n, "colors-swatch-gap.hover"),
            Self::GraphMean => tr!(l10n, "colors-swatch-mean.hover"),
            Self::GraphRef => tr!(l10n, "colors-swatch-ref.hover"),
            Self::GraphCrossing => tr!(l10n, "colors-swatch-crossing.hover"),
            Self::GraphCursor => tr!(l10n, "colors-swatch-cursor.hover"),
            Self::GraphEnvelope => tr!(l10n, "colors-swatch-envelope.hover"),
            Self::GraphOverlay1 => tr!(l10n, "colors-swatch-overlay-1.hover"),
            Self::GraphOverlay2 => tr!(l10n, "colors-swatch-overlay-2.hover"),
            Self::GraphOverlay3 => tr!(l10n, "colors-swatch-overlay-3.hover"),
            Self::PlotBackground => tr!(l10n, "colors-swatch-plot-background.hover"),
            Self::GraphCrosshair => tr!(l10n, "colors-swatch-crosshair.hover"),
            Self::GraphMarker => tr!(l10n, "colors-swatch-marker.hover"),
            Self::StatusOk => tr!(l10n, "colors-swatch-connected.hover"),
            Self::StatusWarning => tr!(l10n, "colors-swatch-warning.hover"),
            Self::StatusError => tr!(l10n, "colors-swatch-error.hover"),
            Self::StatusInactive => tr!(l10n, "colors-swatch-inactive.hover"),
            Self::MinimapViewport => tr!(l10n, "colors-swatch-viewport.hover"),
        }
    }

    /// The override slot for this field.
    ///
    /// Pairing the field with its slot here means a call site can't ask for
    /// one colour and write to another's override.
    pub(crate) fn override_slot(self, o: &mut PaletteOverrides) -> &mut Option<HexColor> {
        match self {
            Self::Background => &mut o.background,
            Self::Frame => &mut o.frame,
            Self::Text => &mut o.text,
            Self::Reading => &mut o.reading,
            Self::WeakText => &mut o.weak_text,
            Self::Heading => &mut o.heading,
            Self::Button => &mut o.button,
            Self::Border => &mut o.border,
            Self::Accent => &mut o.accent,
            Self::GraphLine => &mut o.graph_line,
            Self::GraphGap => &mut o.graph_gap,
            Self::GraphMean => &mut o.graph_mean,
            Self::GraphRef => &mut o.graph_ref,
            Self::GraphCrossing => &mut o.graph_crossing,
            Self::GraphCursor => &mut o.graph_cursor,
            Self::GraphEnvelope => &mut o.graph_envelope,
            Self::GraphOverlay1 => &mut o.graph_overlay_1,
            Self::GraphOverlay2 => &mut o.graph_overlay_2,
            Self::GraphOverlay3 => &mut o.graph_overlay_3,
            Self::PlotBackground => &mut o.plot_background,
            Self::GraphCrosshair => &mut o.graph_crosshair,
            Self::GraphMarker => &mut o.graph_marker,
            Self::StatusOk => &mut o.status_ok,
            Self::StatusWarning => &mut o.status_warning,
            Self::StatusError => &mut o.status_error,
            Self::StatusInactive => &mut o.status_inactive,
            Self::MinimapViewport => &mut o.minimap_viewport,
        }
    }
}

/// The `Visuals` egui itself ships for a mode.
///
/// Colours the app leaves on egui's values read their fallback from here
/// rather than from a copied literal, so they keep tracking whatever egui
/// ships across upgrades instead of freezing at the value of the day.
pub(crate) fn egui_visuals(dark: bool) -> egui::Visuals {
    egui::Theme::from_dark_mode(dark).default_visuals()
}

/// The caption a button gets when the user has set no text colour: egui's,
/// except dark mode keeps the gray(180) egui used before 0.37 brightened it
/// to gray(215), so it still matches the Default palette's labels.
pub(crate) fn default_button_text(dark: bool) -> Color32 {
    if dark {
        Color32::from_gray(180)
    } else {
        egui_visuals(dark).widgets.inactive.fg_stroke.color
    }
}

/// WCAG 2.1 relative luminance of an sRGB colour.
fn luminance(c: Color32) -> f64 {
    fn lin(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG 2.1 contrast ratio between two colours (1.0..=21.0).
///
/// The palette's own contrast assertions live in this module's tests; this is
/// the same function, out of `#[cfg(test)]` because [`crate::a11y`] picks the
/// more visible of two candidate focus-ring colours at runtime.
pub(crate) fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// `color` for text on `ground` when it reads there at AA's 4.5:1, else
/// `None` for the caller's plain text colour: a series colour picked for a
/// line, or set by the user, isn't always fit for text.
pub(crate) fn legible_on(color: Color32, ground: Color32) -> Option<Color32> {
    (contrast(color, ground) >= 4.5).then_some(color)
}

/// How far [`ThemeColors::strong_text`] pushes a customised text colour
/// towards white (dark mode) or black (light) to emphasise it.
///
/// The lift has to buy visible emphasis without eating the hue, and those two
/// pull against each other: the fraction that survives is `1 - LIFT`, so 0.8
/// left a fifth of it. A saturated red (255,60,60) came out (255,216,216) —
/// a pale pink indistinguishable from white, which is what every `.strong()`
/// heading, the device name and the What's New window's bold runs turned into.
/// 0.4 keeps 60% of the spread — (255,138,138), still plainly the red the user
/// picked — and still separates from the body text (grey 180 → 210,
/// 80 → 48 light). It is deliberately a smaller step than egui's own
/// 180 → 255 / 60 → 0: egui moves between two greys, where hue cannot be lost.
const STRONG_TEXT_LIFT: f32 = 0.4;

/// `top`'s colours over `base`'s: every field `top` sets wins.
pub(crate) fn layered(base: &PaletteOverrides, top: &PaletteOverrides) -> PaletteOverrides {
    let mut out = *base;
    let mut top = *top;
    for &field in PaletteField::ALL {
        if let Some(c) = *field.override_slot(&mut top) {
            *field.override_slot(&mut out) = Some(c);
        }
    }
    out
}

// ── ThemeColors ─────────────────────────────────────────────────────────────

/// Theme-aware color palette. Resolves colors from: override → preset → default.
/// All preset colors have dark and light variants chosen for WCAG AA contrast
/// on their respective backgrounds.
#[derive(Clone, Copy)]
pub(crate) struct ThemeColors {
    dark: bool,
    kind: ColorPreset,
    preset: &'static PresetColors,
    overrides: PaletteOverrides,
}

impl ThemeColors {
    pub(crate) fn new(dark: bool, preset: ColorPreset, overrides: &PaletteOverrides) -> Self {
        Self {
            dark,
            kind: preset,
            preset: preset_colors(preset),
            overrides: *overrides,
        }
    }

    /// Whether this is a dark-mode palette.
    pub(crate) fn is_dark(&self) -> bool {
        self.dark
    }

    /// The preset under the overrides.
    pub(crate) fn preset(&self) -> ColorPreset {
        self.kind
    }

    /// The overrides this palette resolves first: the user's own, or a named
    /// theme's colours with the user's tweaks over them. Whether a field is
    /// set here is what decides if the chrome egui draws for it follows the
    /// palette or keeps egui's own value.
    pub(crate) fn overrides(&self) -> &PaletteOverrides {
        &self.overrides
    }

    /// Resolve a color: override wins, then preset default.
    fn resolve(&self, over: Option<HexColor>, pair: &ColorPair) -> Color32 {
        if let Some(h) = over {
            h.0
        } else {
            pair.pick(self.dark)
        }
    }

    // -- UI chrome --

    /// Panel/window background.
    pub(crate) fn background(&self) -> Color32 {
        self.resolve(self.overrides.background, &self.preset.background)
    }

    /// The top bar's and the wide layout's reading panel's fill: a second
    /// surface, so the window reads as a frame around the graph rather than
    /// one flat sheet. No preset sets it; unset it is the background, and the
    /// window is the single surface it has always been.
    pub(crate) fn frame(&self) -> Color32 {
        self.overrides
            .frame
            .map_or_else(|| self.background(), |h| h.0)
    }

    /// Primary text color for labels and values.
    pub(crate) fn text(&self) -> Color32 {
        self.resolve(self.overrides.text, &self.preset.text)
    }

    /// The reading and the sub-value readings: what the window is for, so a
    /// theme may set it apart from the labels around it. No preset sets it;
    /// unset it is the text colour, as it always was. An overload still draws
    /// in the error colour.
    pub(crate) fn reading(&self) -> Color32 {
        self.overrides.reading.map_or_else(|| self.text(), |h| h.0)
    }

    /// Secondary text: hint captions, the mode line, sub-value labels and
    /// timestamps, toolbar group captions.
    ///
    /// The preset value is pinned per preset rather than derived from `text`,
    /// so that each preset's default clears WCAG AA on that preset's
    /// backgrounds; egui's own derivation — the text colour at 60% alpha —
    /// lands ~3.8:1 against the Default preset's dark panel and ~2.9:1 against
    /// its light one. An override wins over it like any other field: a user
    /// who recolours the background can re-tune the secondary text to match,
    /// and then owns its contrast.
    pub(crate) fn weak_text(&self) -> Color32 {
        self.resolve(self.overrides.weak_text, &self.preset.weak_text)
    }

    /// Panel headings: Specifications, Statistics and Visible. No preset sets
    /// it; unset it is the weak text colour the headings have always had.
    pub(crate) fn heading(&self) -> Color32 {
        self.overrides
            .heading
            .map_or_else(|| self.weak_text(), |h| h.0)
    }

    /// Caption colour of buttons and of an open combo box
    /// (`widgets.inactive`/`open.fg_stroke`).
    ///
    /// No override slot and no `PaletteField`, like `button_hover_active`: it
    /// follows the text colour, but only once the user has actually customised
    /// it. Left alone it returns [`default_button_text`] (light captions stay
    /// egui's gray(60), not the palette's gray(80) label text).
    pub(crate) fn button_text(&self) -> Color32 {
        if self.overrides.text.is_some() {
            self.text()
        } else {
            default_button_text(self.dark)
        }
    }

    /// Emphasised text: `.strong()` (the device name, the help modal's
    /// section headings) and the caption of a hovered or pressed widget
    /// (`widgets.hovered`/`active.fg_stroke`).
    ///
    /// A customised text colour drives it, pushed [`STRONG_TEXT_LIFT`] of the
    /// way to white in dark mode and to black in light — far enough to read as
    /// emphasis, near enough that a saturated text colour keeps its hue rather
    /// than washing out. Unset it is egui's value, read from `Visuals` for the
    /// same reason as [`ThemeColors::button_text`].
    pub(crate) fn strong_text(&self) -> Color32 {
        if self.overrides.text.is_some() {
            let pole = if self.dark {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            self.text().lerp_to_gamma(pole, STRONG_TEXT_LIFT)
        } else {
            egui_visuals(self.dark).widgets.active.fg_stroke.color
        }
    }

    /// Button/widget fill color.
    pub(crate) fn button(&self) -> Color32 {
        self.resolve(self.overrides.button, &self.preset.button)
    }

    /// Separators, panel edges, window and popup frames, the toolbar group
    /// boxes and the plot outline
    /// (`widgets.noninteractive`/`open.bg_stroke` and `window_stroke`).
    ///
    /// The preset colour is an `Option`, unlike every other field: Default and
    /// Colorblind leave it `None`, where the border keeps the grey egui itself
    /// ships. That value is read from `Visuals` rather than copied in as a
    /// literal, so it keeps tracking egui across upgrades instead of freezing
    /// at the grey of the day — and a decorative border is one of the few
    /// places where egui's own restraint is the right default. Only High
    /// Contrast pins a colour.
    pub(crate) fn border(&self) -> Color32 {
        match (self.overrides.border, &self.preset.border) {
            (Some(h), _) => h.0,
            (None, Some(pair)) => pair.pick(self.dark),
            (None, None) => {
                egui_visuals(self.dark)
                    .widgets
                    .noninteractive
                    .bg_stroke
                    .color
            }
        }
    }

    /// Whether the palette pins the border rather than deferring to egui.
    ///
    /// The strokes egui emphasises a hovered or pressed widget with follow the
    /// palette only once it has a border of its own to follow; left on egui's
    /// grey they keep egui's own emphasis.
    pub(crate) fn border_pinned(&self) -> bool {
        self.overrides.border.is_some() || self.preset.border.is_some()
    }

    /// Derive hover/active button states from the base button color.
    pub(crate) fn button_hover_active(&self) -> (Color32, Color32) {
        let base = self.button();
        let [r, g, b, a] = base.to_array();
        let adj = |c: u8, d: i16| (c as i16 + d).clamp(0, 255) as u8;
        if self.dark {
            // hover: lighter, active: slightly darker
            (
                Color32::from_rgba_premultiplied(adj(r, 10), adj(g, 10), adj(b, 10), a),
                Color32::from_rgba_premultiplied(adj(r, -5), adj(g, -5), adj(b, -5), a),
            )
        } else {
            // hover: slightly darker, active: much darker
            (
                Color32::from_rgba_premultiplied(adj(r, -10), adj(g, -10), adj(b, -10), a),
                Color32::from_rgba_premultiplied(adj(r, -65), adj(g, -65), adj(b, -65), a),
            )
        }
    }

    // -- Status indicators --

    /// Connected, live, success.
    pub(crate) fn status_ok(&self) -> Color32 {
        self.resolve(self.overrides.status_ok, &self.preset.status_ok)
    }

    /// Warnings, reconnecting, paused.
    pub(crate) fn status_warning(&self) -> Color32 {
        self.resolve(self.overrides.status_warning, &self.preset.status_warning)
    }

    /// Errors, toast failures.
    pub(crate) fn status_error(&self) -> Color32 {
        self.resolve(self.overrides.status_error, &self.preset.status_error)
    }

    /// Disconnected/muted state.
    pub(crate) fn status_inactive(&self) -> Color32 {
        self.resolve(self.overrides.status_inactive, &self.preset.status_inactive)
    }

    /// Active flags, cursors, viewport indicators.
    pub(crate) fn accent(&self) -> Color32 {
        self.resolve(self.overrides.accent, &self.preset.accent)
    }

    // -- Graph colors --

    /// Main data line.
    pub(crate) fn graph_line(&self) -> Color32 {
        self.resolve(self.overrides.graph_line, &self.preset.graph_line)
    }

    /// Gap indicator lines.
    pub(crate) fn graph_gap(&self) -> Color32 {
        self.resolve(self.overrides.graph_gap, &self.preset.graph_gap)
    }

    /// Mean overlay line.
    pub(crate) fn graph_mean(&self) -> Color32 {
        self.resolve(self.overrides.graph_mean, &self.preset.graph_mean)
    }

    /// Reference line overlay.
    pub(crate) fn graph_ref(&self) -> Color32 {
        self.resolve(self.overrides.graph_ref, &self.preset.graph_ref)
    }

    /// Trigger crossing markers.
    pub(crate) fn graph_crossing(&self) -> Color32 {
        self.resolve(self.overrides.graph_crossing, &self.preset.graph_crossing)
    }

    /// Cursor lines and labels.
    pub(crate) fn graph_cursor(&self) -> Color32 {
        self.resolve(self.overrides.graph_cursor, &self.preset.graph_cursor)
    }

    /// Cursor dimmed variant — derives from graph_cursor() with reduced alpha.
    pub(crate) fn graph_cursor_dim(&self) -> Color32 {
        let base = self.graph_cursor();
        let [r, g, b, _] = base.to_array();
        if self.dark {
            Color32::from_rgba_premultiplied(r, g, b, 80)
        } else {
            base
        }
    }

    /// Cursor delta readout (ΔT/ΔV text) — derives from graph_cursor().
    pub(crate) fn graph_cursor_delta(&self) -> Color32 {
        self.graph_cursor()
    }

    /// Plot area background fill.
    pub(crate) fn plot_background(&self) -> Color32 {
        self.resolve(self.overrides.plot_background, &self.preset.plot_background)
    }

    /// Plot crosshair / pointer tracking lines.
    pub(crate) fn graph_crosshair(&self) -> Color32 {
        self.resolve(self.overrides.graph_crosshair, &self.preset.graph_crosshair)
    }

    /// Markers: their lines and flags on the graph, ticks on the minimap,
    /// and numbers in the Markers list.
    pub(crate) fn graph_marker(&self) -> Color32 {
        self.resolve(self.overrides.graph_marker, &self.preset.graph_marker)
    }

    /// Min/max envelope lines.
    pub(crate) fn graph_envelope(&self) -> Color32 {
        self.resolve(self.overrides.graph_envelope, &self.preset.graph_envelope)
    }

    /// Line colour of the `k`-th sub-value drawn beside the plotted series.
    ///
    /// Three colours cycle: the graph draws at most four overlays, and the
    /// fourth is told apart by its line style (the non-colour cue every
    /// overlay carries anyway) rather than by a fourth hue that would have to
    /// stay distinct from the other three in all six preset/theme
    /// combinations.
    pub(crate) fn graph_overlay(&self, k: usize) -> Color32 {
        match k % 3 {
            0 => self.resolve(self.overrides.graph_overlay_1, &self.preset.graph_overlay_1),
            1 => self.resolve(self.overrides.graph_overlay_2, &self.preset.graph_overlay_2),
            _ => self.resolve(self.overrides.graph_overlay_3, &self.preset.graph_overlay_3),
        }
    }

    /// Border of an overload band — derives from status_error().
    ///
    /// Overload is the meter reporting a condition, not an absence of data, so
    /// it is drawn as a filled band rather than the dashed gap markers. Using
    /// the error colour ties it to the same signal the reading itself turns
    /// when the meter goes over range.
    pub(crate) fn graph_overload(&self) -> Color32 {
        self.status_error()
    }

    /// Fill of an overload band — derives from status_error(), heavily
    /// transparent so the grid and axis labels stay readable through it.
    ///
    /// `gamma_multiply` rather than the `from_rgba_premultiplied` idiom used
    /// by the other derived colours here: `Color32` is premultiplied, so
    /// pairing full-brightness RGB with a low alpha composites as an additive
    /// glow instead of a faint tint. `gamma_multiply` scales the colour and
    /// the alpha together, which is what a tint actually is.
    pub(crate) fn graph_overload_fill(&self) -> Color32 {
        // Light backgrounds need less: the same factor reads much stronger
        // against white than against the near-black plot area.
        let factor = if self.dark { 0.22 } else { 0.15 };
        self.graph_overload().gamma_multiply(factor)
    }

    /// Minimap data line — derives from graph_line() with semi-transparency.
    pub(crate) fn minimap_line(&self) -> Color32 {
        let base = self.graph_line();
        let [r, g, b, _] = base.to_array();
        let alpha = if self.dark { 200 } else { 220 };
        Color32::from_rgba_premultiplied(r, g, b, alpha)
    }

    /// Minimap viewport bracket indicator.
    pub(crate) fn minimap_viewport(&self) -> Color32 {
        self.resolve(
            self.overrides.minimap_viewport,
            &self.preset.minimap_viewport,
        )
    }

    /// Recording buffer full warning — derives from status_warning().
    pub(crate) fn recording_full_warning(&self) -> Color32 {
        self.status_warning()
    }

    /// Return the effective color for a given field, for use in the settings UI.
    /// Exhaustive: there is no fallback arm, so adding a `PaletteField`
    /// without wiring it here is a compile error rather than a swatch that
    /// silently renders transparent.
    pub(crate) fn effective_color(&self, field: PaletteField) -> Color32 {
        match field {
            PaletteField::Background => self.background(),
            PaletteField::Frame => self.frame(),
            PaletteField::Text => self.text(),
            PaletteField::Reading => self.reading(),
            PaletteField::WeakText => self.weak_text(),
            PaletteField::Heading => self.heading(),
            PaletteField::Button => self.button(),
            PaletteField::Border => self.border(),
            PaletteField::Accent => self.accent(),
            PaletteField::GraphLine => self.graph_line(),
            PaletteField::GraphGap => self.graph_gap(),
            PaletteField::GraphMean => self.graph_mean(),
            PaletteField::GraphRef => self.graph_ref(),
            PaletteField::GraphCrossing => self.graph_crossing(),
            PaletteField::GraphCursor => self.graph_cursor(),
            PaletteField::GraphEnvelope => self.graph_envelope(),
            PaletteField::GraphOverlay1 => self.graph_overlay(0),
            PaletteField::GraphOverlay2 => self.graph_overlay(1),
            PaletteField::GraphOverlay3 => self.graph_overlay(2),
            PaletteField::PlotBackground => self.plot_background(),
            PaletteField::GraphCrosshair => self.graph_crosshair(),
            PaletteField::GraphMarker => self.graph_marker(),
            PaletteField::StatusOk => self.status_ok(),
            PaletteField::StatusWarning => self.status_warning(),
            PaletteField::StatusError => self.status_error(),
            PaletteField::StatusInactive => self.status_inactive(),
            PaletteField::MinimapViewport => self.minimap_viewport(),
        }
    }
}

#[cfg(test)]
mod tests;
