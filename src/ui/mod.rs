//! The console window.

mod ballistics;
mod cards;
mod carry;
mod fader;
mod feedback;
mod format;
mod gesture;
mod knob;
mod layout;
mod lifted;
mod menu;
mod mixer;
mod paint;
mod route;
mod scale;
mod setup;
mod strip;
mod svg;
mod theme;
mod tooltip;
mod topbar;

use gpui::{
    App, Bounds, Context, Corners, CursorStyle, DispatchPhase, Entity, FocusHandle, Hitbox,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollHandle, Task, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px,
    size,
};

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::task::Poll;
use std::time::{Duration, Instant};

use ballistics::Ballistics;
use carry::{Carry, Grip, View};

use crate::backend::Backend;
use crate::config;
use crate::domain::model::{
    Command, Connection, DeviceId, Direction, Event, Mixer, NodeId, StreamId, StreamKind,
};
use crate::domain::order::Order;
use crate::domain::routing::Routing;
use crate::domain::view::{Filters, Section, Strip, Tab};
use crate::domain::volume::Volume;
use crate::order_store::Store;
use crate::routing_store;

/// Meter-only updates redraw at most this often; peaks arrive per node at ~25 Hz each.
const METER_FRAME: Duration = Duration::from_millis(33);
/// How often the config and routing files are checked for changes.
const FILE_POLL: Duration = Duration::from_secs(2);
/// Animations step by real frame time, but never further than this at once.
const MAX_STEP: Duration = Duration::from_millis(50);

/// Window bounds of every strip card as last laid out.
type Cards = Rc<RefCell<HashMap<NodeId, Bounds<Pixels>>>>;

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
    /// The fader's travel in pixels; the knob turns at a fixed rate and ignores it.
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
    NewBus,
}

/// The longest bus name the name field takes.
const MAX_BUS_NAME: usize = 40;

pub struct Console {
    mixer: Mixer,
    meters: Ballistics,
    backend: Backend,
    tab: Tab,
    filters: Filters,
    order: Order,
    /// `None` keeps the order for this run only.
    store: Option<Store>,
    routing: Routing,
    /// `None` keeps the routing for this run only.
    routing_store: Option<routing_store::Store>,
    /// The name typed for a new bus.
    draft: String,
    /// Takes the keys typed into the bus name field.
    focus: FocusHandle,
    scroll: ScrollHandle,
    pan: Option<Pan>,
    drag: Option<Drag>,
    carry: Carry,
    cards: Cards,
    lifted: lifted::Lifted,
    /// When the carry animations last stepped.
    stepped: Option<Instant>,
    menu: Option<Menu>,
    _events: Task<()>,
    _config: Option<Task<()>>,
    _routing: Option<Task<()>>,
}

impl Console {
    fn new(
        backend: Backend,
        events: async_channel::Receiver<Event>,
        watch: Option<config::Watch>,
        store: Option<Store>,
        mut routing_store: Option<routing_store::Store>,
        cx: &mut Context<Self>,
    ) -> Self {
        let routing = routing_store
            .as_mut()
            .map(routing_store::Store::load)
            .unwrap_or_default();
        backend.send(Command::SetRouting(routing.clone()));
        let pump = cx.spawn(async move |this, cx| {
            let mut last_frame = Instant::now();
            let mut falling = false;
            loop {
                let mut batch = Vec::new();
                if falling {
                    let wait = METER_FRAME.saturating_sub(last_frame.elapsed());
                    let frame = cx.background_executor().timer(wait);
                    match first_of(events.recv(), frame).await {
                        Some(Ok(event)) => batch.push(event),
                        Some(Err(_)) => break,
                        None => {}
                    }
                } else {
                    let Ok(event) = events.recv().await else {
                        break;
                    };
                    batch.push(event);
                }
                batch.extend(std::iter::from_fn(|| events.try_recv().ok()));
                let meters_only = batch.iter().all(|e| matches!(e, Event::Peak(..)));
                let wait = METER_FRAME.saturating_sub(last_frame.elapsed());
                if meters_only && !wait.is_zero() {
                    cx.background_executor().timer(wait).await;
                    batch.extend(std::iter::from_fn(|| events.try_recv().ok()));
                }
                let dt = last_frame.elapsed();
                last_frame = Instant::now();
                let applied = this.update(cx, |console, cx| {
                    cx.notify();
                    absorb(&mut console.mixer, &mut console.meters, batch, dt)
                });
                let Ok(still_falling) = applied else { break };
                falling = still_falling;
            }
        });
        Console {
            mixer: Mixer::default(),
            meters: Ballistics::default(),
            backend,
            tab: Tab::default(),
            filters: Filters::default(),
            order: store.as_ref().map(Store::load).unwrap_or_default(),
            store,
            _routing: routing_store.is_some().then(|| Self::follow_routing(cx)),
            routing,
            routing_store,
            draft: String::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            pan: None,
            drag: None,
            carry: Carry::Idle,
            cards: Cards::default(),
            lifted: lifted::Lifted::default(),
            stepped: None,
            menu: None,
            _events: pump,
            _config: watch.map(|watch| Self::follow_config(watch, cx)),
        }
    }

