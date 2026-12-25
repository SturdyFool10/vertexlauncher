//! Markdown as one document, drawn by the engine's own `MarkdownView` (CommonMark plus tables, strikethrough, task lists,
//! code with syntax colours, selection and link handling), styled from the launcher's palette and fonts. The text
//! scrolls together with whatever scrolls around it and every paragraph wraps to the width it is given.

use vertex_shell::sturdy::markdown::{MarkdownEvent, MarkdownResources, MarkdownStyle, MarkdownView};
use vertex_shell::sturdy::ui::Ui;

use super::kit::{Kit, TextRole};

/// A parsed document and the engine's state for it (wrapping caches, selection).
pub struct Document {
    view: MarkdownView,
    resources: MarkdownResources,
}

impl Document {
    pub fn new(source: &str) -> Self {
        Self { view: MarkdownView::new(source), resources: MarkdownResources::default() }
    }

    /// Draws the document in a column filling the parent's width; returns the link clicked this frame, if any. Text the
    /// reader copies (a code block's button, a selection across blocks) goes to the clipboard.
    pub fn show(&mut self, ui: &mut Ui<'_>, kit: &mut Kit, id: &str) -> Option<String> {
        let style = style(kit);
        let mut clicked = None;
        for event in self.view.show_with(ui, id, &style, &self.resources) {
            match event {
                MarkdownEvent::LinkClicked(url) => clicked = Some(url),
                MarkdownEvent::CopyCode(text) | MarkdownEvent::CopySelection(text) => {
                    let _ = ui
                        .engine()
                        .primary_window_control()
                        .map(|mut window| window.set_clipboard_text(&text));
                }
                _ => {}
            }
        }
        clicked
    }
}

/// The engine's markdown style in the launcher's palette. Bold and italic are the regular font, which the engine synthesises.
fn style(kit: &Kit) -> MarkdownStyle {
    let base = kit.style(TextRole::Small);
    let regular = base.font_id;
    let palette = &kit.palette;
    MarkdownStyle {
        text: palette.text,
        muted: palette.text_muted,
        link: palette.primary,
        code_background: palette.bg_light,
        quote_bar: palette.border_muted,
        rule: palette.border_muted,
        font_size: base.font_size,
        regular_font: regular,
        bold_font: regular,
        italic_font: regular,
        bold_italic_font: regular,
        mono_font: regular,
        highlight_code: true,
        code_copy_button: true,
        ..MarkdownStyle::default()
    }
}
