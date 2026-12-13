//! The rotary balance knob with an LED-style arc showing the lean.

use gpui::{
    BorderStyle, Bounds, CursorStyle, DispatchPhase, Entity, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, PathBuilder, Pixels, Point, canvas, div, linear_color_stop, linear_gradient,
    point, prelude::*, px, quad, size,
};

use super::gesture::{self, KNOB_STOP_DEG};
use super::theme;
use super::{Console, Control};
use crate::domain::model::NodeId;

const KNOB: f32 = 24.;
const RING: f32 = 13.5;

pub fn render(
    node: NodeId,
    balance: f32,
    accent: Hsla,
    console: Entity<Console>,
) -> impl IntoElement {
    let side = |label: &'static str| {
        div()
            .w(px(10.))
            .text_size(px(8.5))
            .text_color(theme::text_faint())
            .child(label)
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(32.))
        .child(side("L"))
        .child(dial(node, balance, accent, console))
        .child(side("R"))
}

fn dial(node: NodeId, balance: f32, accent: Hsla, console: Entity<Console>) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let center = bounds.center();
            paint_ring(center, balance, accent, window);
            let knob = theme::knob();
            let body = Bounds::centered_at(center, size(px(KNOB - 6.), px(KNOB - 6.)));
            window.paint_quad(quad(
                body,
                px((KNOB - 6.) / 2.),
                linear_gradient(
                    180.,
                    linear_color_stop(theme::lighten(knob, 0.13), 0.),
                    linear_color_stop(theme::darken(knob, 0.4), 1.),
                ),
                px(1.),
                theme::darken(knob, 0.83),
                BorderStyle::Solid,
            ));
            let angle = gesture::knob_angle(balance).to_radians();
            let tip = polar(center, px(KNOB / 2. - 5.), angle);
            let mut pointer = PathBuilder::stroke(px(2.));
            pointer.move_to(polar(center, px(2.), angle));
            pointer.line_to(tip);
            if let Ok(path) = pointer.build() {
                window.paint_path(path, theme::text());
            }
            window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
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
                        console.reset(node, Control::Balance, cx);
                    } else {
                        console.begin_drag(node, Control::Balance, event.position.y, 0., cx);
                    }
                });
            });
        },
    )
    .size(px(RING * 2. + 2.))
}

/// Twelve o'clock is angle zero; positive angles turn clockwise.
fn polar(center: Point<Pixels>, radius: Pixels, angle: f32) -> Point<Pixels> {
    point(
        center.x + radius * angle.sin(),
        center.y - radius * angle.cos(),
    )
}

fn arc(center: Point<Pixels>, from: f32, to: f32, width: f32) -> Option<gpui::Path> {
    let radius = px(RING - width / 2.);
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(polar(center, radius, from));
    path.arc_to(
        point(radius, radius),
        px(0.),
        (to - from).abs() > std::f32::consts::PI,
        to > from,
        polar(center, radius, to),
    );
    path.build().ok()
}

fn paint_ring(center: Point<Pixels>, balance: f32, accent: Hsla, window: &mut gpui::Window) {
    let stop = KNOB_STOP_DEG.to_radians();
    if let Some(track) = arc(center, -stop, stop, 2.) {
        window.paint_path(track, theme::recess());
    }
    let angle = gesture::knob_angle(balance).to_radians();
    if angle.abs() > 0.03 {
        let (from, to) = if angle < 0. { (angle, 0.) } else { (0., angle) };
        if let Some(lit) = arc(center, from, to, 2.) {
            window.paint_path(lit, accent);
        }
    }
    let notch = Bounds::centered_at(
        point(center.x, center.y - px(RING - 1.)),
        size(px(2.), px(2.)),
    );
    window.paint_quad(gpui::fill(notch, theme::text_dim()));
}
