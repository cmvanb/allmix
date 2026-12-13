//! One channel strip: scribble strip, setup, balance, fader, readout and keys.

use gpui::{
    Anchor, AnyElement, Context, CursorStyle, Div, Entity, Hsla, MouseButton, SharedString,
    Stateful, Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};

use super::fader::{self, Fader};
use super::{Console, Control, Menu, format, knob, menu, route, setup, theme, tooltip};
use crate::domain::model::{Availability, Device, DeviceId, Direction, NodeId, Stream, StreamId};
use crate::domain::view::{Section, Strip};
use crate::domain::volume::Volume;

pub const STRIP_W: f32 = 88.;
/// Strip width minus frame padding, scribble border and padding.
const SCRIBBLE_TEXT_W: f32 = STRIP_W - 10. - 2. - 2. - 6.;

/// A stable number per node for element ids.
fn key(node: NodeId) -> usize {
    let (kind, direction, index) = match node {
        NodeId::Device(DeviceId { direction, index }) => (0, direction, index),
        NodeId::Stream(StreamId { direction, index }) => (1, direction, index),
    };
    let direction = match direction {
        Direction::Output => 0,
        Direction::Input => 1,
    };
    (index as usize) << 2 | kind << 1 | direction
}

/// A strip's place in its section: what its label carries when dragged, and what a drop lands on.
#[derive(Debug, Clone)]
struct Place {
    section: Section,
    key: String,
    index: usize,
}

/// The label lifted off a strip while it is being dragged.
#[derive(Debug, Clone)]
struct Grip {
    place: Place,
    title: SharedString,
    accent: Hsla,
}

/// What follows the pointer during a drag: a see-through copy of the label.
struct Ghost {
    title: SharedString,
    accent: Hsla,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        plate(self.accent)
            .when_some(theme::ui_font(), |plate, family| plate.font_family(family))
            .w(px(STRIP_W - 10.))
            .opacity(0.7)
            .child(title(self.title.clone()).line_clamp(2).text_ellipsis())
    }
}

/// `index` is where the strip's key first shows in its section; it decides where drops land.
pub fn render(
    console: &Console,
    strip: Strip,
    index: usize,
    cx: &mut Context<Console>,
) -> AnyElement {
    let place = Place {
        section: Section::of(strip.node()),
        key: strip.key().to_owned(),
        index,
    };
    match strip {
        Strip::Device(d) => device(console, d, place, cx),
        Strip::Stream(s) => stream(console, s, place, cx),
    }
}

fn device(
    console: &Console,
    device: &Device,
    place: Place,
    cx: &mut Context<Console>,
) -> AnyElement {
    let node = NodeId::Device(device.id);
    let id = device.id;
    let port = device
        .active_port
        .as_deref()
        .and_then(|active| device.ports.iter().find(|p| p.name == active));
    let unplugged = port.is_some_and(|p| p.availability == Availability::Unplugged);
    let full = match port {
        Some(p) if unplugged => format!("{}\n{} (unplugged)", device.description, p.description),
        Some(p) => format!("{}\n{}", device.description, p.description),
        None => device.description.clone(),
    };
    let accent = theme::accent(place.section);
    let backlight = if unplugged {
        theme::darken(accent, 0.45)
    } else {
        accent
    };
    let is_default = console.mixer.is_default(id);
    let setup_open = console.menu == Some(Menu::Settings(id));
    let setup = theme::backlit_button(("setup", key(node)), "SETUP", theme::text_dim(), setup_open)
        .h(px(16.))
        .text_size(px(8.5))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |console, _, _, cx| {
                console.toggle_menu(Menu::Settings(id), setup_open, cx)
            }),
        );
    let setup = div().child(setup).when(setup_open, |d| {
        d.child(menu::popover(
            setup::render(console, device, cx),
            Anchor::TopLeft,
        ))
    });
    let default = theme::backlit_button(
        ("default", key(node)),
        "DEFAULT",
        theme::default(),
        is_default,
    )
    .on_click(cx.listener(move |console, _, _, cx| {
        console.send(Some(crate::domain::model::Command::SetDefault(id)));
        cx.notify();
    }));
    let grip = Grip {
        place: place.clone(),
        title: format::short_name(&device.description).into(),
        accent: backlight,
    };
    frame(node, place, accent, cx)
        .child(scribble(node, grip, None, full))
        .child(setup)
        .child(controls(console, node, accent, device.muted, cx))
        .child(default)
        .into_any_element()
}

