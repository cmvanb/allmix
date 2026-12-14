//! The rotary balance knob with an LED-style arc showing the lean, flanked by L and R.

use gpui::{
    CursorStyle, DispatchPhase, Entity, HitboxBehavior, Hsla, MouseButton, MouseDownEvent, canvas,
    prelude::*, px,
};

use super::gesture::{self, KNOB_STOP_DEG};
use super::layout::{KNOB_ROW_H, Rect};
use super::paint::{self, Align, Border, Fill, Lettering, Radii, Shape, Text};
use super::{Console, Control, format, theme};
use crate::domain::model::NodeId;

const KNOB: f32 = 24.;
const RING: f32 = 13.5;
const DIAL: f32 = RING * 2. + 2.;
const SIDE_W: f32 = 10.;
const SIDE_GAP: f32 = 4.;
const SIDE: Lettering = Lettering::ui(8.5);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knob {
    pub node: NodeId,
    /// `None` when the channels have no left/right pair to balance.
    pub balance: Option<f32>,
    pub channels: usize,
    pub accent: Hsla,
}

const ROW_W: f32 = SIDE_W + SIDE_GAP + DIAL + SIDE_GAP + SIDE_W;

/// Left edges of L, the dial and R, snapped like the flex layout this row once had.
fn columns(row: Rect, scale_factor: f32) -> [f32; 3] {
    let left = row.x + (row.w - ROW_W) / 2.;
    let dial = left + SIDE_W + SIDE_GAP;
    [left, dial, dial + DIAL + SIDE_GAP].map(|x| paint::snap(x, scale_factor))
}

/// The dial's square in a knob row.
fn dial(row: Rect, scale_factor: f32) -> Rect {
    let y = paint::snap(row.y + (row.h - DIAL) / 2., scale_factor);
    Rect::new(columns(row, scale_factor)[1], y, DIAL, DIAL)
}

/// A line box of the side labels, centered in the row.
fn line_box(row: Rect, x: f32, w: f32, scale_factor: f32) -> Rect {
    let line = SIDE.line_height();
    let y = paint::snap(row.y + (row.h - line) / 2., scale_factor);
    Rect::new(x, y, w, line)
}

/// What the knob row shows: the dial between L and R, or the channel layout.
pub fn display(knob: &Knob, row: Rect, scale_factor: f32) -> Vec<Shape> {
    let Some(balance) = knob.balance else {
        let rect = line_box(row, row.x, row.w, scale_factor);
        let label = format::channel_layout(knob.channels);
        return vec![Shape::Text(
            Text::new(rect, label, SIDE, theme::text_faint()).align(Align::Center),
        )];
    };
    let [left, _, right] = columns(row, scale_factor);
    let side = |x: f32, label: &str| {
        Shape::Text(Text::new(
            line_box(row, x, SIDE_W, scale_factor),
            label,
            SIDE,
            theme::text_faint(),
        ))
    };
    let mut shapes = vec![side(left, "L")];
    let center = dial(row, scale_factor).center();
    shapes.extend(dial_shapes(center, balance, knob.accent));
    shapes.push(side(right, "R"));
    shapes
}

