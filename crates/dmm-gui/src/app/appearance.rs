//! Look and feel of the window itself: the bundled font chain and text
//! styles, the theme and colour overrides applied to egui's `Visuals`, the
//! zoom levels, and the always-on-top / decoration viewport commands.

use eframe::egui;

use super::App;
use crate::settings::{Density, ThemeMode};

/// Memo key for [`App::apply_color_overrides`]: every colour it pins into
/// egui's `Visuals`, plus whether the palette pins a Border and a selection
/// colour and whether Background and Button are overridden.
///
/// Those four are not implied by the colours: they decide whether the open
/// combo box, the hover/press border strokes, the selection fill and the
/// scrollbar trough follow the palette or keep egui's own values, and a user
/// may override a field to the value it already had. Border and selection are
/// carried as `Option`s rather than a colour and a flag each; `None` means
/// egui's own value, which depends only on the mode, and a mode change clears
/// the memo outright. Text needs no such flag — the caption colours already
/// carry the fallback, since they resolve to egui's own values when Text is
/// not overridden.
///
/// A struct rather than the tuple this used to be: the tuple had reached the
/// twelve-element ceiling `PartialEq` is implemented up to, and named fields
/// make a mismatch between the key and what the function actually assigns
/// findable.
#[derive(PartialEq, Clone, Copy)]
pub(super) struct UiColorKey {
    background: egui::Color32,
    text: egui::Color32,
    weak_text: egui::Color32,
    button: egui::Color32,
    /// `None` while the border is egui's own grey.
    border: Option<egui::Color32>,
    /// `None` while the selection is egui's own blue.
    selection: Option<egui::Color32>,
    plot_background: egui::Color32,
    warning: egui::Color32,
    error: egui::Color32,
    button_text: egui::Color32,
    strong_text: egui::Color32,
    background_overridden: bool,
    button_overridden: bool,
}

/// Size of `TextStyle::Small`, in points before zoom.
///
/// egui ships 9 pt, under the 11 pt floor (`docs/ux-design.md`, "11 pt
/// floor"). `.small()` is used across the app for real content — status
/// line, hint captions, toolbar captions, the LIVE button — so the style is
/// raised once here rather than at ~20 call sites. `apply_zoom` scales on
/// top of this.
pub(super) const SMALL_TEXT_SIZE: f32 = 11.0;

/// Button padding and row height, as egui had them before 0.37 doubled the
/// padding: the meter's buttons stay four to a line in the side panel and
/// the graph toolbar fits a narrow window.
const BUTTON_PADDING: egui::Vec2 = egui::vec2(4.0, 1.0);
pub(crate) const ROW_HEIGHT: f32 = 18.0;

/// The gap between rows, as egui had it before 0.38 raised it to 4: a point
/// on every line of the reading column adds up to a few lines.
const ROW_GAP: f32 = 3.0;

/// The height egui first measures a popup in, past any window: each popup
/// caps itself, the **Device** list at the room below its button.
const POPUP_MEASURE_HEIGHT: f32 = 4000.0;

/// Widget corners as egui drew them before 0.37 rounded them to 6 pt.
fn compact_corners(visuals: &mut egui::Visuals) {
    let w = &mut visuals.widgets;
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = egui::CornerRadius::same(2);
    }
    w.hovered.corner_radius = egui::CornerRadius::same(3);
}

/// Touch targets, in native points: dp on Android, the desktop's logical
/// pixels. `install_styles` divides them by the zoom factor, so a finger's
/// target keeps its size whatever Zoom sets the text to.
const TOUCH_CONTROL: f32 = 28.0;
const TOUCH_GAP: f32 = 6.0;
/// Between a split button's halves, which touch under Compact.
const TOUCH_SPLIT: f32 = 4.0;
const TOUCH_PADDING_X: f32 = 8.0;
const TOUCH_CHECKBOX: f32 = 20.0;
/// How far either side of a thin drag handle (a divider, a bracket, a line)
/// a finger still takes it.
const TOUCH_GRAB: f32 = 12.0;
/// How far a finger may drift and still tap; Android's own slop is 8 dp,
/// egui's 6 pt is tuned for a mouse.
const TOUCH_CLICK_DIST: f32 = 10.0;
/// Height of a line of 13 pt button text, which the padding pads out to the
/// control height.
const BUTTON_TEXT_ROW: f32 = 15.0;