fn stream(
    console: &Console,
    stream: &Stream,
    place: Place,
    cx: &mut Context<Console>,
) -> AnyElement {
    let node = NodeId::Stream(stream.id);
    let id = stream.id;
    let accent = theme::accent(place.section);
    let target = stream
        .device
        .and_then(|d| console.mixer.devices.get(&d))
        .map(|d| format::short_name(&d.description))
        .unwrap_or_else(|| "—".into());
    let route_open = console.menu == Some(Menu::Route(id));
    let (verb, hint) = match id.direction {
        Direction::Output => ("PLAYS ON", "Plays on"),
        Direction::Input => ("RECORDS FROM", "Records from"),
    };
    let name = div()
        .w(px(STRIP_W - 10. - 14.))
        .truncate()
        .text_size(px(9.5))
        .font_weight(gpui::FontWeight::NORMAL)
        .child(target.clone());
    let route = theme::backlit_button(
        ("route", key(node)),
        format!("{verb} ▾"),
        accent,
        route_open,
    )
    .h(px(30.))
    .flex_col()
    .items_start()
    .text_size(px(7.5))
    .child(name)
    .when(!route_open, |b| {
        b.tooltip(tooltip::text(format!("{hint} {target}")))
    })
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |console, _, _, cx| console.toggle_menu(Menu::Route(id), route_open, cx)),
    );
    let menu = route_open.then(|| {
        div().absolute().left_0().top_0().child(menu::popover(
            route::render(console, stream, cx),
            Anchor::BottomLeft,
        ))
    });
    let route = div().relative().child(route).children(menu);
    let full = if stream.title.is_empty() {
        stream.app_name.clone()
    } else {
        format!("{}\n{}", stream.app_name, stream.title)
    };
    let grip = Grip {
        place: place.clone(),
        title: stream.app_name.clone().into(),
        accent,
    };
    frame(node, place, accent, cx)
        .child(scribble(node, grip, Some(stream.title.clone()), full))
        .child(controls(console, node, accent, stream.muted, cx))
        .child(route)
        .into_any_element()
}

/// Which side of a strip a dropped label lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Before,
    After,
}

/// `None` when dropping `dragged` on `target` changes nothing.
fn landing(dragged: &Place, target: &Place) -> Option<Side> {
    if dragged.section != target.section || dragged.key == target.key {
        return None;
    }
    Some(if dragged.index < target.index {
        Side::After
    } else {
        Side::Before
    })
}

