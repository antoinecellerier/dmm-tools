//! How small the window may become, how much margin the big meter is given,
//! and what of it the window manager is asked for.
//!
//! Pure arithmetic, kept out of the per-frame `ui` body so the boundary
//! conditions `.claude/rules/gui.md` names — a very wide or very narrow
//! window, a quarter of the screen, maximized, high zoom — can be tested
//! without a display.

use eframe::egui;

/// Window size below which the big meter starts giving up its panel margin,
/// so the reading fills a small window tighter.
const MARGIN_FULL_AT: f32 = 300.0;

/// The least place for a big meter with no reading, and the height for the
/// panels, which scroll.
pub(super) const LEAST: egui::Vec2 = egui::vec2(78.0, 88.0);

/// What the window has to leave room for.
#[derive(Clone, Copy)]
pub(super) enum WindowContent {
    /// Just the reading — no top bar, no buttons.
    ReadingOnly,
    /// Reading + buttons + top bar.
    Meter,
    /// Full layout: the top bar constrains width, the panels need height.
    Panels,
}

/// The smallest window that still shows `content`: the big meter in the
/// `least` place its layout is whole in, or the panels.
///
/// `bar` is the narrowest the top bar lets the window be
/// (`top_bar::Bar::min_width`) and its height, and `margin` the big meter's at
/// its widest, on all its sides together.
pub(super) fn min_window_size(
    content: WindowContent,
    least: egui::Vec2,
    bar: egui::Vec2,
    margin: egui::Vec2,
) -> egui::Vec2 {
    let (least, bar) = match content {
        WindowContent::Panels => return egui::vec2(bar.x, LEAST.y),
        WindowContent::ReadingOnly => (least, egui::Vec2::ZERO),
        WindowContent::Meter => (least, bar),
    };
    let inside = least + egui::vec2(0.0, bar.y);
    // The margin follows the window's own size: each round comes closer, and
    // by the eighth what is left is under a point.
    let mut window = inside;
    for _ in 0..8 {
        let grown = inside + margin * margin_scale(window);
        window = egui::vec2(grown.x.max(bar.x), grown.y);
    }
    window.ceil()
}

/// Fraction of the panel's normal margin the big meter keeps.
pub(super) fn margin_scale(screen: egui::Vec2) -> f32 {
    (screen.x.min(screen.y) / MARGIN_FULL_AT).clamp(0.1, 1.0)
}

/// The size to grow the window to when it no longer meets its own minimum —
/// leaving minimal mode, say — or `None` when it already fits.
pub(super) fn grow_to_fit(screen: egui::Vec2, min_size: egui::Vec2) -> Option<egui::Vec2> {
    (screen.x < min_size.x || screen.y < min_size.y)
        .then(|| egui::vec2(screen.x.max(min_size.x), screen.y.max(min_size.y)))
}

/// The grow request to send this frame, if any: on the frame the window
/// first falls short of its minimum, and again only when the size it should
/// grow to or the window's own size moves. A window manager that won't
/// resize a tiled window would otherwise get the request — and the app a
/// repaint — every frame. Cleared once the window fits, so the next shrink
/// asks again.
pub(super) fn grow_request(
    screen: egui::Vec2,
    min_size: egui::Vec2,
    last: &mut Option<(egui::Vec2, egui::Vec2)>,
) -> Option<egui::Vec2> {
    let Some(target) = grow_to_fit(screen, min_size) else {
        *last = None;
        return None;
    };
    if last.is_some_and(|(s, t)| !size_moved(s, screen) && !size_moved(t, target)) {
        return None;
    }
    *last = Some((screen, target));
    Some(target)
}

/// The minimum window size to send this frame, if any: on the first frame,
/// and again only when the size or the pixels per point move. egui-winit
/// turns the size into physical pixels at the scale it is sent at, so a zoom
/// or a move to a monitor with another scale needs it sent again.
pub(super) fn min_size_request(
    min_size: egui::Vec2,
    pixels_per_point: f32,
    last: &mut Option<(egui::Vec2, f32)>,
) -> Option<egui::Vec2> {
    if last.is_some_and(|(s, ppp)| !size_moved(s, min_size) && ppp == pixels_per_point) {
        return None;
    }
    *last = Some((min_size, pixels_per_point));
    Some(min_size)
}

