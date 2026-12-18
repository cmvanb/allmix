//! One channel strip: scribble strip, setup, balance, fader, readout and keys.

use gpui::{
    Anchor, AnyElement, BoxShadow, Context, CursorStyle, Div, Hsla, MouseButton, MouseDownEvent,
    Stateful, div, point, prelude::*, px,
};

use super::fader::{self, Fader};
use super::knob::{self, Knob};
use super::layout::{
    BORDER, GAP, INNER_W, KEY_H, Kind, PAD, READOUT_H, ROUTE_H, SCRIBBLE_H, SETUP_H, STRIP_W,
};
use super::paint::Lettering;
use super::{Console, Control, Menu, format, menu, route, setup, theme, tooltip};
use crate::domain::model::{
    Availability, Command, DeviceId, Direction, NodeId, Stream, StreamId, StreamKind,
};
use crate::domain::routing::DeviceName;
use crate::domain::view::{Section, Strip};
use crate::domain::volume::Volume;

pub const CARD_RADIUS: f32 = 4.;
pub const PLATE_RADIUS: f32 = 2.;
pub const PLATE_PAD_X: f32 = 3.;
/// The scribble strip's width inside its border and padding.
pub const SCRIBBLE_TEXT_W: f32 = INNER_W - 2. * BORDER - 2. * PLATE_PAD_X;
pub const TARGET_W: f32 = STRIP_W - 10. - 14.;
/// A key label's room inside the key's border and padding.
pub const KEY_TEXT_W: f32 = INNER_W - 2. * BORDER - 2. * theme::KEY_PAD_X;
pub const READOUT_RADIUS: f32 = 2.;
pub const READOUT_PAD_Y: f32 = 2.;

pub const TITLE: Lettering = Lettering::ui(10.).bold().leading(12.);
pub const SUBTITLE: Lettering = Lettering::ui(9.).leading(12.);
pub const SETUP_LABEL: Lettering = Lettering::ui(8.5).bold();
pub const KEY_LABEL: Lettering = Lettering::ui(10.).bold();
pub const VERB: Lettering = Lettering::ui(7.5).bold();
pub const TARGET: Lettering = Lettering::ui(9.5);
pub const LEVEL: Lettering = Lettering::mono(11.).leading(13.);
pub const PERCENT: Lettering = Lettering::mono(8.5).leading(10.);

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

pub const SETUP_TEXT: &str = "SETUP";
pub const DEFAULT_TEXT: &str = "DEFAULT";
pub const MUTE_TEXT: &str = "MUTE";

/// The route key's top line: the routing verb, marked as opening a menu.
pub fn verb_text(verb: &str) -> String {
    format!("{verb} ▾")
}

/// The keys under the controls, which differ between devices and streams.
#[derive(Debug, Clone, PartialEq)]
pub enum Keys {
    Device {
        setup_open: bool,
        is_default: bool,
    },
    Stream {
        verb: &'static str,
        hint: &'static str,
        target: String,
        route_open: bool,
    },
}

/// What a strip shows. The live strip and its lifted image are both drawn from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub node: NodeId,
    pub section: Section,
    pub key: String,
    pub accent: Hsla,
    /// The scribble strip's light, dimmed when the device's port is unplugged.
    pub backlight: Hsla,
    pub title: String,
    /// Streams show their media title under the app name.
    pub subtitle: Option<String>,
    pub tooltip: String,
    pub knob: Knob,
    pub fader: Fader,
    pub level: String,
    pub percent: String,
    pub muted: bool,
    pub keys: Keys,
}

