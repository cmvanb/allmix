//! The console window.

mod format;
mod gesture;
mod menu;
mod scale;
mod theme;
mod topbar;

use gpui::{
    App, Bounds, Context, Pixels, Task, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    size,
};

use crate::backend::Backend;
use crate::domain::model::{
    Command, Connection, DeviceId, Direction, Event, Mixer, NodeId, StreamId,
};
use crate::domain::view::{DeviceFilter, StreamFilter, Tab, TabContent};
use crate::domain::volume::Volume;

/// The per-tab "Show:" choices, kept while switching tabs.
#[derive(Debug, Clone, Copy)]
struct Filters {
    outputs: DeviceFilter,
    inputs: DeviceFilter,
    playback: StreamFilter,
    recording: StreamFilter,
}

impl Default for Filters {
    fn default() -> Self {
        Filters {
            outputs: DeviceFilter::default_for(Direction::Output),
            inputs: DeviceFilter::default_for(Direction::Input),
            playback: StreamFilter::default(),
            recording: StreamFilter::default(),
        }
    }
}

impl Filters {
    fn device(&self, direction: Direction) -> DeviceFilter {
        match direction {
            Direction::Output => self.outputs,
            Direction::Input => self.inputs,
        }
    }

    fn set_device(&mut self, direction: Direction, filter: DeviceFilter) {
        match direction {
            Direction::Output => self.outputs = filter,
            Direction::Input => self.inputs = filter,
        }
    }

    fn stream(&self, direction: Direction) -> StreamFilter {
        match direction {
            Direction::Output => self.playback,
            Direction::Input => self.recording,
        }
    }

    fn set_stream(&mut self, direction: Direction, filter: StreamFilter) {
        match direction {
            Direction::Output => self.playback = filter,
            Direction::Input => self.recording = filter,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Fader,
    Balance,
}

/// A fader or knob held by the pointer; it shows `value` instead of the server echo.
#[derive(Debug, Clone, Copy)]
struct Drag {
    node: NodeId,
    control: Control,
    start_y: Pixels,
    start: f32,
    travel: f32,
    value: f32,
}

/// At most one popover is open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Menu {
    Filter,
    Settings(DeviceId),
    Route(StreamId),
}

pub struct Console {
    mixer: Mixer,
    backend: Backend,
    tab: Tab,
    filters: Filters,
    drag: Option<Drag>,
    menu: Option<Menu>,
    _events: Task<()>,
}

impl Console {
    fn new(
        backend: Backend,
        events: async_channel::Receiver<Event>,
        cx: &mut Context<Self>,
    ) -> Self {
        let pump = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let applied = this.update(cx, |console, cx| {
                    batch.into_iter().for_each(|e| console.mixer.apply(e));
                    cx.notify();
                });
                if applied.is_err() {
                    break;
                }
            }
        });
        Console {
            mixer: Mixer::default(),
            backend,
            tab: Tab::default(),
            filters: Filters::default(),
            drag: None,
            menu: None,
            _events: pump,
        }
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn send(&self, command: Option<Command>) {
        if let Some(command) = command {
            self.backend.send(command);
        }
    }

    fn select_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.menu = None;
        cx.notify();
    }

    /// What a control displays: the held position while dragging, the server state otherwise.
    fn shown(&self, node: NodeId, control: Control) -> Option<f32> {
        if let Some(drag) = self.drag.filter(|d| d.node == node && d.control == control) {
            return Some(drag.value);
        }
        let volume = self.mixer.volume(node)?;
        Some(match control {
            Control::Fader => volume.overall().fader_position(),
            Control::Balance => volume.balance(),
        })
    }

    fn begin_drag(
        &mut self,
        node: NodeId,
        control: Control,
        start_y: Pixels,
        travel: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(start) = self.shown(node, control) else {
            return;
        };
        self.drag = Some(Drag {
            node,
            control,
            start_y,
            start,
            travel,
            value: start,
        });
        cx.notify();
    }

    fn drag_to(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let dy = (y - drag.start_y).as_f32();
        let value = match drag.control {
            Control::Fader => gesture::fader_drag(drag.start, dy, drag.travel),
            Control::Balance => gesture::knob_drag(drag.start, dy),
        };
        if value == drag.value {
            return;
        }
        drag.value = value;
        let drag = *drag;
        self.set(drag.node, drag.control, value);
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn set(&self, node: NodeId, control: Control, value: f32) {
        self.send(match control {
            Control::Fader => self.mixer.set_fader(node, value),
            Control::Balance => self.mixer.set_balance(node, value),
        });
    }

    /// Double-click returns faders to unity and knobs to center.
    fn reset(&mut self, node: NodeId, control: Control, cx: &mut Context<Self>) {
        self.drag = None;
        self.send(match control {
            Control::Fader => self
                .mixer
                .volume(node)
                .map(|v| Command::SetVolume(node, v.with_overall(Volume::NORM))),
            Control::Balance => self.mixer.set_balance(node, 0.0),
        });
        cx.notify();
    }

    fn nudge(&mut self, node: NodeId, notches: f32) {
        if let Some(position) = self.shown(node, Control::Fader) {
            self.set(
                node,
                Control::Fader,
                gesture::fader_wheel(position, notches),
            );
        }
    }

    fn render_body(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.mixer.connection == Connection::Connecting {
            return centered_note("Connecting to sound server…").into_any_element();
        }
        match self.tab.content() {
            TabContent::Devices(direction) => {
                let names: Vec<String> = self
                    .mixer
                    .devices_shown(direction, self.filters.device(direction))
                    .iter()
                    .map(|d| d.description.clone())
                    .collect();
                div().children(names).into_any_element()
            }
            TabContent::Streams(direction) => {
                let names: Vec<String> = self
                    .mixer
                    .streams_shown(direction, self.filters.stream(direction))
                    .iter()
                    .map(|s| s.app_name.clone())
                    .collect();
                div().children(names).into_any_element()
            }
            TabContent::Cards => {
                let _ = cx;
                div().into_any_element()
            }
        }
    }
}

fn centered_note(text: &'static str) -> impl IntoElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .text_color(theme::text_dim())
        .child(text)
}

impl Render for Console {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::chassis())
            .text_color(theme::text())
            .child(topbar::render(self, cx))
            .child(div().flex_1().min_h_0().child(self.render_body(cx)))
    }
}

pub fn open(cx: &mut App, backend: Backend, events: async_channel::Receiver<Event>) {
    let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("allmix".into()),
        window_min_size: Some(size(px(320.), px(360.))),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| {
        cx.new(|cx| Console::new(backend, events, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}
