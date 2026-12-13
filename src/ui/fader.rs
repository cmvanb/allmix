//! The vertical fader: dB scale, slot with cap, and LED meter ladder.

use gpui::{
    BorderStyle, Bounds, BoxShadow, Corners, CursorStyle, DispatchPhase, Entity, Font, FontWeight,
    Hitbox, HitboxBehavior, Hsla, MouseButton, MouseDownEvent, Pixels, ScrollDelta, ScrollEvent,
    TextAlign, TextRun, Window, canvas, div, font, linear_color_stop, linear_gradient, point,
    prelude::*, px, quad, size,
};

use super::scale::{self, Zone};
use super::theme;
use super::{Console, Control};
use crate::domain::model::NodeId;

const CAP_H: f32 = 36.;
const CAP_W: f32 = 26.;
const TRACK_W: f32 = 30.;
const SCALE_W: f32 = 20.;
const METER_W: f32 = 7.;
const SEGMENT_PITCH: f32 = 5.;
const LABEL_H: f32 = 12.;
/// Closest two scale labels may sit, center to center.
const LABEL_GAP: f32 = 11.;
/// Pixels of a smooth (touchpad) scroll that count as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 24.;
/// GPUI's Linux backends report each wheel notch as this many lines.
const LINES_PER_NOTCH: f32 = 3.;

pub struct Fader {
    pub node: NodeId,
    /// `None` when the stream's volume cannot be set.
    pub position: Option<f32>,
    pub peak: f32,
    pub muted: bool,
    pub accent: Hsla,
}

pub fn render(fader: Fader, console: Entity<Console>) -> impl IntoElement {
    let inset = px(CAP_H / 2.);
    div()
        .flex()
        .flex_1()
        .min_h(px(120.))
        .justify_center()
        .gap(px(3.))
        .child(scale_labels())
        .child(track(&fader, console))
        .child(
            div()
                .py(inset - px(2.))
                .child(meter(fader.peak, fader.muted)),
        )
}

fn scale_labels() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, cx| {
            let travel = bounds.size.height - px(CAP_H);
            let top = bounds.top() + px(CAP_H / 2.);
            for tick in scale::legible_ticks(travel.as_f32(), LABEL_GAP) {
                let (color, weight) = if tick.unity {
                    (theme::text(), FontWeight::BOLD)
                } else {
                    (theme::text_faint(), FontWeight::NORMAL)
                };
                let run = TextRun {
                    len: tick.label.len(),
                    font: Font {
                        weight,
                        ..font(theme::mono_font())
                    },
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line =
                    window
                        .text_system()
                        .shape_line(tick.label.into(), px(8.5), &[run], None);
                let y = top + travel * (1. - tick.position) - px(LABEL_H / 2.);
                let origin = point(bounds.left(), y);
                let width = Some(bounds.size.width);
                let _ = line.paint(origin, px(LABEL_H), TextAlign::Right, width, window, cx);
            }
        },
    )
    .w(px(SCALE_W))
    .h_full()
}

fn track(fader: &Fader, console: Entity<Console>) -> impl IntoElement {
    let node = fader.node;
    let position = fader.position;
    let accent = fader.accent;
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let travel = bounds.size.height - px(CAP_H);
            paint_slot(bounds, travel, position.is_some(), window);
            if let Some(position) = position {
                let center_y = bounds.top() + px(CAP_H / 2.) + travel * (1. - position);
                paint_cap(point(bounds.center().x, center_y), accent, window);
                window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
                listen(node, hitbox, travel, console, window);
            }
        },
    )
    .w(px(TRACK_W))
    .h_full()
}

fn listen(
    node: NodeId,
    hitbox: Hitbox,
    travel: Pixels,
    console: Entity<Console>,
    window: &mut Window,
) {
    window.on_mouse_event({
        let console = console.clone();
        let hitbox = hitbox.clone();
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || event.button != MouseButton::Left
                || !hitbox.is_hovered(window)
            {
                return;
            }
            cx.stop_propagation();
            console.update(cx, |console, cx| {
                if event.click_count >= 2 {
                    console.reset(node, Control::Fader, cx);
                } else {
                    let travel = travel.as_f32();
                    console.begin_drag(node, Control::Fader, event.position.y, travel, cx);
                }
            });
        }
    });
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
            return;
        }
        cx.stop_propagation();
        let notches = match event.delta {
            ScrollDelta::Lines(lines) => lines.y / LINES_PER_NOTCH,
            ScrollDelta::Pixels(pixels) => pixels.y.as_f32() / PIXELS_PER_NOTCH,
        };
        console.update(cx, |console, _| console.nudge(node, notches));
    });
}

