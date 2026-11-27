use gpui_kit::{component::text::TextView, ElementId, SharedString};

/// Existing about copy is plain text. Escape it before using Kit's selectable
/// HTML text surface so punctuation cannot become Markdown, links or markup.
pub fn paragraph(id: impl Into<ElementId>, value: SharedString) -> TextView {
    let escaped = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    TextView::html(id, format!("<p>{escaped}</p>"))
        .selectable(true)
        .scrollable(false)
}
