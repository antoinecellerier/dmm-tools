//! The row of fields a chip beside the meter's buttons opens (**Scale**,
//! **Alarm**).

use eframe::egui::{self, RichText, Ui};

use crate::app::App;
use crate::app::PANEL_TEXT_SIZE;
use crate::layout::{
    Align, Button, Cx, Draw, Len, Measure, Node, Part, Parts, Said, Slot, Style, Text, piece, pt,
    row, size_of, text, wrap,
};
use crate::text_marks::{MarkStyle, show_judged};

/// Width of a field, in points before zoom.
const WIDTH: f32 = 50.0;

/// What marks an entry, and why ([`crate::text_marks`]).
type Judge = Box<dyn Fn(&App, &str) -> Option<(MarkStyle, String)>>;

/// A field, its entry marked when it won't be used as typed.
pub(in crate::app) struct Field {
    /// The field's own id. Fixed rather than counted from the widgets
    /// before it, which can change while the soft keyboard comes up: a
    /// field whose id moved loses the focus, and the keyboard with it.
    id: &'static str,
    /// Before the field ("Low", "×").
    caption: String,
    /// What it shows while it is empty.
    hint: String,
    /// Put the caret in it this frame.
    focus: bool,
    /// The hover text, before the line saying why the entry is marked.
    hover: String,
    /// What is typed so far, and where it is kept.
    typed: String,
    draft: fn(&mut App) -> &mut String,
    judge: Judge,
    /// What Enter does.
    ///
    /// Enter, never `.changed()`: a value taken per keystroke would rescale the
    /// readings, or raise an alarm at 1, on the way to typing 12.
    apply: fn(&mut App),
    /// To its caption.
    gap: Len,
}

/// The row while it is made.
pub(in crate::app) struct Fields<'a> {
    pub(in crate::app) cx: &'a Cx<'a>,
    /// What Enter does in any of its fields.
    pub(in crate::app) apply: fn(&mut App),
}

impl Fields<'_> {
    /// A field that holds what is `typed`, kept in `draft`.
    pub(in crate::app) fn field(
        &self,
        id: &'static str,
        caption: impl Into<String>,
        hint: impl Into<String>,
        typed: &str,
        draft: fn(&mut App) -> &mut String,
    ) -> Field {
        Field {
            id,
            caption: caption.into(),
            hint: hint.into(),
            focus: false,
            hover: String::new(),
            typed: typed.to_owned(),
            draft,
            judge: Box::new(|_, _| None),
            apply: self.apply,
            gap: self.gap(),
        }
    }

    pub(in crate::app) fn button(&self, said: Said<'_>) -> Button {
        let size = pt(PANEL_TEXT_SIZE);
        self.cx.button(said).style(Style { size, color: None })
    }

    /// `parts`, the fields and what else is said, on as many lines as they
    /// take.
    pub(in crate::app) fn row(&self, parts: Vec<Part>) -> Node {
        wrap![parts].gap(self.gap()).line_gap(self.cx.line_gap())
    }

    /// Between the parts, more under a finger.
    fn gap(&self) -> Len {
        pt(self.cx.finger_gap(3.0))
    }
}

impl Field {
    /// Takes the caret this frame.
    pub(in crate::app) fn focus(mut self, now: bool) -> Self {
        self.focus = now;
        self
    }

    pub(in crate::app) fn hover(mut self, hover: impl Into<String>) -> Self {
        self.hover = hover.into();
        self
    }

    /// What of an entry is marked, and why.
    pub(in crate::app) fn judge(
        mut self,
        judge: impl Fn(&App, &str) -> Option<(MarkStyle, String)> + 'static,
    ) -> Self {
        self.judge = Box::new(judge);
        self
    }

    /// Wider for what is typed, a limit with its unit ("4980 mV"), so the
    /// field shows all of it, an em to spare for the caret.
    fn width(&self, ui: &Ui) -> f32 {
        let typed = size_of::<App>(ui, &words(&*self.typed).into(), 0.0);
        (typed.w + PANEL_TEXT_SIZE).clamp(WIDTH, 3.0 * WIDTH)
    }
}

/// In a list a field stands behind its caption: one left at the end of a line
/// reads as labelling nothing.
impl Parts<App> for Field {
    fn add(self, to: &mut Vec<Part>) {
        let gap = self.gap;
        let field = row![words(&*self.caption), piece(self)];
        field.gap(gap).align(Align::Center).add(to);
    }
}

/// `shown` as large as what is typed.
pub(in crate::app) fn words(shown: impl Into<String>) -> Text {
    text(shown, pt(PANEL_TEXT_SIZE))
}

fn font() -> egui::FontId {
    egui::FontId::proportional(PANEL_TEXT_SIZE)
}

impl Draw for Field {
    fn measure(&self, ui: &Ui) -> Measure {
        let padding = ui.spacing().button_padding;
        let row = ui.fonts_mut(|f| f.row_height(&font()));
        let high = (row + 2.0 * padding.y).max(ui.spacing().interact_size.y);
        // The width a text edit is asked for has its margin in it.
        Measure::fixed(self.width(ui), high)
    }
    fn draw(&self, app: &mut App, at: Slot<'_>) {
        let font = font();
        let hint = RichText::new(&*self.hint).font(font.clone());
        let width = self.width(at.ui);
        // As the buttons it stands beside, a finger's height under Touch.
        let padding = at.ui.spacing().button_padding;
        let error = app
            .settings
            .theme_colors(at.ui.visuals().dark_mode)
            .status_error();
        let mut typed = std::mem::take((self.draft)(app));
        let (output, why) = show_judged(
            at.ui,
            &mut typed,
            |edit| {
                edit.id(egui::Id::unique(self.id))
                    .desired_width(width)
                    .margin(padding)
                    .font(font.clone())
                    .hint_text(hint)
            },
            &font,
            error,
            &|entry| (self.judge)(app, entry),
        );
        *(self.draft)(app) = typed;
        let mut resp = output.response.response;
        if self.focus {
            resp.request_focus();
            app.transform_editor.focus = false;
            app.alarm_editor.focus = false;
        }
        let hover = [Some(self.hover.clone()).filter(|it| !it.is_empty()), why];
        let hover: Vec<_> = hover.into_iter().flatten().collect();
        if !hover.is_empty() {
            resp = resp.on_hover_text(hover.join(
                "
",
            ));
        }
        // egui's own focused frame is invisible under a pinned Accent; the ring
        // is the field's only keyboard cue then.
        crate::a11y::paint_focus_ring(at.ui, &resp);
        if resp.lost_focus() && at.ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            (self.apply)(app);
        }
    }
}