impl Face {
    pub fn of(console: &Console, strip: Strip) -> Face {
        let node = strip.node();
        let section = Section::of(node);
        let accent = theme::accent(section);
        let mut face = Face {
            node,
            section,
            key: strip.key().to_owned(),
            accent,
            backlight: accent,
            title: String::new(),
            subtitle: None,
            tooltip: String::new(),
            knob: Knob {
                node,
                balance: None,
                channels: 1,
                accent,
            },
            fader: Fader {
                node,
                position: None,
                peak: 0.,
                muted: false,
                accent,
            },
            level: String::new(),
            percent: String::new(),
            muted: false,
            keys: Keys::Device {
                setup_open: false,
                is_default: false,
            },
        };
        match strip {
            Strip::Device(device) => {
                let port = device
                    .active_port
                    .as_deref()
                    .and_then(|active| device.ports.iter().find(|p| p.name == active));
                let unplugged = port.is_some_and(|p| p.availability == Availability::Unplugged);
                face.tooltip = match port {
                    Some(p) if unplugged => {
                        format!("{}\n{} (unplugged)", device.description, p.description)
                    }
                    Some(p) => format!("{}\n{}", device.description, p.description),
                    None => device.description.clone(),
                };
                if unplugged {
                    face.backlight = theme::darken(accent, 0.45);
                }
                face.title = format::short_name(&device.description);
                face.muted = device.muted;
                face.keys = Keys::Device {
                    setup_open: console.menu == Some(Menu::Settings(device.id)),
                    is_default: console.mixer.is_default(device.id),
                };
            }
            Strip::Stream(Stream {
                id,
                kind: StreamKind::Send(send),
                muted,
                ..
            }) => {
                let from = console
                    .mixer
                    .device_named(&send.from)
                    .map_or(send.from.name.as_str(), |d| d.description.as_str());
                let to = console
                    .mixer
                    .device_named(&DeviceName::output(send.to.clone()))
                    .map_or(send.to.as_str(), |d| d.description.as_str());
                face.tooltip = format!("{from}\nSends to {to}");
                face.title = format::short_name(from);
                face.subtitle = Some("Send".into());
                face.muted = *muted;
                face.keys = Keys::Stream {
                    verb: "SENDS TO",
                    hint: "Sends to",
                    target: format::short_name(to),
                    route_open: console.menu == Some(Menu::Route(*id)),
                };
            }
            Strip::Stream(stream) => {
                let (verb, hint) = match stream.id.direction {
                    Direction::Output => ("PLAYS ON", "Plays on"),
                    Direction::Input => ("RECORDS FROM", "Records from"),
                };
                face.tooltip = if stream.title.is_empty() {
                    stream.app_name.clone()
                } else {
                    format!("{}\n{}", stream.app_name, stream.title)
                };
                face.title = stream.app_name.clone();
                face.subtitle = Some(stream.title.clone());
                face.muted = stream.muted;
                face.keys = Keys::Stream {
                    verb,
                    hint,
                    target: stream
                        .device
                        .and_then(|d| console.mixer.devices.get(&d))
                        .map(|d| format::short_name(&d.description))
                        .unwrap_or_else(|| "—".into()),
                    route_open: console.menu == Some(Menu::Route(stream.id)),
                };
            }
        }
        face.controls(console);
        face
    }

    fn controls(&mut self, console: &Console) {
        let node = self.node;
        let volume = console.mixer.volume(node);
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
        self.knob.balance = volume
            .filter(|v| v.has_balance())
            .and(console.shown(node, Control::Balance));
        self.knob.channels = volume.map_or(1, |v| v.channels().len());
        self.fader.position = volume.and(position);
        self.fader.peak = console.meters.level(node);
        self.fader.muted = self.muted;
        (self.level, self.percent) = match (panning, level) {
            (Some(balance), _) => (format::balance(balance), "BAL".into()),
            (None, Some(v)) => (format!("{} dB", format::db(v)), format::percent(v)),
            (None, None) => ("FIXED".into(), String::new()),
        };
    }

    pub fn kind(&self) -> Kind {
        match self.keys {
            Keys::Device { .. } => Kind::Device,
            Keys::Stream { .. } => Kind::Stream,
        }
    }
}