    fn follow_config(mut watch: config::Watch, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FILE_POLL).await;
                if let Some(config) = watch.poll() {
                    config::set_active(config);
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }
        })
    }

    /// Takes up the routing another darkfader saved, so all of them hold the same one.
    fn follow_routing(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FILE_POLL).await;
                let followed = this.update(cx, |console, cx| {
                    let polled = console.routing_store.as_mut().and_then(|s| s.poll());
                    if let Some(routing) = polled.filter(|r| *r != console.routing) {
                        console.routing = routing.clone();
                        console.backend.send(Command::SetRouting(routing));
                        cx.notify();
                    }
                });
                if followed.is_err() {
                    break;
                }
            }
        })
    }

    /// Applies an edit to the routing, keeps it, and has the server follow.
    fn edit_routing(&mut self, edit: impl FnOnce(&mut Routing), cx: &mut Context<Self>) {
        let mut routing = self.routing.clone();
        edit(&mut routing);
        if routing == self.routing {
            return;
        }
        self.routing = routing;
        if let Some(store) = &mut self.routing_store {
            store.save(&self.routing);
        }
        self.backend.send(Command::SetRouting(self.routing.clone()));
        cx.notify();
    }

    /// Moves a stream and remembers whether its app now plays into a bus.
    fn move_stream(&mut self, id: StreamId, device: DeviceId, cx: &mut Context<Self>) {
        self.send(Some(Command::MoveStream(id, device)));
        let Some(stream) = self.mixer.streams.get(&id) else {
            return;
        };
        if stream.kind != StreamKind::Application || id.direction != Direction::Output {
            return;
        }
        let app = stream.app_name.clone();
        let bus = self
            .mixer
            .devices
            .get(&device)
            .and_then(|d| self.routing.bus_of_sink(&d.name))
            .map(|b| b.id.clone());
        self.edit_routing(|routing| routing.route(&app, bus.as_deref()), cx);
    }

    /// Gives a playing app a bus of its own, sent on to where it plays now.
    fn split(&mut self, id: StreamId, cx: &mut Context<Self>) {
        let Some(stream) = self.mixer.streams.get(&id) else {
            return;
        };
        let output = stream.device.and_then(|d| self.mixer.devices.get(&d));
        let Some(output) = output.map(|d| d.name.clone()) else {
            return;
        };
        let app = stream.app_name.clone();
        self.menu = None;
        self.edit_routing(
            |routing| {
                routing.split(&app, &output);
            },
            cx,
        );
    }

    fn open_new_bus(&mut self, was_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_menu(Menu::NewBus, was_open, cx);
        if !was_open {
            self.draft.clear();
            self.focus.focus(window, cx);
        }
    }

    fn create_bus(&mut self, cx: &mut Context<Self>) {
        let label = std::mem::take(&mut self.draft);
        self.menu = None;
        self.edit_routing(
            |routing| {
                routing.add_bus(&label);
            },
            cx,
        );
    }

    /// Edits the bus name: printable keys type, Backspace erases, Enter creates the bus.
    fn type_bus_name(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "enter" => self.create_bus(cx),
            "escape" => self.close_menu(cx),
            "backspace" => {
                self.draft.pop();
                cx.notify();
            }
            _ => {
                let held = keystroke.modifiers;
                if held.control || held.platform || held.function {
                    return;
                }
                let typed = keystroke.key_char.iter().flat_map(|s| s.chars());
                for c in typed.filter(|c| !c.is_control()) {
                    if self.draft.chars().count() < MAX_BUS_NAME {
                        self.draft.push(c);
                    }
                }
                cx.notify();
            }
        }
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

    /// A press on a strip's label; moving far enough with the button held lifts the strip.
    fn press(
        &mut self,
        node: NodeId,
        section: Section,
        key: &str,
        index: usize,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.cards.borrow().get(&node).copied() else {
            return;
        };
        let scroll = self.scroll.offset().x.as_f32();
        let pointer = (pointer.x.as_f32(), pointer.y.as_f32());
        let card = paint::rect(card);
        let grip = Grip::new(node, section, key.to_owned(), card, index, scroll, pointer);
        self.carry = Carry::press(grip, pointer);
        cx.notify();
    }

    fn carry_to(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        if matches!(self.carry, Carry::Pressed { .. } | Carry::Lifted(_)) {
            self.carry
                .pointer_moved((pointer.x.as_f32(), pointer.y.as_f32()));
            cx.notify();
        }
    }

    /// Sets a carried strip down in the slot under it and remembers the new order.
    fn put_down(&mut self, cx: &mut Context<Self>) {
        let pressed = matches!(self.carry, Carry::Pressed { .. });
        let Some(landing) = self.carry.release() else {
            if pressed {
                cx.notify();
            }
            return;
        };
        let shown: Vec<&str> = self
            .mixer
            .strips(landing.section, &self.filters, &self.order)
            .into_iter()
            .map(|s| s.key())
            .collect();
        self.order
            .move_to(landing.section, &shown, &landing.key, landing.index);
        if let Some(store) = &self.store {
            store.save(&self.order);
        }
        cx.notify();
    }

    /// Steps the carry by the time since the last frame, scrolls at the mixer's edges, and
    /// brings the carried card's image up to date. Asks for another frame while anything moves.
    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab != Tab::Mixer {
            self.carry = Carry::Idle;
        }
        let Some(section) = self.carry.section() else {
            self.stepped = None;
            self.lifted.clear(window);
            return;
        };
        let now = Instant::now();
        let dt = self.stepped.map_or(Duration::ZERO, |last| {
            now.duration_since(last).min(MAX_STEP)
        });
        self.stepped = Some(now);
        let nodes: Vec<NodeId> = self
            .mixer
            .strips(section, &self.filters, &self.order)
            .into_iter()
            .map(Strip::node)
            .collect();
        let bounds = self.scroll.bounds();
        let view = View {
            nodes: &nodes,
            scroll: self.scroll.offset().x.as_f32(),
            left: bounds.left().as_f32(),
            right: bounds.right().as_f32(),
        };
        let scroll_by = self.carry.step(dt.as_secs_f32(), &view);
        if scroll_by != 0. {
            let max = self.scroll.max_offset().x;
            let offset = (self.scroll.offset().x - px(scroll_by)).clamp(-max, px(0.));
            self.scroll
                .set_offset(point(offset, self.scroll.offset().y));
        }
        if self.carry.is_moving(&view) {
            window.request_animation_frame();
        }
        let (Some(grip), Some(pose)) = (self.carry.carried().cloned(), self.carry.pose()) else {
            self.stepped = None;
            self.lifted.clear(window);
            return;
        };
        let strips = self.mixer.strips(section, &self.filters, &self.order);
        let Some(&strip) = strips.iter().find(|s| s.node() == grip.node) else {
            return;
        };
        let face = strip::Face::of(self, strip);
        let snapshot = lifted::snapshot(&face, grip.card.h, window, cx);
        self.lifted.update(snapshot, grip.grab(), pose, window);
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

    /// A held control, a carried strip or a panned mixer follows the pointer anywhere in the
    /// window until release. Registered every frame so a release arriving before the next frame
    /// still ends the gesture. Painted last, so the carried strip's image lies on top.
    fn drag_listeners(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dragging = self.drag.is_some();
        let panning = self.pan.is_some();
        let carrying = self.carry.is_lifted();
        let lifted = self
            .carry
            .pose()
            .and_then(|pose| self.lifted.placed(pose.pivot, window.scale_factor()));
        let pannable = self.tab == Tab::Mixer;
        let scroll = self.scroll.clone();
        let console = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if let Some((image, bounds)) = lifted {
                    let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
                }
                if dragging {
                    window.set_window_cursor_style(CursorStyle::ResizeUpDown);
                } else if panning || carrying {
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
                        Some(MouseButton::Left) => {
                            console.drag_to(event.position.y, cx);
                            console.carry_to(event.position, cx);
                        }
                        Some(MouseButton::Middle) => console.pan_to(event.position.x, cx),
                        _ => {
                            console.end_drag(cx);
                            console.end_pan(cx);
                            console.put_down(cx);
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    console.update(cx, |console, cx| match event.button {
                        MouseButton::Left => {
                            console.end_drag(cx);
                            console.put_down(cx);
                        }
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

fn grab_on_press(
    node: NodeId,
    control: Control,
    travel: f32,
    hitbox: Hitbox,
    console: Entity<Console>,
    window: &mut Window,
) {
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble
            || event.button != MouseButton::Left
            || !hitbox.is_hovered(window)
        {
            return;
        }
        cx.stop_propagation();
        console.update(cx, |console, cx| {
            if event.click_count >= 2 {
                console.reset(node, control, cx);
            } else {
                console.begin_drag(node, control, event.position.y, travel, cx);
            }
        });
    });
}

/// Applies a batch of events and steps the meters by `dt`; returns whether any is still falling.
fn absorb(mixer: &mut Mixer, meters: &mut Ballistics, batch: Vec<Event>, dt: Duration) -> bool {
    let mut hits = Vec::new();
    for event in batch {
        if let Event::Peak(node, level) = event {
            hits.push((node, level));
        }
        mixer.apply(event);
    }
    meters.step(&mixer.peaks, &hits, dt)
}

/// Resolves with `first`'s output, or `None` once `deadline` passes.
async fn first_of<T>(
    first: impl Future<Output = T>,
    deadline: impl Future<Output = ()>,
) -> Option<T> {
    let (mut first, mut deadline) = (std::pin::pin!(first), std::pin::pin!(deadline));
    std::future::poll_fn(|cx| match first.as_mut().poll(cx) {
        Poll::Ready(value) => Poll::Ready(Some(value)),
        Poll::Pending => deadline.as_mut().poll(cx).map(|()| None),
    })
    .await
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
        self.animate(window, cx);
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
            .child(self.drag_listeners(window, cx))
    }
}

pub fn open(
    cx: &mut App,
    backend: Backend,
    events: async_channel::Receiver<Event>,
    store: Option<Store>,
    routing_store: Option<routing_store::Store>,
) {
    let watch = config::path().map(|path| {
        let (watch, config) = config::Watch::start(path);
        config::set_active(config);
        watch
    });
    let bounds = Bounds::centered(None, size(px(960.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("darkfader".into()),
        window_min_size: Some(size(px(320.), px(360.))),
        ..Default::default()
    };
    lifted::warm_fonts();
    cx.open_window(options, |_, cx| {
        cx.new(|cx| Console::new(backend, events, watch, store, routing_store, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{Device, DeviceKind};

    const SINK: DeviceId = DeviceId::output(1);

    fn sink() -> Event {
        Event::DeviceChanged(Device {
            id: SINK,
            name: "speakers".into(),
            description: String::new(),
            kind: DeviceKind::Virtual,
            volume: Default::default(),
            muted: false,
            ports: vec![],
            active_port: None,
            card: None,
            formats: None,
        })
    }

    #[test]
    fn peak_shows_when_silence_follows_in_the_same_batch() {
        let (mut mixer, mut meters) = (Mixer::default(), Ballistics::default());
        let node = NodeId::Device(SINK);
        absorb(&mut mixer, &mut meters, vec![sink()], Duration::ZERO);
        let blip = vec![Event::Peak(node, 0.085), Event::Peak(node, 0.0)];
        assert!(absorb(&mut mixer, &mut meters, blip, METER_FRAME));
        assert_eq!(meters.level(node), 0.085);
    }
}
