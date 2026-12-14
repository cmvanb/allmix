//! The vertical fader: dB scale, slot with cap, and LED meter ladder.

use gpui::{
    CursorStyle, DispatchPhase, Entity, Hitbox, HitboxBehavior, Hsla, MouseButton, MouseDownEvent,
    Pixels, ScrollDelta, ScrollEvent, Window, canvas, prelude::*, px,
};

use super::layout::{FADER_MIN_H, Rect};
use super::paint::{self, Align, Border, Fill, Lettering, Radii, Shape, Text};
use super::scale::{self, Zone};
use super::theme;
use super::{Console, Control};
use crate::domain::model::NodeId;

const CAP_H: f32 = 36.;
const CAP_W: f32 = 26.;
const TRACK_W: f32 = 30.;
const SCALE_W: f32 = 20.;
const METER_W: f32 = 7.;
/// Space between the scale, the track and the meter.
const SPACING: f32 = 3.;
const SEGMENT_PITCH: f32 = 5.;
const LABEL_H: f32 = 12.;
const LABEL: Lettering = Lettering::mono(8.5).leading(LABEL_H);
/// Closest two scale labels may sit, center to center.
const LABEL_GAP: f32 = 11.;
/// Pixels of a smooth (touchpad) scroll that count as one wheel notch.
const PIXELS_PER_NOTCH: f32 = 24.;
/// GPUI's Linux backends report each wheel notch as this many lines.
const LINES_PER_NOTCH: f32 = 3.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fader {
    pub node: NodeId,
    /// `None` when the stream's volume cannot be set.
    pub position: Option<f32>,
    pub peak: f32,
    pub muted: bool,
    pub accent: Hsla,
}

/// Where the scale, the track and the meter sit in a fader's area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    pub scale: Rect,
    pub track: Rect,
    pub meter: Rect,
}

/// Parts snap to the device pixel grid as the flex layout they replace did.
pub fn parts(area: Rect, scale_factor: f32) -> Parts {
    let row = SCALE_W + SPACING + TRACK_W + SPACING + METER_W;
    let scale = Rect::new(area.x + (area.w - row) / 2., area.y, SCALE_W, area.h);
    let track = Rect::new(scale.right() + SPACING, area.y, TRACK_W, area.h);
    let inset = CAP_H / 2. - 2.;
    let meter = Rect::new(
        track.right() + SPACING,
        area.y + inset,
        METER_W,
        area.h - 2. * inset,
    );
    let snap = |rect| paint::snap_rect(rect, scale_factor);
    Parts {
        scale: snap(scale),
        track: snap(track),
        meter: snap(meter),
    }
}

/// What the fader in `area` shows: scale labels, tick marks, slot, cap and meter ladder.
pub fn display(fader: &Fader, area: Rect, scale_factor: f32) -> Vec<Shape> {
    let mut shapes = body(fader, area, scale_factor);
    shapes.extend(meter_display(fader, area, scale_factor));
    shapes
}

/// The meter ladder alone, which changes far more often than the rest of the fader.
pub fn meter_display(fader: &Fader, area: Rect, scale_factor: f32) -> Vec<Shape> {
    let mut shapes = Vec::new();
    meter(
        &mut shapes,
        parts(area, scale_factor).meter,
        fader.peak,
        fader.muted,
    );
    shapes
}

/// Everything the fader shows except the meter ladder.
pub fn body(fader: &Fader, area: Rect, scale_factor: f32) -> Vec<Shape> {
    let parts = parts(area, scale_factor);
    let travel = parts.track.h - CAP_H;
    let top = parts.track.y + CAP_H / 2.;
    let ticks = scale::legible_ticks(travel, LABEL_GAP);
    let mut shapes = Vec::new();
    for tick in &ticks {
        let (color, lettering) = if tick.unity {
            (theme::text(), LABEL.bold())
        } else {
            (theme::text_faint(), LABEL)
        };
        let y = top + travel * (1. - tick.position) - LABEL_H / 2.;
        let rect = Rect::new(parts.scale.x, y, parts.scale.w, LABEL_H);
        shapes.push(Shape::Text(
            Text::new(rect, tick.label, lettering, color).align(Align::Right),
        ));
    }
    slot(
        &mut shapes,
        parts.track,
        travel,
        &ticks,
        fader.position.is_some(),
    );
    if let Some(position) = fader.position {
        let center = (parts.track.center().0, top + travel * (1. - position));
        cap(&mut shapes, center, fader.accent);
    }
    shapes
}

fn slot(shapes: &mut Vec<Shape>, track: Rect, travel: f32, ticks: &[scale::Tick], enabled: bool) {
    let top = track.y + CAP_H / 2.;
    let cx = track.center().0;
    for tick in ticks {
        let y = top + travel * (1. - tick.position);
        let color = if tick.unity {
            theme::text_dim()
        } else {
            theme::text_faint().opacity(0.55)
        };
        let width = track.w / 2. - 5.;
        for x in [track.x + 1., cx + 4.] {
            shapes.push(Shape::fill(Rect::new(x, y, width, 1.), color));
        }
    }
    let fill = if enabled {
        theme::recess()
    } else {
        theme::recess().opacity(0.4)
    };
    shapes.push(Shape::Rect {
        rect: Rect::new(cx - 2.5, top - 4., 5., travel + 8.),
        radii: Radii::all(2.5),
        fill: Fill::Solid(fill),
        border: Some(Border {
            width: 1.,
            color: theme::shadow(),
        }),
    });
}

