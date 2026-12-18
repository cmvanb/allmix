//! The routing list: which device a stream plays to or records from, or a send sends to.

use gpui::{AnyElement, Context, Div, prelude::*, px};

use super::{Console, format, menu, theme};
use crate::domain::model::{Device, Direction, NodeId, Stream, StreamKind};
use crate::domain::routing::AuxSend;
use crate::domain::view::Section;

pub fn render(console: &Console, stream: &Stream, cx: &mut Context<Console>) -> AnyElement {
    let panel = match &stream.kind {
        StreamKind::Send(send) => send_choices(console, stream, send, cx),
        _ => device_choices(console, stream, cx),
    };
    panel
        .max_w(px(280.))
        .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx)))
        .into_any_element()
}

fn device_choices(console: &Console, stream: &Stream, cx: &mut Context<Console>) -> Div {
    let lit = theme::accent(Section::of(NodeId::Stream(stream.id)));
    let id = stream.id;
    let heading = match id.direction {
        Direction::Output => "PLAY ON",
        Direction::Input => "RECORD FROM",
    };
    let rows = devices(console, id.direction)
        .enumerate()
        .map(|(i, device)| {
            let target = device.id;
            menu::choice(
                ("route-option", i),
                format::short_name(&device.description),
                stream.device == Some(target),
                true,
                lit,
            )
            .on_click(cx.listener(move |console, _, _, cx| {
                console.move_stream(id, target, cx);
                console.close_menu(cx);
            }))
        });
    let panel = menu::panel().child(menu::heading(heading)).children(rows);
    // Only an app's own playback can move onto a bus of its own.
    if stream.kind != StreamKind::Application || id.direction != Direction::Output {
        return panel;
    }
    let split = menu::action("route-split", "New bus for this app", theme::text())
        .on_click(cx.listener(move |console, _, _, cx| console.split(id, cx)));
    panel.child(menu::divider()).child(split)
}

/// The outputs a send can go to; those that would close a loop are dimmed.
fn send_choices(
    console: &Console,
    stream: &Stream,
    send: &AuxSend,
    cx: &mut Context<Console>,
) -> Div {
    let lit = theme::accent(Section::of(NodeId::Stream(stream.id)));
    let rows = devices(console, Direction::Output)
        .filter(|d| d.name != send.from.name || send.from.direction != Direction::Output)
        .enumerate()
        .map(|(i, device)| {
            let current = device.name == send.to;
            let mut moved = console.routing.clone();
            moved.retarget(send, &device.name);
            let allowed = current || !moved.has_send(send);
            let (send, to) = (send.clone(), device.name.clone());
            menu::choice(
                ("send-option", i),
                format::short_name(&device.description),
                current,
                allowed,
                lit,
            )
            .on_click(cx.listener(move |console, _, _, cx| {
                if allowed {
                    console.edit_routing(|routing| routing.retarget(&send, &to), cx);
                    console.close_menu(cx);
                }
            }))
        });
    let send = send.clone();
    let remove = menu::action("send-remove", "Remove send", theme::mute()).on_click(cx.listener(
        move |console, _, _, cx| {
            console.edit_routing(|routing| routing.remove_send(&send), cx);
            console.close_menu(cx);
        },
    ));
    menu::panel()
        .child(menu::heading("SEND TO"))
        .children(rows)
        .child(menu::divider())
        .child(remove)
}

fn devices(console: &Console, direction: Direction) -> impl Iterator<Item = &Device> {
    console
        .mixer
        .devices
        .values()
        .filter(move |d| d.id.direction == direction)
}