/// The sizes a density gives the controls that egui's `Style` has no field
/// for: glyph-only buttons, the gaps rows set for themselves, drag handles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sizing {
    /// Height every control reaches, in points.
    pub(crate) control: f32,
    /// Least gap between neighbouring controls, in points.
    gap: f32,
    /// Least reach either side of a thin drag handle, in points.
    grab: f32,
    /// Least gap between a split button's halves, in points.
    split: f32,
    pub(crate) touch: bool,
}

impl Sizing {
    /// How much larger the controls are than at the Compact density.
    pub(crate) fn scale(self) -> f32 {
        self.control / ROW_HEIGHT
    }

    const COMPACT: Self = Self {
        control: ROW_HEIGHT,
        gap: 0.0,
        grab: 0.0,
        split: 0.0,
        touch: false,
    };

    fn new(density: Density, zoom: f32) -> Self {
        match density {
            Density::Compact => Self::COMPACT,
            Density::Touch => Self {
                control: (TOUCH_CONTROL / zoom).max(ROW_HEIGHT),
                gap: TOUCH_GAP / zoom,
                grab: TOUCH_GRAB / zoom,
                split: TOUCH_SPLIT / zoom,
                touch: true,
            },
        }
    }

    /// The sizes `install_styles` last put in force.
    pub(crate) fn of(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(sizing_id()))
            .unwrap_or(Self::COMPACT)
    }

    /// How far either side of a thin handle a press still takes it: `compact`
    /// under Compact, a finger's reach under Touch.
    pub(crate) fn grab(&self, compact: f32) -> f32 {
        compact.max(self.grab)
    }

    /// `compact`, widened to the density's least gap between a split
    /// button's halves.
    pub(crate) fn split(&self, compact: f32) -> f32 {
        compact.max(self.split)
    }

    /// `compact`, widened to the density's least gap.
    pub(crate) fn gap(&self, compact: f32) -> f32 {
        compact.max(self.gap)
    }

    /// Start every row `ui` lays out at the control height. egui centres a
    /// row's items against the height it has when each is placed, so a label
    /// placed before a taller control would sit at the row's top; a row that
    /// mixes captions and controls takes this before its first item.
    pub(crate) fn rows_fit_controls(ui: &mut egui::Ui) {
        let control = Self::of(ui.ctx()).control;
        let row = &mut ui.spacing_mut().interact_size.y;
        *row = row.max(control);
    }

    /// egui's menu style, which pads a menu's entries to nothing, but under
    /// Touch with the controls' height kept: a menu's rows are targets too.
    pub(crate) fn menu_style(ctx: &egui::Context) -> egui::style::StyleModifier {
        let touch = Self::of(ctx).touch;
        let padding_y = ctx.global_style().spacing.button_padding.y;
        egui::style::StyleModifier::from(move |style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            if touch {
                style.spacing.button_padding.y = padding_y;
            }
        })
    }

    /// Under Touch, whether a tap landed within `reach` of `response`'s
    /// centre (never less than the widget itself), for a small widget that
    /// keeps its Compact place on screen. The reach is an invisible target
    /// over its neighbours: call this after the last of them is placed, or
    /// they take the taps first. Hidden from screen readers, which reach the
    /// widget itself.
    pub(crate) fn tapped_around(
        ui: &egui::Ui,
        response: &egui::Response,
        reach: egui::Vec2,
    ) -> bool {
        if !Self::of(ui.ctx()).touch {
            return false;
        }
        let rect =
            egui::Rect::from_center_size(response.rect.center(), response.rect.size().max(reach));
        let around = ui.interact(rect, response.id.with("touch_reach"), egui::Sense::CLICK);
        crate::a11y::hide_from_screen_readers(ui, around.id);
        around.clicked()
    }

    /// `popup`, a menu a long press opened, placed above the finger, or
    /// beside it where there is no room above: a mouse pointer's menu drops
    /// from it, where the fingertip would cover it.
    pub(crate) fn above_the_finger(popup: egui::Popup<'_>) -> egui::Popup<'_> {
        const ABOVE: [egui::RectAlign; 4] = [
            egui::RectAlign::TOP_START,
            egui::RectAlign::TOP_END,
            egui::RectAlign::RIGHT_END,
            egui::RectAlign::LEFT_END,
        ];
        popup
            .align(ABOVE[0])
            .align_alternatives(&ABOVE)
            .gap(FINGER_GAP)
    }

    /// A glyph-only button's least size: square at the control height under
    /// Touch, egui's own sizing under Compact.
    pub(crate) fn glyph(&self) -> egui::Vec2 {
        if self.touch {
            egui::Vec2::splat(self.control)
        } else {
            egui::Vec2::ZERO
        }
    }
}

