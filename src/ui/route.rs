//! The routing list: which device a stream plays to or records from.

use gpui::{AnyElement, Context, prelude::*, px};

use super::{Console, format, menu, theme};
use crate::domain::model::{Command, Direction, NodeId, Stream};
use crate::domain::view::Section;

pub fn render(console: &Console, stream: &Stream, cx: &mut Context<Console>) -> AnyElement {
    let lit = theme::accent(Section::of(NodeId::Stream(stream.id)));
    let id = stream.id;
    let heading = match id.direction {
        Direction::Output => "PLAY ON",
        Direction::Input => "RECORD FROM",
    };
    let rows = console
        .mixer
        .devices
        .values()
        .filter(|d| d.id.direction == id.direction)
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
                console.send(Some(Command::MoveStream(id, target)));
                console.close_menu(cx);
            }))
        });
    menu::panel()
        .max_w(px(280.))
        .child(menu::heading(heading))
        .children(rows)
        .on_mouse_down_out(cx.listener(|console, _, _, cx| console.close_menu(cx)))
        .into_any_element()
}
