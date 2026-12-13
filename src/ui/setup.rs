//! The per-device setup popover: port, latency offset and passthrough formats.

use std::collections::BTreeSet;

use gpui::{AnyElement, Context, Div, ScrollDelta, ScrollEvent, div, prelude::*, px};

use super::{Console, format, menu, theme};
use crate::domain::model::{Availability, Command, Device, Encoding, NodeId};
use crate::domain::view::Section;

const LATENCY_STEP_US: i64 = 1_000;

pub fn render(console: &Console, device: &Device, cx: &mut Context<Console>) -> AnyElement {
    let lit = theme::accent(Section::of(NodeId::Device(device.id)));
    let id = device.id;
    let ports = device.ports.iter().enumerate().map(|(i, port)| {
        let selected = device.active_port.as_deref() == Some(port.name.as_str());
        let unplugged = port.availability == Availability::Unplugged;
        let label = if unplugged {
            format!("{} · unplugged", port.description)
        } else {
            port.description.clone()
        };
        let name = port.name.clone();
        menu::choice(("port", i), label, selected, !unplugged, lit).on_click(cx.listener(
            move |console, _, _, _| console.send(Some(Command::SetPort(id, name.clone()))),
        ))
    });
    let mut panel = menu::panel().w(px(230.));
    if !device.ports.is_empty() {
        panel = panel.child(menu::heading("PORT")).children(ports);
    }
    if let Some(latency) = latency(console, device, cx) {
        panel = panel.child(menu::heading("LATENCY OFFSET")).child(latency);
    }
    if let Some(formats) = &device.formats {
        panel = panel
            .child(menu::heading("PASSTHROUGH"))
            .child(passthrough(device, formats, cx));
    }
    panel
        .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx)))
        .into_any_element()
}

/// Card ports carry the offset; only the active port's offset is editable, as in pavucontrol.
fn latency(console: &Console, device: &Device, cx: &mut Context<Console>) -> Option<Div> {
    let card = console.mixer.cards.get(&device.card?)?;
    let active = device.active_port.as_deref()?;
    let offset = card
        .ports
        .iter()
        .find(|p| p.name == active)?
        .latency_offset_us;
    let (card, port) = (card.id, active.to_string());
    let set = move |offset_us: i64| Command::SetLatencyOffset {
        card,
        port: port.clone(),
        offset_us,
    };
    let step = |label: &'static str, delta: i64| {
        let set = set.clone();
        theme::backlit_button(label, label, theme::text(), false)
            .w(px(26.))
            .h(px(22.))
            .text_size(px(13.))
            .on_click(cx.listener(move |console, _, _, _| {
                console.send(Some(set(offset + delta)));
            }))
    };
    let minus = step("−", -LATENCY_STEP_US);
    let plus = step("+", LATENCY_STEP_US);
    let wheel_set = set.clone();
    let value = div()
        .id("latency-value")
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .h(px(22.))
        .rounded(px(2.))
        .border_1()
        .border_color(theme::shadow())
        .bg(theme::recess())
        .font_family(theme::mono_font())
        .text_size(px(11.))
        .text_color(theme::lcd())
        .child(format::latency_ms(offset))
        .on_click(cx.listener(move |console, event: &gpui::ClickEvent, _, _| {
            if event.click_count() >= 2 {
                console.send(Some(set(0)));
            }
        }))
        .on_scroll(cx.listener(move |console, event: &ScrollEvent, _, _| {
            let notches = match event.delta {
                ScrollDelta::Lines(lines) => lines.y.signum(),
                ScrollDelta::Pixels(pixels) => pixels.y.as_f32().signum(),
            };
            if notches != 0. {
                console.send(Some(wheel_set(offset + notches as i64 * LATENCY_STEP_US)));
            }
        }));
    Some(
        div()
            .flex()
            .gap(px(4.))
            .px(px(4.))
            .child(minus)
            .child(value)
            .child(plus),
    )
}

fn passthrough(device: &Device, enabled: &BTreeSet<Encoding>, cx: &mut Context<Console>) -> Div {
    let id = device.id;
    let boxes = Encoding::ALL.iter().enumerate().map(|(i, &encoding)| {
        let on = enabled.contains(&encoding);
        let toggled: BTreeSet<Encoding> = if on {
            enabled.iter().copied().filter(|&e| e != encoding).collect()
        } else {
            enabled.iter().copied().chain([encoding]).collect()
        };
        let check = div()
            .flex()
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
            });
        div()
            .id(("format", i))
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(104.))
            .px(px(6.))
            .py(px(3.))
            .rounded(px(3.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child(check)
            .child(encoding.label())
            .on_click(cx.listener(move |console, _, _, _| {
                console.send(Some(Command::SetFormats(id, toggled.clone())));
            }))
    });
    div().flex().flex_wrap().children(boxes)
}