fn dial_shapes(center: (f32, f32), balance: f32, accent: Hsla) -> Vec<Shape> {
    let stop = KNOB_STOP_DEG.to_radians();
    let arc = |from: f32, to: f32, color: Hsla| Shape::Arc {
        center,
        radius: RING - 1.,
        from,
        to,
        width: 2.,
        color,
    };
    let mut shapes = vec![arc(-stop, stop, theme::recess())];
    let angle = gesture::knob_angle(balance).to_radians();
    if angle.abs() > 0.03 {
        let (from, to) = if angle < 0. { (angle, 0.) } else { (0., angle) };
        shapes.push(arc(from, to, accent));
    }
    shapes.push(Shape::fill(
        Rect::new(center.0 - 1., center.1 - (RING - 1.) - 1., 2., 2.),
        theme::text_dim(),
    ));
    let color = theme::knob();
    let body = KNOB - 6.;
    shapes.push(Shape::Rect {
        rect: Rect::new(center.0 - body / 2., center.1 - body / 2., body, body),
        radii: Radii::all(body / 2.),
        fill: Fill::Vertical(theme::lighten(color, 0.13), theme::darken(color, 0.4)),
        border: Some(Border {
            width: 1.,
            color: theme::darken(color, 0.83),
        }),
    });
    shapes.push(Shape::Line {
        from: paint::polar(center, 2., angle),
        to: paint::polar(center, KNOB / 2. - 5., angle),
        width: 2.,
        color: theme::text(),
    });
    shapes
}

pub fn render(knob: Knob, console: Entity<Console>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let dial = dial(paint::rect(bounds), window.scale_factor());
            knob.balance
                .map(|_| window.insert_hitbox(paint::bounds(dial), HitboxBehavior::Normal))
        },
        move |bounds, hitbox, window, cx| {
            let shapes = display(&knob, paint::rect(bounds), window.scale_factor());
            paint::paint(&shapes, window, cx);
            let Some(hitbox) = hitbox else {
                return;
            };
            let node = knob.node;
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
    .w_full()
    .h(px(KNOB_ROW_H))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knob(balance: Option<f32>) -> Knob {
        Knob {
            node: NodeId::Device(crate::domain::model::DeviceId {
                direction: crate::domain::model::Direction::Output,
                index: 1,
            }),
            balance,
            channels: 1,
            accent: theme::accent(crate::domain::view::Section::Outputs),
        }
    }

    fn pointer(shapes: &[Shape]) -> Option<((f32, f32), (f32, f32))> {
        shapes.iter().find_map(|s| match s {
            Shape::Line { from, to, .. } => Some((*from, *to)),
            _ => None,
        })
    }

    fn texts(shapes: &[Shape]) -> Vec<&str> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_pointer_turns_with_the_balance_about_the_dial_center() {
        let row = Rect::new(6., 60., 76., KNOB_ROW_H);
        let (cx, cy) = dial(row, 1.).center();
        assert!((cx - row.center().0).abs() <= 0.5 && (cy - row.center().1).abs() <= 0.5);
        let centered = pointer(&display(&knob(Some(0.)), row, 1.));
        let (from, to) = centered.unwrap_or_default();
        assert!((from.0 - cx).abs() < 1e-4 && (to.0 - cx).abs() < 1e-4);
        assert!(to.1 < from.1 && from.1 < cy);
        let (_, right) = pointer(&display(&knob(Some(1.)), row, 1.)).unwrap_or_default();
        assert!(right.0 > cx && right.1 > cy);
        assert_eq!(texts(&display(&knob(Some(0.)), row, 1.)), ["L", "R"]);
    }

    #[test]
    fn the_row_lands_on_whole_pixels_like_the_layout_it_replaces() {
        let row = Rect::new(6., 60., 76., KNOB_ROW_H);
        let shapes = display(&knob(Some(0.)), row, 1.);
        let lefts: Vec<f32> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t.rect.x),
                _ => None,
            })
            .collect();
        assert_eq!(lefts, [15., 62.]);
        let body = shapes.iter().find_map(|s| match s {
            Shape::Rect { rect, .. } if rect.w == KNOB - 6. => Some(*rect),
            _ => None,
        });
        assert_eq!(body.map(|r| r.center()), Some((43.5, 75.5)));
    }

    #[test]
    fn channels_without_a_pair_show_their_layout_instead() {
        let row = Rect::new(6., 60., 76., KNOB_ROW_H);
        let shapes = display(&knob(None), row, 1.);
        assert_eq!(pointer(&shapes), None);
        assert_eq!(texts(&shapes), ["MONO"]);
    }
}
