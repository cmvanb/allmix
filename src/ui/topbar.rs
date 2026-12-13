//! Layer buttons for the tabs and the "Show:" filter for the current tab.

use gpui::{Anchor, AnyElement, Context, MouseButton, div, prelude::*, px};

use super::{Console, Menu, menu, theme};
use crate::domain::model::Direction;
use crate::domain::view::{DeviceFilter, StreamFilter, Tab, TabContent};

#[derive(Debug, Clone, Copy)]
enum Choice {
    Device(Direction, DeviceFilter),
    Stream(Direction, StreamFilter),
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Choice::Device(_, f) => f.label(),
            Choice::Stream(_, f) => f.label(),
        }
    }
}

/// `compact` tightens the layer buttons so they fit narrow windows before ellipsizing.
pub fn render(console: &Console, compact: bool, cx: &mut Context<Console>) -> impl IntoElement {
    let tabs = Tab::ALL.map(|tab| {
        let on = console.tab == tab;
        theme::backlit_button(("tab", tab as usize), tab.label(), theme::accent(tab), on)
            .h(px(24.))
            .min_w(px(36.))
            .flex_shrink(1.)
            .px(px(if compact { 5. } else { 12. }))
            .text_size(px(if compact { 10. } else { 11. }))
            .on_click(cx.listener(move |console, _, _, cx| console.select_tab(tab, cx)))
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(8.))
        .py(px(6.))
        .border_b_1()
        .border_color(theme::darken(theme::bar(), 0.65))
        .bg(theme::bar())
        .child(
            div()
                .flex()
                .flex_shrink(1.)
                .min_w_0()
                .gap(px(4.))
                .children(tabs),
        )
        .children(filter(console, cx))
}

fn filter(console: &Console, cx: &mut Context<Console>) -> Option<AnyElement> {
    let (current, options): (Choice, Vec<Choice>) = match console.tab.content() {
        TabContent::Devices(direction) => (
            Choice::Device(direction, console.filters.device(direction)),
            DeviceFilter::options(direction)
                .iter()
                .map(|&f| Choice::Device(direction, f))
                .collect(),
        ),
        TabContent::Streams(direction) => (
            Choice::Stream(direction, console.filters.stream(direction)),
            StreamFilter::ALL
                .iter()
                .map(|&f| Choice::Stream(direction, f))
                .collect(),
        ),
        TabContent::Cards => return None,
    };
    let open = console.menu == Some(Menu::Filter);
    let lit = theme::accent(console.tab);
    let button = div()
        .id("filter")
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .px(px(8.))
        .rounded(px(3.))
        .border_1()
        .border_color(theme::darken(theme::button(), 0.6))
        .bg(theme::darken(theme::button(), 0.11))
        .hover(|s| s.bg(theme::lighten(theme::button(), 0.02)))
        .cursor_pointer()
        .text_size(px(11.))
        .child(div().text_color(theme::text_faint()).child("SHOW"))
        .child(div().text_color(theme::text()).child(current.label()))
        .child(div().text_color(theme::text_dim()).child("▾"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |console, _, _, cx| console.toggle_menu(Menu::Filter, open, cx)),
        );
    let list = open.then(|| {
        let rows = options.into_iter().enumerate().map(|(i, choice)| {
            let selected = choice.label() == current.label();
            menu::choice(("filter-option", i), choice.label(), selected, true, lit).on_click(
                cx.listener(move |console, _, _, cx| {
                    match choice {
                        Choice::Device(d, f) => console.filters.set_device(d, f),
                        Choice::Stream(d, f) => console.filters.set_stream(d, f),
                    }
                    console.close_menu(cx);
                }),
            )
        });
        menu::popover(
            menu::panel()
                .children(rows)
                .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx))),
            Anchor::TopRight,
        )
    });
    let list = list.map(|list| div().absolute().right_0().top(px(24.)).child(list));
    Some(
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(list)
            .into_any_element(),
    )
}