/// `index` is the strip's place in its section; strips slide from it while one is carried.
pub fn render(
    console: &Console,
    strip: Strip,
    index: usize,
    cx: &mut Context<Console>,
) -> AnyElement {
    let face = Face::of(console, strip);
    let shift = console.carry.shift(face.node, index);
    if console
        .carry
        .carried()
        .is_some_and(|grip| grip.node == face.node)
    {
        return socket(face.node).left(px(shift)).into_any_element();
    }
    let body = match &face.keys {
        Keys::Device { .. } => device(console, &face, index, cx),
        Keys::Stream { .. } => stream(console, &face, index, cx),
    };
    body.left(px(shift)).into_any_element()
}

/// The empty bay a carried strip left behind.
fn socket(node: NodeId) -> Stateful<Div> {
    div()
        .id(("socket", key(node)))
        .relative()
        .flex_none()
        .w(px(STRIP_W))
        .h_full()
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(theme::darken(theme::panel_edge(), 0.35))
        .bg(theme::lighten(theme::recess(), 0.02))
        .shadow(vec![BoxShadow {
            color: theme::shadow().opacity(0.85),
            offset: point(px(0.), px(3.)),
            blur_radius: px(10.),
            spread_radius: px(1.),
            inset: true,
        }])
}

fn device(
    console: &Console,
    face: &Face,
    index: usize,
    cx: &mut Context<Console>,
) -> Stateful<Div> {
    let Keys::Device {
        setup_open,
        is_default,
    } = face.keys
    else {
        return frame(face);
    };
    let NodeId::Device(id) = face.node else {
        return frame(face);
    };
    let setup = theme::backlit_button(
        ("setup", key(face.node)),
        SETUP_TEXT,
        theme::text_dim(),
        setup_open,
    )
    .h(px(SETUP_H))
    .text_size(px(SETUP_LABEL.size))
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |console, _, _, cx| {
            console.toggle_menu(Menu::Settings(id), setup_open, cx)
        }),
    );
    let device = console.mixer.devices.get(&id);
    let setup =
        div()
            .h(px(SETUP_H))
            .child(setup)
            .when_some(device.filter(|_| setup_open), |d, device| {
                d.child(menu::popover(
                    setup::render(console, device, cx),
                    Anchor::TopLeft,
                ))
            });
    let default = theme::backlit_button(
        ("default", key(face.node)),
        DEFAULT_TEXT,
        theme::default(),
        is_default,
    )
    .h(px(KEY_H))
    .on_click(cx.listener(move |console, _, _, cx| {
        console.send(Some(Command::SetDefault(id)));
        cx.notify();
    }));
    frame(face)
        .child(scribble(face, index, cx))
        .child(setup)
        .child(controls(face, cx))
        .child(default)
}

fn stream(
    console: &Console,
    face: &Face,
    index: usize,
    cx: &mut Context<Console>,
) -> Stateful<Div> {
    let Keys::Stream {
        verb,
        hint,
        ref target,
        route_open,
    } = face.keys
    else {
        return frame(face);
    };
    let NodeId::Stream(id) = face.node else {
        return frame(face);
    };
    let name = div()
        .w(px(TARGET_W))
        .truncate()
        .text_size(px(TARGET.size))
        .line_height(px(TARGET.line_height()))
        .font_weight(TARGET.weight())
        .child(target.clone());
    let route = theme::backlit_button(
        ("route", key(face.node)),
        verb_text(verb),
        face.accent,
        route_open,
    )
    .h(px(ROUTE_H))
    .flex_col()
    .items_start()
    .text_size(px(VERB.size))
    .line_height(px(VERB.line_height()))
    .child(name)
    .when(!route_open, |b| {
        b.tooltip(tooltip::text(format!("{hint} {target}")))
    })
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |console, _, _, cx| console.toggle_menu(Menu::Route(id), route_open, cx)),
    );
    let stream = console.mixer.streams.get(&id).filter(|_| route_open);
    let menu = stream.map(|stream| {
        div().absolute().left_0().top_0().child(menu::popover(
            route::render(console, stream, cx),
            Anchor::BottomLeft,
        ))
    });
    let route = div().relative().h(px(ROUTE_H)).child(route).children(menu);
    frame(face)
        .child(scribble(face, index, cx))
        .child(controls(face, cx))
        .child(route)
}

