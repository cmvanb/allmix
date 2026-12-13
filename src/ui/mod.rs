//! The console window.

mod format;
mod gesture;
mod scale;

use gpui::{
    App, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};

use crate::backend::Backend;
use crate::domain::model::Event;

struct Console;

impl Render for Console {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x1e1f22))
            .text_color(rgb(0xd0d0d0))
            .child("allmix")
    }
}

pub fn open(cx: &mut App, _backend: Backend, _events: async_channel::Receiver<Event>) {
    let bounds = Bounds::centered(None, size(px(800.), px(480.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("allmix".into()),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| cx.new(|_| Console))
        .detach_and_log_err(cx);
    cx.activate(true);
}