/// Half a pixel of tolerance: sub-pixel jitter in the cached top-bar widths
/// is not a change.
pub(super) fn size_moved(a: egui::Vec2, b: egui::Vec2) -> bool {
    (a - b).abs().max_elem() > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The least window around a big meter whole in 100 × 50, with a top bar
    /// `bar_w` wide.
    fn min_size(content: WindowContent, bar_w: f32) -> egui::Vec2 {
        let (least, bar) = (egui::vec2(100.0, 50.0), egui::vec2(bar_w, 40.0));
        min_window_size(content, least, bar, egui::vec2(16.0, 16.0))
    }

    /// The minimal mode has no top bar, so the bar's width must not hold the
    /// window open: that is the whole point of shrinking to a tiny widget.
    #[test]
    fn minimal_mode_ignores_the_top_bar() {
        let size = min_size(WindowContent::ReadingOnly, 4000.0);
        assert!(size.x < 120.0, "{size:?} was held open by the top bar");
        assert_eq!(size, min_size(WindowContent::ReadingOnly, 0.0));
    }

    /// With the top bar on screen the window has to fit whichever of the two
    /// is wider, and both of their heights.
    #[test]
    fn the_meter_window_fits_the_wider_of_reading_and_top_bar() {
        let wide_bar = min_size(WindowContent::Meter, 500.0);
        let narrow_bar = min_size(WindowContent::Meter, 10.0);
        assert_eq!(wide_bar.x, 500.0);
        assert!((100.0..120.0).contains(&narrow_bar.x), "{narrow_bar:?}");
        assert!(wide_bar.y >= 90.0 && narrow_bar.y >= 90.0);
    }

    /// The panels scroll, so only the top bar holds their window open.
    #[test]
    fn the_full_layout_takes_its_width_from_the_top_bar() {
        assert_eq!(min_size(WindowContent::Panels, 316.0).x, 316.0);
    }

    /// The window asked for has room for the big meter within the margin that
    /// very window gets, whatever the two come to, and little more.
    #[test]
    fn the_least_window_holds_the_big_meter_inside_its_margin() {
        let margin = egui::vec2(16.0, 24.0);
        for w in (20..900).step_by(35) {
            for h in (15..700).step_by(35) {
                let least = egui::vec2(w as f32, h as f32);
                let bar = egui::vec2(60.0, 31.0);
                let window = min_window_size(WindowContent::Meter, least, bar, margin);
                let inside = window - margin * margin_scale(window) - egui::vec2(0.0, bar.y);
                let spare = inside - least;
                assert!(spare.min_elem() > -0.01, "{least:?}: short by {spare:?}");
                assert!(spare.y < 1.1, "{least:?}: {spare:?} too much");
                assert!(spare.x < 1.1 || window.x == bar.x, "{least:?}: {spare:?}");
            }
        }
    }

    /// A maximized window keeps the full margin; a quarter-screen or
    /// high-zoom one gives some back, and a sliver still keeps a tenth so
    /// the reading never touches the frame.
    #[test]
    fn the_margin_shrinks_with_the_window_and_stops_at_a_tenth() {
        assert_eq!(margin_scale(egui::vec2(3840.0, 2160.0)), 1.0, "maximized");
        assert_eq!(margin_scale(egui::vec2(1920.0, 300.0)), 1.0, "at the knee");
        // A quarter of a 1280x800 screen, and the same window at 200% zoom.
        assert_eq!(margin_scale(egui::vec2(640.0, 400.0)), 1.0);
        assert_eq!(margin_scale(egui::vec2(320.0, 200.0)), 200.0 / 300.0);
        assert_eq!(margin_scale(egui::vec2(2000.0, 20.0)), 0.1, "a sliver");
    }

    #[test]
    fn a_window_short_on_either_axis_grows_only_that_axis() {
        let min = egui::vec2(400.0, 300.0);
        assert_eq!(grow_to_fit(egui::vec2(800.0, 600.0), min), None);
        assert_eq!(
            grow_to_fit(egui::vec2(400.0, 300.0), min),
            None,
            "exact fit"
        );
        assert_eq!(
            grow_to_fit(egui::vec2(200.0, 600.0), min),
            Some(egui::vec2(400.0, 600.0))
        );
        assert_eq!(
            grow_to_fit(egui::vec2(200.0, 100.0), min),
            Some(egui::vec2(400.0, 300.0))
        );
    }

    /// A window a tiling window manager holds below its minimum is asked to
    /// grow once, not every frame; a new target, a new window size or a
    /// fresh shrink asks again.
    #[test]
    fn a_window_below_its_minimum_is_asked_to_grow_once() {
        let min = egui::vec2(400.0, 300.0);
        let small = egui::vec2(300.0, 200.0);
        let mut last = None;
        assert_eq!(grow_request(small, min, &mut last), Some(min), "too small");
        assert_eq!(grow_request(small, min, &mut last), None, "next frame");
        assert_eq!(
            grow_request(small, min + egui::vec2(0.3, 0.0), &mut last),
            None,
            "sub-pixel jitter in the minimum"
        );
        let bigger = min + egui::vec2(20.0, 0.0);
        assert_eq!(
            grow_request(small, bigger, &mut last),
            Some(bigger),
            "the minimum grew (leaving minimal mode)"
        );
        assert_eq!(
            grow_request(egui::vec2(250.0, 180.0), bigger, &mut last),
            Some(bigger),
            "the window moved, still short on both axes"
        );
        assert_eq!(
            grow_request(egui::vec2(800.0, 600.0), bigger, &mut last),
            None,
            "fits"
        );
        assert_eq!(last, None, "fitting clears the last request");
        assert_eq!(
            grow_request(small, min, &mut last),
            Some(min),
            "too small again at the first size"
        );
    }

    /// The minimum window size goes out once, then again when it moves or
    /// when the scale it was turned into pixels at changes.
    #[test]
    fn the_minimum_size_is_resent_when_the_scale_changes() {
        let min = egui::vec2(400.0, 300.0);
        let mut last = None;
        assert_eq!(
            min_size_request(min, 1.66, &mut last),
            Some(min),
            "first frame"
        );
        assert_eq!(min_size_request(min, 1.66, &mut last), None, "next frame");
        assert_eq!(
            min_size_request(min + egui::vec2(0.3, 0.0), 1.66, &mut last),
            None,
            "sub-pixel jitter in the minimum"
        );
        assert_eq!(
            min_size_request(min, 1.0, &mut last),
            Some(min),
            "dragged to a 100 % monitor"
        );
        let bigger = min + egui::vec2(20.0, 0.0);
        assert_eq!(
            min_size_request(bigger, 1.0, &mut last),
            Some(bigger),
            "the minimum grew"
        );
    }
}