/// The gap between a finger and a menu opened above it, in points: the
/// fingertip's half.
const FINGER_GAP: f32 = 24.0;

fn sizing_id() -> egui::Id {
    egui::Id::unique("dmm-density-sizing")
}

/// Raise egui's small text style to the 11 pt floor, size the controls for
/// `density` at `zoom`, keep the compact corners, let a popup be measured as
/// tall as the window, and keep egui's theme off the native window.
///
/// Compact keeps the button spacing egui had before 0.37. Touch pads framed
/// controls out to the control height rather than raising
/// `interact_size.y`, which floors every horizontal row and grid cell —
/// labels included — so the text between controls keeps its density.
///
/// `all_styles_mut`, not `style_mut`: egui keeps a separate `Style` per
/// theme, and `apply_theme` pins egui's theme with `set_theme` and then
/// replaces that style's `visuals` with `set_visuals`, leaving the rest
/// alone. Setting just the active theme's style would leave the other theme
/// at 9 pt.
///
/// `sync_window_theme` off: pinning egui's theme must not pin the native
/// window's. A window given a theme stops reporting the OS's theme changes
/// on Windows and macOS, so `system_theme` would go stale and the System
/// setting would stop following the OS.
pub(super) fn install_styles(ctx: &egui::Context, density: Density, zoom: f32) {
    let sizing = Sizing::new(density, zoom);
    // Compact keeps egui's own checkbox and click distance; Touch only ever
    // raises them.
    let egui_spacing = egui::style::Spacing::default();
    let egui_click_dist = egui::InputOptions::default().max_click_dist;
    let (padding, checkbox, click_dist) = if sizing.touch {
        (
            egui::vec2(
                (TOUCH_PADDING_X / zoom).max(BUTTON_PADDING.x).round(),
                ((sizing.control - BUTTON_TEXT_ROW) / 2.0)
                    .max(BUTTON_PADDING.y)
                    .round(),
            ),
            (TOUCH_CHECKBOX / zoom).max(egui_spacing.icon_width),
            (TOUCH_CLICK_DIST / zoom).max(egui_click_dist),
        )
    } else {
        (BUTTON_PADDING, egui_spacing.icon_width, egui_click_dist)
    };
    ctx.options_mut(|o| {
        o.sync_window_theme = false;
        o.input_options.max_click_dist = click_dist;
    });
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new(SMALL_TEXT_SIZE, egui::FontFamily::Proportional),
        );
        style.spacing.button_padding = padding;
        style.spacing.interact_size.y = ROW_HEIGHT;
        style.spacing.item_spacing.y = ROW_GAP;
        style.spacing.icon_width = checkbox;
        // egui measures a popup's first frame in this size and keeps it, so
        // at its 400 pt the **Device** list's scroll area never grew past
        // that, whatever height it asked for. The window still bounds it.
        style.spacing.default_area_size.y = POPUP_MEASURE_HEIGHT;
        // The reading panel's edge: egui's reach for a mouse, a finger's
        // under Touch.
        style.interaction.resize_grab_radius_side =
            sizing.grab(egui::style::Interaction::default().resize_grab_radius_side);
        compact_corners(&mut style.visuals);
    });
    ctx.data_mut(|d| d.insert_temp(sizing_id(), sizing));
}