/// The strip body; it takes drops of labels from its own section and marks where they land.
fn frame(node: NodeId, target: Place, accent: Hsla, cx: &mut Context<Console>) -> Stateful<Div> {
    let section = target.section;
    let hovered = target.clone();
    div()
        .id(("strip", key(node)))
        .can_drop(move |value, _, _| {
            value
                .downcast_ref::<Grip>()
                .is_some_and(|grip| grip.place.section == section)
        })
        .drag_over::<Grip>(
            move |style, grip, _, _| match landing(&grip.place, &hovered) {
                Some(Side::Before) => style.border_color(accent).border_l_3(),
                Some(Side::After) => style.border_color(accent).border_r_3(),
                None => style,
            },
        )
        .on_drop(cx.listener(move |console, grip: &Grip, _, cx| {
            if landing(&grip.place, &target).is_some() {
                console.reorder(section, &grip.place.key, &target.key, cx);
            }
        }))
        .flex()
        .flex_col()
        .flex_none()
        .w(px(STRIP_W))
        .h_full()
        .gap(px(5.))
        .p(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(theme::panel_edge())
        .bg(linear_gradient(
            180.,
            linear_color_stop(theme::lighten(theme::panel(), 0.03), 0.),
            linear_color_stop(theme::panel(), 1.),
        ))
}

/// A backlit LCD label: devices get up to two lines, streams app name over media title.
/// It is also the grip for dragging the strip to another place in its section.
fn scribble(
    node: NodeId,
    grip: Grip,
    subtitle: Option<String>,
    full: impl Into<SharedString>,
) -> impl IntoElement {
    let ink = ink_on(grip.accent);
    let title = title(grip.title.clone());
    let body = match subtitle {
        Some(subtitle) => div().child(title.truncate()).child(
            div()
                .w(px(SCRIBBLE_TEXT_W))
                .text_size(px(9.))
                .line_height(px(12.))
                .text_center()
                .truncate()
                .text_color(ink.opacity(0.7))
                .child(subtitle),
        ),
        None => title.line_clamp(2).text_ellipsis(),
    };
    plate(grip.accent)
        .id(("scribble", key(node)))
        .tooltip(tooltip::text(full))
        .cursor(CursorStyle::OpenHand)
        .on_drag(grip, |grip, _, window, cx| {
            // The drag inherits the label's open hand; it only exists once this returns.
            window.defer(cx, |window, cx| {
                cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
            });
            cx.new(|_| Ghost {
                title: grip.title.clone(),
                accent: grip.accent,
            })
        })
        .child(body)
}

/// The lit face of a scribble strip.
fn plate(accent: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .justify_center()
        .h(px(32.))
        .px(px(3.))
        .rounded(px(2.))
        .border_1()
        .border_color(theme::darken(accent, 0.5))
        .bg(linear_gradient(
            180.,
            linear_color_stop(accent, 0.),
            linear_color_stop(theme::darken(accent, 0.18), 1.),
        ))
        .text_color(ink_on(accent))
}

fn ink_on(accent: Hsla) -> Hsla {
    theme::legible_on(accent, theme::text(), theme::ink())
}

fn title(text: SharedString) -> Div {
    div()
        .w(px(SCRIBBLE_TEXT_W))
        .text_size(px(10.))
        .line_height(px(12.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_center()
        .overflow_hidden()
        .child(text)
}

fn controls(
    console: &Console,
    node: NodeId,
    accent: Hsla,
    muted: bool,
    cx: &mut Context<Console>,
) -> impl IntoElement {
    let entity: Entity<Console> = cx.entity();
    let volume = console.mixer.volume(node);
    let balance = volume
        .filter(|v| v.has_balance())
        .and(console.shown(node, Control::Balance));
    let position = console.shown(node, Control::Fader);
    let dragging = console
        .drag
        .is_some_and(|d| d.node == node && d.control == Control::Fader);
    let level = match (dragging, position, volume) {
        (true, Some(p), _) => Some(Volume::from_fader(p)),
        (_, _, Some(v)) => Some(v.overall()),
        _ => None,
    };
    let panning = console
        .drag
        .filter(|d| d.node == node && d.control == Control::Balance)
        .map(|d| d.value);
    let peak = console.mixer.peaks.get(&node).copied().unwrap_or(0.);
    let knob_row = match balance {
        Some(balance) => knob::render(node, balance, accent, entity.clone()).into_any_element(),
        None => div()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(8.5))
            .text_color(theme::text_faint())
            .child(format::channel_layout(
                volume.map_or(1, |v| v.channels().len()),
            ))
            .into_any_element(),
    };
    let mute = theme::backlit_button(("mute", key(node)), "MUTE", theme::mute(), muted).on_click(
        cx.listener(move |console, _, _, cx| {
            console.send(console.mixer.toggle_mute(node));
            cx.notify();
        }),
    );
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(5.))
        .child(knob_row)
        .child(fader::render(
            Fader {
                node,
                position: volume.and(position),
                peak,
                muted,
                accent,
            },
            entity,
        ))
        .child(readout(level, panning))
        .child(mute)
}

/// Shows the fader level, or the balance while the knob is held.
fn readout(level: Option<Volume>, panning: Option<f32>) -> impl IntoElement {
    let (db, percent) = match (panning, level) {
        (Some(balance), _) => (format::balance(balance), "BAL".into()),
        (None, Some(v)) => (format!("{} dB", format::db(v)), format::percent(v)),
        (None, None) => ("FIXED".into(), String::new()),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .py(px(2.))
        .rounded(px(2.))
        .border_1()
        .border_color(theme::shadow())
        .bg(theme::recess())
        .font_family(theme::mono_font())
        .child(
            div()
                .text_size(px(11.))
                .line_height(px(13.))
                .text_color(theme::lcd())
                .child(db),
        )
        .child(
            div()
                .text_size(px(8.5))
                .line_height(px(10.))
                .text_color(theme::lcd().opacity(0.5))
                .child(percent),
        )
}
