//! Floating panels and the rows inside them.

use gpui::{
    Anchor, AnyElement, BoxShadow, Div, Hsla, SharedString, Stateful, anchored, deferred, div,
    point, prelude::*, px,
};

use super::theme;

/// Floats `content` over everything, its `anchor` corner pinned where the popover sits in its
/// parent.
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

/// Keeps clicks from reaching the keys and faders beneath.
pub fn panel() -> Div {
    div()
        .occlude()
        .flex()
        .flex_col()
        .p(px(6.))
        .gap(px(2.))
        .min_w(px(160.))
        .rounded(px(5.))
        .border_1()
        .border_color(theme::panel_edge())
        .bg(theme::popover())
        .text_size(px(12.))
        .text_color(theme::text())
        .shadow(vec![BoxShadow {
            color: theme::shadow().opacity(0.6),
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

pub fn divider() -> Div {
    div()
        .mx(px(4.))
        .my(px(3.))
        .h(px(1.))
        .bg(theme::panel_edge())
}

/// A row that does something rather than choose something, in `color`.
pub fn action(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    color: Hsla,
) -> Stateful<Div> {
    row(id).text_color(color).child(label.into())
}

/// A toggle row: checked box when on, dimmed when unavailable.
pub fn check(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    available: bool,
) -> Stateful<Div> {
    row(id)
        .text_color(if available {
            theme::text()
        } else {
            theme::text_faint()
        })
        .child(check_box(on))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}

pub fn check_box(on: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(11.))
        .rounded(px(2.))
        .border_1()
        .text_size(px(9.))
        .map(|d| {
            if on {
                d.bg(theme::default())
                    .border_color(theme::default())
                    .text_color(theme::ink())
                    .child("✓")
            } else {
                d.border_color(theme::text_faint())
            }
        })
}

fn row(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(6.))
        .py(px(3.))
        .rounded(px(3.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover()))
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
    row(id)
        .text_color(if available {
            theme::text()
        } else {
            theme::text_faint()
        })
        .child(dot)
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}