/// Font definitions with the monospace face added to the proportional
/// fallback chain.
///
/// egui's proportional chain is Ubuntu-Light, then the two emoji fonts, and
/// Ubuntu-Light has no U+2192: the Scale row's arrow separator and the arrow
/// in a transform's description both rendered as tofu boxes. Hack is already
/// bundled (it is the monospace face the reading itself uses) and covers the
/// arrows and the rest of the maths block.
///
/// It goes at the *end* of the chain, behind egui's emoji faces. Ahead of
/// them it also re-resolved every other glyph Ubuntu-Light lacks — the Manual
/// link's U+2197, Resume's U+25B6, Stop's U+25A0, the graph zoom's
/// U+229E/U+229F — away from the emoji fonts that had been drawing them,
/// changing their weight. The glyphs that actually need Hack (U+2192, U+25CF)
/// are in no other bundled face, so last in the chain still reaches them.
pub(super) fn font_definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(proportional) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        proportional.push("Hack".to_owned());
    }
    fonts
}

/// The frame a panel on the palette's Frame surface draws: egui's own panel
/// frame, filled with `fill`.
pub(super) fn frame_panel(style: &egui::Style, fill: egui::Color32) -> egui::Frame {
    egui::Frame::side_top_panel(style).fill(fill)
}

/// Inside a panel on the Frame surface, the fills egui derives from the
/// panel background follow the frame instead: the scroll trough, and the
/// colour a disabled widget fades towards, which would otherwise fade it
/// towards the graph column's background rather than into the panel it sits
/// on. Nothing changes while the frame is the background.
pub(super) fn on_frame(ui: &mut egui::Ui, fill: egui::Color32) {
    let v = ui.visuals_mut();
    if fill != v.panel_fill {
        v.widgets.noninteractive.bg_fill = fill;
        v.widgets.noninteractive.weak_bg_fill = fill;
        // What the focus ring and a series colour's legibility are judged
        // against: the surface they are drawn on.
        v.panel_fill = fill;
    }
}

/// A read of the user's themes folder on a thread of its own: a folder on a
/// slow or network home costs a moment before the chips update, never a
/// frame. One read at a time.
#[derive(Default)]
pub(super) struct ThemeScan {
    /// The read in flight; `None` once its result is taken in.
    read: Option<super::task::Task<crate::theme::named::ThemeCatalog>>,
    /// The app changed the folder since the read in flight started, so the
    /// read may not have seen it and is dropped rather than taken in over it.
    stale: bool,
}

impl ThemeScan {
    /// Start a read, unless one is already under way.
    pub(super) fn start(&mut self, ctx: &egui::Context) {
        if self.read.is_some() {
            return;
        }
        let Some(dir) = crate::theme::named::user_dir() else {
            return;
        };
        self.read = Some(super::task::Task::spawn("theme-scan", ctx, move || {
            crate::theme::named::discover(&dir)
        }));
        self.stale = false;
    }

    /// The app itself wrote to the themes folder: a read already under way
    /// is dropped when it finishes.
    pub(super) fn folder_written(&mut self) {
        self.stale = true;
    }

    /// The catalog of a read that finished and is not stale.
    fn poll(&mut self) -> Option<crate::theme::named::ThemeCatalog> {
        let result = self.read.as_ref()?.poll()?;
        self.read = None;
        if self.stale {
            return None; // Started before a save it can't have seen.
        }
        match result {
            Ok(catalog) => Some(catalog),
            Err(why) => {
                log::error!(
                    "reading the themes folder failed ({why}); keeping the themes already read"
                );
                None
            }
        }
    }
}

