//! Layer buttons for the tabs, the new bus form, and the "Show:" filters for the mixer's
//! sections.

use gpui::{Anchor, AnyElement, Context, Div, MouseButton, Stateful, div, prelude::*, px};

use super::{Console, Menu, menu, theme};
use crate::domain::model::Direction;
use crate::domain::view::{DeviceFilter, Filters, Section, SectionContent, StreamFilter, Tab};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// The section's current choice and every option it offers.
    fn of(section: Section, filters: &Filters) -> (Choice, Vec<Choice>) {
        match section.content() {
            SectionContent::Devices(direction) => (
                Choice::Device(direction, filters.device(direction)),
                DeviceFilter::options(direction)
                    .iter()
                    .map(|&f| Choice::Device(direction, f))
                    .collect(),
            ),
            SectionContent::Streams(direction) => (
                Choice::Stream(direction, filters.stream(direction)),
                StreamFilter::ALL
                    .iter()
                    .map(|&f| Choice::Stream(direction, f))
                    .collect(),
            ),
        }
    }

    fn apply(self, filters: &mut Filters) {
        match self {
            Choice::Device(d, f) => filters.set_device(d, f),
            Choice::Stream(d, f) => filters.set_stream(d, f),
        }
    }
}

/// `compact` tightens the layer buttons so they fit narrow windows before ellipsizing.
pub fn render(console: &Console, compact: bool, cx: &mut Context<Console>) -> impl IntoElement {
    let tabs = Tab::ALL.map(|tab| {
        let on = console.tab == tab;
        theme::backlit_button(("tab", tab as usize), tab.label(), theme::tab_light(), on)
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
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(6.))
                .children(new_bus(console, cx))
                .children(filter(console, cx)),
        )
}

/// A top bar key: a faint label and a dim mark.
fn bar_button(id: &'static str, label: &'static str, mark: &'static str) -> Stateful<Div> {
    div()
        .id(id)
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
        .child(div().text_color(theme::text_faint()).child(label))
        .child(div().text_color(theme::text_dim()).child(mark))
}

/// Names and makes a bus: a virtual output that apps play into and sends carry on.
fn new_bus(console: &Console, cx: &mut Context<Console>) -> Option<AnyElement> {
    if console.tab != Tab::Mixer {
        return None;
    }
    let open = console.menu == Some(Menu::NewBus);
    let button = bar_button("new-bus", "BUS", "+").on_mouse_down(
        MouseButton::Left,
        cx.listener(move |console, _, window, cx| console.open_new_bus(open, window, cx)),
    );
    let form = open.then(|| {
        let field = div()
            .id("bus-name")
            .track_focus(&console.focus)
            .flex()
            .items_center()
            .h(px(24.))
            .px(px(6.))
            .rounded(px(2.))
            .border_1()
            .border_color(theme::shadow())
            .bg(theme::recess())
            .text_color(theme::lcd())
            .child(div().min_w_0().truncate().child(console.draft.clone()))
            .child(div().text_color(theme::lcd().opacity(0.7)).child("▏"))
            .on_key_down(cx.listener(|console, event, _, cx| console.type_bus_name(event, cx)));
        let create = theme::backlit_button("bus-create", "CREATE", theme::text(), false)
            .h(px(22.))
            .on_click(cx.listener(|console, _, _, cx| console.create_bus(cx)));
        let panel = menu::panel()
            .w(px(220.))
            .gap(px(6.))
            .child(menu::heading("NEW BUS"))
            .child(field)
            .child(create)
            .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx)));
        div()
            .absolute()
            .right_0()
            .top(px(24.))
            .child(menu::popover(panel, Anchor::TopRight))
    });
    Some(
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(form)
            .into_any_element(),
    )
}

fn filter(console: &Console, cx: &mut Context<Console>) -> Option<AnyElement> {
    if console.tab != Tab::Mixer {
        return None;
    }
    let open = console.menu == Some(Menu::Filter);
    let button = bar_button("filter", "SHOW", "▾").on_mouse_down(
        MouseButton::Left,
        cx.listener(move |console, _, _, cx| console.toggle_menu(Menu::Filter, open, cx)),
    );
    let list = open.then(|| {
        let mut panel = menu::panel()
            .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx)));
        for (s, section) in Section::ALL.into_iter().enumerate() {
            let (current, options) = Choice::of(section, &console.filters);
            let lit = theme::accent(section);
            let rows = options.into_iter().enumerate().map(|(i, choice)| {
                menu::choice(
                    ("filter-option", s * 8 + i),
                    choice.label(),
                    choice == current,
                    true,
                    lit,
                )
                .on_click(cx.listener(move |console, _, _, cx| {
                    choice.apply(&mut console.filters);
                    cx.notify();
                }))
            });
            panel = panel
                .child(menu::heading(section.label().to_uppercase()))
                .children(rows);
        }
        menu::popover(panel, Anchor::TopRight)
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
