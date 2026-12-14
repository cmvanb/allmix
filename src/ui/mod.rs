//! The console window.

mod cards;
mod fader;
mod feedback;
mod format;
mod gesture;
mod knob;
mod layout;
mod menu;
mod mixer;
mod paint;
mod route;
mod scale;
mod setup;
mod strip;
mod theme;
mod tooltip;
mod topbar;

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, Task, Window, WindowBounds, WindowOptions, canvas, div,
    point, prelude::*, px, size,
};

use std::time::{Duration, Instant};

use crate::backend::Backend;
use crate::config;
use crate::domain::model::{Command, Connection, DeviceId, Event, Mixer, NodeId, StreamId};
use crate::domain::order::Order;
use crate::domain::view::{Filters, Section, Tab};
use crate::domain::volume::Volume;
use crate::order_store::Store;

/// Meter-only updates redraw at most this often; peaks arrive per node at ~25 Hz each.
const METER_FRAME: Duration = Duration::from_millis(33);
const CONFIG_POLL: Duration = Duration::from_secs(2);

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

/// The mixer held with the middle button: it follows the pointer sideways until release.
#[derive(Debug, Clone, Copy)]
struct Pan {
    start_x: Pixels,
    start_offset: Pixels,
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
    order: Order,
    /// `None` keeps the order for this run only.
    store: Option<Store>,
    scroll: ScrollHandle,
    pan: Option<Pan>,
    drag: Option<Drag>,
    menu: Option<Menu>,
    _events: Task<()>,
    _config: Option<Task<()>>,
}

impl Console {
    fn new(
        backend: Backend,
        events: async_channel::Receiver<Event>,
        watch: Option<config::Watch>,
        store: Option<Store>,
        cx: &mut Context<Self>,
    ) -> Self {
        let pump = cx.spawn(async move |this, cx| {
            let mut last_frame = Instant::now();
            while let Ok(first) = events.recv().await {
                let mut batch = vec![first];
                batch.extend(std::iter::from_fn(|| events.try_recv().ok()));
                let meters_only = batch.iter().all(|e| matches!(e, Event::Peak(..)));
                let wait = METER_FRAME.saturating_sub(last_frame.elapsed());
                if meters_only && !wait.is_zero() {
                    cx.background_executor().timer(wait).await;
                    batch.extend(std::iter::from_fn(|| events.try_recv().ok()));
                }
                last_frame = Instant::now();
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
            order: store.as_ref().map(Store::load).unwrap_or_default(),
            store,
            scroll: ScrollHandle::new(),
            pan: None,
            drag: None,
            menu: None,
            _events: pump,
            _config: watch.map(|watch| Self::follow_config(watch, cx)),
        }
    }

    fn follow_config(mut watch: config::Watch, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CONFIG_POLL).await;
                if let Some(config) = watch.poll() {
                    config::set_active(config);
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }
        })
    }

    /// Toggle buttons act on mouse down with `was_open` captured at render time, because the
    /// open popover's outside-click handler has already closed it by then.
    fn toggle_menu(&mut self, menu: Menu, was_open: bool, cx: &mut Context<Self>) {
        self.menu = (!was_open).then_some(menu);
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
        self.sound_feedback(feedback::target(drag.node, drag.control));
        cx.notify();
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    fn sound_feedback(&self, device: Option<DeviceId>) {
        let feedback = &config::active().feedback;
        if let (Some(device), true) = (device, feedback.enabled) {
            self.backend.send(Command::PlayFeedback {
                device,
                sound: feedback.sound.clone(),
            });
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
        self.sound_feedback(feedback::target(node, control));
        cx.notify();
    }

    fn nudge(&mut self, node: NodeId, notches: f32) {
        if let Some(position) = self.shown(node, Control::Fader) {
            self.set(
                node,
                Control::Fader,
                gesture::fader_wheel(position, notches),
            );
            self.sound_feedback(feedback::target(node, Control::Fader));
        }
    }

    /// Moves the strip keyed `dragged` to the place of `target` and remembers the new order.
    fn reorder(&mut self, section: Section, dragged: &str, target: &str, cx: &mut Context<Self>) {
        let shown: Vec<&str> = self
            .mixer
            .strips(section, &self.filters, &self.order)
            .into_iter()
            .map(|s| s.key())
            .collect();
        self.order.move_onto(section, &shown, dragged, target);
        if let Some(store) = &self.store {
            store.save(&self.order);
        }
        cx.notify();
    }

    fn begin_pan(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.pan = Some(Pan {
            start_x: x,
            start_offset: self.scroll.offset().x,
        });
        cx.notify();
    }

    fn pan_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(pan) = self.pan else {
            return;
        };
        let max = self.scroll.max_offset().x;
        let offset = (pan.start_offset + x - pan.start_x).clamp(-max, px(0.));
        self.scroll
            .set_offset(point(offset, self.scroll.offset().y));
        cx.notify();
    }

    fn end_pan(&mut self, cx: &mut Context<Self>) {
        if self.pan.take().is_some() {
            cx.notify();
        }
    }

    fn render_body(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if self.mixer.connection == Connection::Connecting {
            return centered_note("Connecting to sound server…").into_any_element();
        }
        match self.tab {
            Tab::Mixer => mixer::render(self, cx),
            Tab::Configuration => cards::render(self, cx),
        }
    }

    /// A held control or a panned mixer follows the pointer anywhere in the window until
    /// release. Registered every frame so a release arriving before the next frame still ends
    /// the gesture.
    fn drag_listeners(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dragging = self.drag.is_some();
        let panning = self.pan.is_some();
        let pannable = self.tab == Tab::Mixer;
        let scroll = self.scroll.clone();
        let console = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if dragging {
                    window.set_window_cursor_style(CursorStyle::ResizeUpDown);
                } else if panning {
                    window.set_window_cursor_style(CursorStyle::ClosedHand);
                }
                let pressed = console.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Middle
                        && pannable
                        && scroll.bounds().contains(&event.position)
                    {
                        pressed.update(cx, |console, cx| console.begin_pan(event.position.x, cx));
                    }
                });
                let moved = console.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    moved.update(cx, |console, cx| match event.pressed_button {
                        Some(MouseButton::Left) => console.drag_to(event.position.y, cx),
                        Some(MouseButton::Middle) => console.pan_to(event.position.x, cx),
                        _ => {
                            console.end_drag(cx);
                            console.end_pan(cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    console.update(cx, |console, cx| match event.button {
                        MouseButton::Left => console.end_drag(cx),
                        MouseButton::Middle => console.end_pan(cx),
                        _ => {}
                    });
                });
            },
        )
        .absolute()
        .size_full()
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < px(560.);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::background())
            .text_color(theme::text())
            .when_some(theme::ui_font(), |root, family| root.font_family(family))
            .child(topbar::render(self, compact, cx))
            .child(div().flex_1().min_h_0().child(self.render_body(cx)))
            .child(self.drag_listeners(cx))
    }
}

pub fn open(
    cx: &mut App,
    backend: Backend,
    events: async_channel::Receiver<Event>,
    store: Option<Store>,
) {
    let watch = config::path().map(|path| {
        let (watch, config) = config::Watch::start(path);
        config::set_active(config);
        watch
    });
    let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("allmix".into()),
        window_min_size: Some(size(px(320.), px(360.))),
        ..Default::default()
    };
    cx.open_window(options, |_, cx| {
        cx.new(|cx| Console::new(backend, events, watch, store, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}