impl App {
    /// Take in a finished read of the themes folder: new chips, and new
    /// colours if the theme in use was edited.
    pub(super) fn poll_theme_scan(&mut self) {
        let Some(catalog) = self.theme_scan.poll() else {
            return;
        };
        if catalog != *self.settings.user_themes {
            crate::theme::named::log_skipped(&catalog, Some(&self.settings.user_themes));
            self.settings.user_themes = std::sync::Arc::new(catalog);
            self.applied.ui_colors = None;
        }
    }

    /// Whether the UI should render dark: a named theme's own mode, else the
    /// Theme row's, resolving `System` against the OS.
    ///
    /// `system_theme()` returns `None` when the platform reports no
    /// preference; Dark is the app's default, so that's the fallback.
    fn resolve_dark(&self, ctx: &egui::Context) -> bool {
        if let Some(theme) = self.settings.active_theme() {
            return theme.dark;
        }
        match self.settings.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => !matches!(ctx.system_theme(), Some(egui::Theme::Light)),
        }
    }

    pub(super) fn apply_theme(&mut self, ctx: &egui::Context) {
        // `applied.theme` holds the *resolved* mode, never `System`. That way
        // an OS theme flip while set to System changes the target here and
        // repaints, instead of comparing System to System and doing nothing.
        let dark = self.resolve_dark(ctx);
        let target = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if self.applied.theme != Some(target) {
            // Only on change: set_visuals every frame resets egui's internal
            // panel state (resize positions, scroll offsets).
            let mut visuals = crate::theme::egui_visuals(dark);
            compact_corners(&mut visuals);
            // Pin egui's theme to ours: left on its default System it swaps
            // to its other style when the OS flips, under a Light or Dark
            // setting that does not, and drops these visuals and overrides.
            // `install_styles` keeps this pin off the native window, so
            // `system_theme` still follows the OS.
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            ctx.set_visuals(visuals);
            self.applied.theme = Some(target);
            self.applied.ui_colors = None; // force reapply on top of new base
        }
    }

    /// Apply background, text, and button color overrides to egui Visuals.
    pub(super) fn apply_color_overrides(&mut self, ctx: &egui::Context) {
        let dark = self.resolve_dark(ctx);
        let tc = self.settings.theme_colors(dark);
        // A named theme's colours count as set here just as the user's own
        // overrides do, so its chrome follows it rather than egui.
        let overrides = tc.overrides();
        let bg_overridden = overrides.background.is_some();
        let button_overridden = overrides.button.is_some();
        let accent_overridden = overrides.accent.is_some();
        let bg = tc.background();
        let text = tc.text();
        let weak_text = tc.weak_text();
        let button = tc.button();
        let border = tc.border();
        let border_pinned = tc.border_pinned();
        let plot_bg = tc.plot_background();
        let warning = tc.status_warning();
        let error = tc.status_error();
        let button_text = tc.button_text();
        let strong_text = tc.strong_text();
        let accent = tc.accent();
        let key = UiColorKey {
            background: bg,
            text,
            weak_text,
            button,
            border: border_pinned.then_some(border),
            selection: accent_overridden.then_some(accent),
            plot_background: plot_bg,
            warning,
            error,
            button_text,
            strong_text,
            background_overridden: bg_overridden,
            button_overridden,
        };

        if self.applied.ui_colors == Some(key) {
            return;
        }
        self.applied.ui_colors = Some(key);

        let (hover, active) = tc.button_hover_active();
        // Two fills egui paints from its own palette follow the palette only
        // when the field driving them is overridden: the scrollbar trough
        // (`noninteractive`) follows Background, the open combo box (`open`)
        // follows Button. Otherwise they keep the value egui ships — read
        // from `Visuals` rather than copied as a literal, so it keeps
        // tracking egui across upgrades, and assigned either way so that
        // clearing an override restores it without a theme switch.
        let stock = crate::theme::egui_visuals(dark);
        let (trough, trough_weak) = if bg_overridden {
            (bg, bg)
        } else {
            let w = &stock.widgets.noninteractive;
            (w.bg_fill, w.weak_bg_fill)
        };
        let (open, open_weak) = if button_overridden {
            (button, button)
        } else {
            let w = &stock.widgets.open;
            (w.bg_fill, w.weak_bg_fill)
        };
        // Three more strokes on the same rule. `border()` is already egui's
        // separator grey while nothing pins one, and that is exactly what
        // `noninteractive.bg_stroke` and `window_stroke` ship as, so those two
        // take it unconditionally. The open combo box's outline and the
        // emphasis egui puts on a hovered or pressed widget are *not* that
        // grey — egui darkens them in light mode — so they wait for a border
        // the palette actually pins, and take the emphasised text colour when
        // pressed.
        let (open_stroke, hover_stroke, active_stroke) = if border_pinned {
            (border, border, strong_text)
        } else {
            let w = &stock.widgets;
            (
                w.open.bg_stroke.color,
                w.hovered.bg_stroke.color,
                w.active.bg_stroke.color,
            )
        };
        // The same rule again for `selection`, driven by Accent. egui fills a
        // selected `Button`/`selectable_label` — the meter's HOLD/REL/AUTO
        // toggles, the settings and graph chips — with `selection.bg_fill` and
        // redraws its caption in `selection.stroke.color`; the text-selection
        // highlight reads the same pair, and the app's own focus ring takes
        // whichever of the two is visible on the panel
        // (`a11y::focus_ring_color`). Selected text goes on the background
        // colour rather than the text colour: it sits *on* the accent, so it
        // needs the contrast the palette already guarantees between those two
        // (`text_colors_meet_wcag_aa_in_both_themes`). The stroke width is
        // egui's.
        //
        // egui strokes the frame of a focused `TextEdit` with the same
        // colour, and that one sits on the panel rather than on the accent,
        // so it disappears here: the graph toolbar and Scale fields paint
        // `a11y::paint_focus_ring` over it for a cue that survives an Accent.
        //
        // Links follow Accent on the same rule. egui's link blue is tuned
        // for its own panels and drops to about 2.4:1 on a tinted light one,
        // where the accent clears AA by construction.
        let (selection_fill, selection_text, link) = if accent_overridden {
            (accent, bg, accent)
        } else {
            (
                stock.selection.bg_fill,
                stock.selection.stroke.color,
                stock.hyperlink_color,
            )
        };
        ctx.global_style_mut(|style| {
            let v = &mut style.visuals;
            v.panel_fill = bg;
            v.window_fill = bg;
            // Plot background and minimap background use extreme_bg_color.
            v.extreme_bg_color = plot_bg;
            v.widgets.noninteractive.fg_stroke =
                egui::Stroke::new(v.widgets.noninteractive.fg_stroke.width, text);
            // Pin the secondary text colour instead of letting egui derive it.
            // Unset, `weak_text_color()` is the text colour at
            // `weak_text_alpha` = 0.6, which lands around 3.8:1 dark / 2.9:1
            // light on the Default preset's panel — under the 4.5:1 AA bar,
            // and it is used for real information (mode line, sub-value labels
            // and timestamps, toolbar captions, hint captions).
            v.weak_text_color = Some(weak_text);
            // egui draws warnings and errors from these two fields; the app
            // has the same two colours in the palette, and the stock light
            // orange is 2.8:1 on the light panel.
            v.warn_fg_color = warning;
            v.error_fg_color = error;
            // The text colour reached labels only. Button captions and the
            // caption of a hovered or pressed widget — which is also what
            // `.strong()` text is drawn with — come from these four strokes,
            // so a customised text colour never got to them. Both accessors
            // return egui's own value while Text is unset, so the assignment
            // is unconditional. Only `.color` is set: the widths are egui's
            // emphasis on hover (1.5) and press (2.0).
            v.widgets.inactive.fg_stroke.color = button_text;
            v.widgets.open.fg_stroke.color = button_text;
            v.widgets.hovered.fg_stroke.color = strong_text;
            v.widgets.active.fg_stroke.color = strong_text;
            v.widgets.inactive.bg_fill = button;
            v.widgets.inactive.weak_bg_fill = button;
            v.widgets.hovered.bg_fill = hover;
            v.widgets.hovered.weak_bg_fill = hover;
            v.widgets.active.bg_fill = active;
            v.widgets.active.weak_bg_fill = active;
            v.widgets.noninteractive.bg_fill = trough;
            v.widgets.noninteractive.weak_bg_fill = trough_weak;
            v.widgets.open.bg_fill = open;
            v.widgets.open.weak_bg_fill = open_weak;
            // Separators, panel edges, the toolbar group boxes and the plot
            // outline all come off `noninteractive.bg_stroke`; `window_stroke`
            // frames the colour picker, the help modal and the discard modal.
            // Only `.color` again: the widths are egui's, including the 0 on
            // `inactive` that leaves a resting button unoutlined.
            v.widgets.noninteractive.bg_stroke.color = border;
            v.window_stroke.color = border;
            v.widgets.open.bg_stroke.color = open_stroke;
            v.widgets.hovered.bg_stroke.color = hover_stroke;
            v.widgets.active.bg_stroke.color = active_stroke;
            v.selection.bg_fill = selection_fill;
            v.selection.stroke.color = selection_text;
            v.hyperlink_color = link;
        });
    }

    pub(super) const ZOOM_LEVELS: &[u32] = &[
        30, 50, 67, 80, 90, 100, 110, 120, 133, 150, 170, 200, 240, 300,
    ];

    pub(super) fn apply_zoom(&mut self, ctx: &egui::Context) {
        // A zoom factor, not pixels per point: egui multiplies it by the
        // monitor's scale each frame, so a window dragged to a monitor with
        // another scale follows it.
        let zoom = self.settings.zoom_pct as f32 / 100.0;
        // Only update when changed — setting it every frame resets panel resize state
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }
    }

    /// Size the controls for the density in effect. Touch sizes its targets
    /// against the zoom, so a zoom change re-installs them; Compact does not
    /// depend on it. Only on a change: the styles are egui's to keep.
    pub(super) fn apply_density(&mut self, ctx: &egui::Context) {
        let density = self.settings.density();
        let zoom_pct = match density {
            Density::Compact => 100,
            Density::Touch => self.settings.zoom_pct,
        };
        if self.applied.density == Some((density, zoom_pct)) {
            return;
        }
        install_styles(ctx, density, zoom_pct as f32 / 100.0);
        // Rows that wrap or fit by last frame's widths (the top bar, grids)
        // would lay out once at the old sizes.
        if self.applied.density.is_some() {
            ctx.request_discard("density changed");
        }
        self.applied.density = Some((density, zoom_pct));
    }

    pub(super) fn zoom_in(&mut self) {
        if let Some(&next) = Self::ZOOM_LEVELS
            .iter()
            .find(|&&z| z > self.settings.zoom_pct)
        {
            self.settings.zoom_pct = next;
        }
    }

    pub(super) fn zoom_out(&mut self) {
        if let Some(&prev) = Self::ZOOM_LEVELS
            .iter()
            .rev()
            .find(|&&z| z < self.settings.zoom_pct)
        {
            self.settings.zoom_pct = prev;
        }
    }

    pub(super) fn zoom_reset(&mut self) {
        self.settings.zoom_pct = 100;
    }

    pub(super) fn apply_always_on_top(&self, ctx: &egui::Context) {
        let level = if self.settings.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }

    pub(super) fn apply_decorations(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
            !self.settings.hide_decorations,
        ));
    }
}

#[cfg(test)]
mod tests {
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
                v.widgets.noninteractive.bg_stroke.color,
                stock.widgets.noninteractive.bg_stroke.color,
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
}