/// The strip body.
fn frame(face: &Face) -> Stateful<Div> {
    let card = theme::card_face();
    div()
        .id(("strip", key(face.node)))
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(STRIP_W))
        .h_full()
        .gap(px(GAP))
        .p(px(PAD))
        .rounded(px(CARD_RADIUS))
        .border_1()
        .border_color(card.border)
        .bg(card.background())
}

/// A backlit LCD label: devices get up to two lines, streams app name over media title.
/// Pressing it picks the strip up to move it within its section.
fn scribble(face: &Face, index: usize, cx: &mut Context<Console>) -> impl IntoElement {
    let plate = theme::plate_face(face.backlight);
    let title = title(face.title.clone());
    let body = match &face.subtitle {
        Some(subtitle) => div().child(title.truncate()).child(
            div()
                .w(px(SCRIBBLE_TEXT_W))
                .text_size(px(SUBTITLE.size))
                .line_height(px(SUBTITLE.line_height()))
                .font_weight(SUBTITLE.weight())
                .text_center()
                .truncate()
                .text_color(plate.ink.opacity(0.7))
                .child(subtitle.clone()),
        ),
        None => title.line_clamp(2).text_ellipsis(),
    };
    let node = face.node;
    let section = face.section;
    let strip_key = face.key.clone();
    div()
        .id(("scribble", key(node)))
        .flex()
        .flex_col()
        .justify_center()
        .h(px(SCRIBBLE_H))
        .px(px(PLATE_PAD_X))
        .rounded(px(PLATE_RADIUS))
        .border_1()
        .border_color(plate.border)
        .bg(plate.background())
        .text_color(plate.ink)
        .tooltip(tooltip::text(face.tooltip.clone()))
        .cursor(CursorStyle::OpenHand)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |console, event: &MouseDownEvent, _, cx| {
                console.press(node, section, &strip_key, index, event.position, cx);
            }),
        )
        .child(body)
}

fn title(text: String) -> Div {
    div()
        .w(px(SCRIBBLE_TEXT_W))
        .text_size(px(TITLE.size))
        .line_height(px(TITLE.line_height()))
        .font_weight(TITLE.weight())
        .text_center()
        .overflow_hidden()
        .child(text)
}

fn controls(face: &Face, cx: &mut Context<Console>) -> impl IntoElement {
    let entity = cx.entity();
    let node = face.node;
    let mute = theme::backlit_button(("mute", key(node)), MUTE_TEXT, theme::mute(), face.muted)
        .h(px(KEY_H))
        .on_click(cx.listener(move |console, _, _, cx| {
            console.send(console.mixer.toggle_mute(node));
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(GAP))
        .child(knob::render(face.knob, entity.clone()))
        .child(fader::render(face.fader, entity))
        .child(readout(&face.level, &face.percent))
        .child(mute)
}

/// Shows the fader level, or the balance while the knob is held.
fn readout(level: &str, percent: &str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .h(px(READOUT_H))
        .py(px(READOUT_PAD_Y))
        .rounded(px(READOUT_RADIUS))
        .border_1()
        .border_color(theme::shadow())
        .bg(theme::recess())
        .font_family(theme::mono_font())
        .child(
            div()
                .text_size(px(LEVEL.size))
                .line_height(px(LEVEL.line_height()))
                .text_color(theme::lcd())
                .child(level.to_owned()),
        )
        .child(
            div()
                .text_size(px(PERCENT.size))
                .line_height(px(PERCENT.line_height()))
                .text_color(theme::lcd().opacity(0.5))
                .child(percent.to_owned()),
        )
}