fn cap(shapes: &mut Vec<Shape>, center: (f32, f32), accent: Hsla) {
    let color = theme::fader_cap();
    let rect = Rect::new(center.0 - CAP_W / 2., center.1 - CAP_H / 2., CAP_W, CAP_H);
    shapes.push(Shape::Shadow {
        rect,
        radius: 3.,
        color: theme::shadow().opacity(0.7),
        offset: (0., 4.),
        blur: 5.,
    });
    shapes.push(Shape::Rect {
        rect,
        radii: Radii::all(3.),
        fill: Fill::Vertical(theme::lighten(color, 0.68), theme::darken(color, 0.29)),
        border: Some(Border {
            width: 1.,
            color: theme::darken(color, 0.84),
        }),
    });
    shapes.push(Shape::Rect {
        rect: Rect::new(rect.x + 1., center.1, CAP_W - 2., CAP_H / 2. - 1.),
        radii: Radii {
            top: 0.,
            bottom: 2.,
        },
        fill: Fill::Vertical(theme::darken(color, 0.14), theme::darken(color, 0.47)),
        border: None,
    });
    for offset in [-12., -8., -4., 5., 9., 13.] {
        let groove = Rect::new(rect.x + 4., center.1 + offset, CAP_W - 8., 1.);
        shapes.push(Shape::fill(groove, theme::shadow().opacity(0.22)));
        shapes.push(Shape::fill(
            Rect {
                y: groove.y + 1.,
                ..groove
            },
            theme::lighten(color, 0.9).opacity(0.18),
        ));
    }
    let line = Rect::new(rect.x + 1., center.1 - 1., CAP_W - 2., 2.);
    shapes.push(Shape::fill(line, accent));
}

fn meter(shapes: &mut Vec<Shape>, bounds: Rect, peak: f32, muted: bool) {
    let segments = ((bounds.h / SEGMENT_PITCH) as usize).max(8);
    let pitch = bounds.h / segments as f32;
    let lit = scale::lit_segments(peak, segments);
    shapes.push(Shape::fill(bounds.inset(-1.), theme::recess()));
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
        let rect = Rect::new(bounds.x, y + 0.5, bounds.w, pitch - 1.5);
        shapes.push(Shape::fill(rect, color));
    }
}

pub fn render(fader: Fader, console: Entity<Console>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let track = parts(paint::rect(bounds), window.scale_factor()).track;
            fader
                .position
                .map(|_| window.insert_hitbox(paint::bounds(track), HitboxBehavior::Normal))
        },
        move |bounds, hitbox, window, cx| {
            let area = paint::rect(bounds);
            let scale_factor = window.scale_factor();
            paint::paint(&display(&fader, area, scale_factor), window, cx);
            if let Some(hitbox) = hitbox {
                window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
                let travel = px(parts(area, scale_factor).track.h - CAP_H);
                listen(fader.node, hitbox, travel, console, window);
            }
        },
    )
    .flex_1()
    .min_h(px(FADER_MIN_H))
    .w_full()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_track_and_meter_sit_centered_side_by_side() {
        let area = Rect::new(6., 100., 76., 300.);
        let parts = parts(area, 1.);
        let row = SCALE_W + SPACING + TRACK_W + SPACING + METER_W;
        // GPUI snaps layout to device pixels, ties toward zero: 12.5 becomes 12.
        let left = 12.;
        assert_eq!(parts.scale.x, 6. + ((76. - row) / 2.).floor());
        assert_eq!(parts.scale, Rect::new(left, 100., SCALE_W, 300.));
        assert_eq!(parts.track.x, parts.scale.right() + SPACING);
        assert_eq!(parts.track.h, 300.);
        assert_eq!(parts.meter.x, parts.track.right() + SPACING);
        assert_eq!(parts.meter.w, METER_W);
        assert_eq!(parts.meter.y, 100. + CAP_H / 2. - 2.);
        assert_eq!(parts.meter.bottom(), 400. - CAP_H / 2. + 2.);
        let sharp = super::parts(area, 2.);
        assert_eq!(sharp.scale.x, 12.5);
    }

    fn fader(position: Option<f32>, peak: f32) -> Fader {
        Fader {
            node: NodeId::Device(crate::domain::model::DeviceId {
                direction: crate::domain::model::Direction::Output,
                index: 1,
            }),
            position,
            peak,
            muted: false,
            accent: theme::accent(crate::domain::view::Section::Outputs),
        }
    }

    fn caps(shapes: &[Shape]) -> Vec<Rect> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect { rect, .. } if rect.w == CAP_W && rect.h == CAP_H => Some(*rect),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_cap_centers_on_its_travel_position() {
        let area = Rect::new(0., 0., 76., 336.);
        let travel = 336. - CAP_H;
        let shapes = display(&fader(Some(0.25), 0.), area, 1.);
        let cap = caps(&shapes);
        assert_eq!(cap.len(), 1);
        assert_eq!(cap[0].center().1, CAP_H / 2. + travel * 0.75);
        assert_eq!(cap[0].center().0, parts(area, 1.).track.center().0);
        assert!(caps(&display(&fader(None, 0.), area, 1.)).is_empty());
    }

    #[test]
    fn the_meter_lights_its_peak_from_the_bottom() {
        let area = Rect::new(0., 0., 76., 336.);
        let meter = parts(area, 1.).meter;
        let peak = 10f32.powf(-20. / 20.);
        let segments = (meter.h / SEGMENT_PITCH) as usize;
        let lit_color = theme::meter_low();
        let lit = display(&fader(Some(0.5), peak), area, 1.)
            .iter()
            .filter(|s| {
                matches!(s, Shape::Rect { rect, fill: Fill::Solid(c), .. }
                    if rect.x == meter.x && *c == lit_color)
            })
            .count();
        assert_eq!(lit, scale::lit_segments(peak, segments));
        assert!(lit > 0);
    }
}
