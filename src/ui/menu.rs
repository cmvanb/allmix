//! Floating panels and the rows inside them.

use gpui::{
    Anchor, AnyElement, BoxShadow, Div, Hsla, SharedString, Stateful, anchored, deferred, div,
    point, prelude::*, px,
};

use super::theme;

/// Floats `content` over everything, attached below its parent element.
pub fn popover(content: impl IntoElement, anchor: Anchor) -> AnyElement {
    deferred(
        anchored()
            .anchor(anchor)
            .snap_to_window_with_margin(px(6.))
            .child(div().my(px(4.)).child(content)),
    )
    .with_priority(1)
    .into_any_element()
}

pub fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(6.))
        .gap(px(2.))
        .min_w(px(160.))
        .rounded(px(5.))
        .border_1()
        .border_color(theme::panel_edge())
        .bg(theme::color(0x1d1f23))
        .text_size(px(12.))
        .text_color(theme::text())
        .shadow(vec![BoxShadow {
            color: theme::color(0x000000).opacity(0.6),
            offset: point(px(0.), px(6.)),
            blur_radius: px(16.),
            spread_radius: px(0.),
            inset: false,
        }])
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .px(px(4.))
        .pt(px(4.))
        .pb(px(2.))
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme::text_faint())
        .child(text.into())
}

/// A radio-style row: lit dot when selected, dimmed when unavailable.
pub fn choice(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    available: bool,
    lit: Hsla,
) -> Stateful<Div> {
    let dot = div()
        .flex_none()
        .size(px(8.))
        .rounded_full()
        .border_1()
        .map(|d| {
            if selected {
                d.bg(lit).border_color(lit)
            } else {
                d.border_color(theme::text_faint())
            }
        });
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(3.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::color(0x2c2f34)))
        .text_color(if available {
            theme::text()
        } else {
            theme::text_faint()
        })
        .child(dot)
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}