fn paint_slot(bounds: Bounds<Pixels>, travel: Pixels, enabled: bool, window: &mut Window) {
    let top = bounds.top() + px(CAP_H / 2.);
    let cx = bounds.center().x;
    for tick in scale::legible_ticks(travel.as_f32(), LABEL_GAP) {
        let y = top + travel * (1. - tick.position);
        let color = if tick.unity {
            theme::text_dim()
        } else {
            theme::text_faint().opacity(0.55)
        };
        let width = bounds.size.width / 2. - px(5.);
        for x in [bounds.left() + px(1.), cx + px(4.)] {
            window.paint_quad(gpui::fill(
                Bounds::new(point(x, y), size(width, px(1.))),
                color,
            ));
        }
    }
    let slot = Bounds::new(
        point(cx - px(2.5), top - px(4.)),
        size(px(5.), travel + px(8.)),
    );
    let fill = if enabled {
        theme::recess()
    } else {
        theme::recess().opacity(0.4)
    };
    window.paint_quad(quad(
        slot,
        px(2.5),
        fill,
        px(1.),
        theme::shadow(),
        BorderStyle::Solid,
    ));
}

fn paint_cap(center: gpui::Point<Pixels>, accent: Hsla, window: &mut Window) {
    let cap = theme::fader_cap();
    let bounds = Bounds::centered_at(center, size(px(CAP_W), px(CAP_H)));
    let radius = Corners::all(px(3.));
    window.paint_drop_shadows(
        bounds,
        radius,
        &[BoxShadow {
            color: theme::shadow().opacity(0.7),
            offset: point(px(0.), px(4.)),
            blur_radius: px(5.),
            spread_radius: px(0.),
            inset: false,
        }],
    );
    window.paint_quad(quad(
        bounds,
        radius,
        linear_gradient(
            180.,
            linear_color_stop(theme::lighten(cap, 0.68), 0.),
            linear_color_stop(theme::darken(cap, 0.29), 1.),
        ),
        px(1.),
        theme::darken(cap, 0.84),
        BorderStyle::Solid,
    ));
    let lower = Bounds::new(
        point(bounds.left() + px(1.), center.y),
        size(px(CAP_W - 2.), px(CAP_H / 2. - 1.)),
    );
    window.paint_quad(quad(
        lower,
        Corners {
            top_left: px(0.),
            top_right: px(0.),
            bottom_left: px(2.),
            bottom_right: px(2.),
        },
        linear_gradient(
            180.,
            linear_color_stop(theme::darken(cap, 0.14), 0.),
            linear_color_stop(theme::darken(cap, 0.47), 1.),
        ),
        px(0.),
        theme::shadow(),
        BorderStyle::Solid,
    ));
    for offset in [-12., -8., -4., 5., 9., 13.] {
        let y = center.y + px(offset);
        let groove = Bounds::new(
            point(bounds.left() + px(4.), y),
            size(px(CAP_W - 8.), px(1.)),
        );
        window.paint_quad(gpui::fill(groove, theme::shadow().opacity(0.22)));
        window.paint_quad(gpui::fill(
            groove + point(px(0.), px(1.)),
            theme::lighten(cap, 0.9).opacity(0.18),
        ));
    }
    let line = Bounds::new(
        point(bounds.left() + px(1.), center.y - px(1.)),
        size(px(CAP_W - 2.), px(2.)),
    );
    window.paint_quad(gpui::fill(line, accent));
}

fn meter(peak: f32, muted: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let segments = ((bounds.size.height.as_f32() / SEGMENT_PITCH) as usize).max(8);
            let pitch = bounds.size.height / segments as f32;
            let lit = scale::lit_segments(peak, segments);
            window.paint_quad(gpui::fill(bounds.dilate(px(1.)), theme::recess()));
            for segment in 0..segments {
                let color = match scale::zone(segment, segments) {
                    Zone::Safe => theme::meter_low(),
                    Zone::Hot => theme::meter_mid(),
                    Zone::Clip => theme::meter_high(),
                };
                let color = if segment >= lit {
                    color.opacity(0.09)
                } else if muted {
                    color.opacity(0.35)
                } else {
                    color
                };
                let y = bounds.bottom() - pitch * (segment + 1) as f32;
                let rect = Bounds::new(
                    point(bounds.left(), y + px(0.5)),
                    size(bounds.size.width, pitch - px(1.5)),
                );
                window.paint_quad(gpui::fill(rect, color));
            }
        },
    )
    .w(px(METER_W))
    .h_full()
}
