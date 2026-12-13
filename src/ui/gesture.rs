//! How pointer movement maps onto fader travel and knob rotation.

use crate::domain::volume::Volume;

/// Pixels of vertical drag that sweep the balance knob from hard left to hard right.
const KNOB_SWEEP_PX: f32 = 120.0;
/// Rotation of the knob pointer at either end stop.
pub const KNOB_STOP_DEG: f32 = 135.0;
const WHEEL_STEP_PERCENT: f64 = 2.0;

/// Relative drag: the cap follows the pointer from wherever it was grabbed.
pub fn fader_drag(start: f32, dy: f32, travel: f32) -> f32 {
    if travel <= 0.0 {
        return start;
    }
    (start - dy / travel).clamp(0.0, 1.0)
}

/// Positive `notches` move the fader up.
pub fn fader_wheel(position: f32, notches: f32) -> f32 {
    let step = Volume::from_percent(WHEEL_STEP_PERCENT).0 as f32 / Volume::UI_MAX.0 as f32;
    (position + notches * step).clamp(0.0, 1.0)
}

/// Dragging up turns right.
pub fn knob_drag(start: f32, dy: f32) -> f32 {
    (start - dy * 2.0 / KNOB_SWEEP_PX).clamp(-1.0, 1.0)
}

/// Pointer rotation in degrees from twelve o'clock, clockwise.
pub fn knob_angle(balance: f32) -> f32 {
    balance.clamp(-1.0, 1.0) * KNOB_STOP_DEG
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn dragging_up_raises_the_fader_proportionally() {
        assert!(close(fader_drag(0.5, -50.0, 200.0), 0.75));
    }

    #[test]
    fn dragging_down_lowers_the_fader() {
        assert!(close(fader_drag(0.5, 100.0, 200.0), 0.0));
    }

    #[test]
    fn dragging_past_the_end_stops_clamps() {
        assert_eq!(fader_drag(0.9, -500.0, 200.0), 1.0);
        assert_eq!(fader_drag(0.1, 500.0, 200.0), 0.0);
    }

    #[test]
    fn zero_travel_keeps_the_fader_still() {
        assert_eq!(fader_drag(0.4, 30.0, 0.0), 0.4);
    }

    #[test]
    fn one_wheel_notch_moves_two_percent() {
        let unity = Volume::NORM.fader_position();
        let up = Volume::from_fader(fader_wheel(unity, 1.0));
        let down = Volume::from_fader(fader_wheel(unity, -1.0));
        assert_eq!(up.percent().round(), 102.0);
        assert_eq!(down.percent().round(), 98.0);
    }

    #[test]
    fn wheel_stops_at_the_ends() {
        assert_eq!(fader_wheel(0.995, 3.0), 1.0);
        assert_eq!(fader_wheel(0.005, -3.0), 0.0);
    }

    #[test]
    fn dragging_knob_up_turns_right() {
        assert!(close(knob_drag(0.0, -30.0), 0.5));
        assert!(close(knob_drag(0.0, 60.0), -1.0));
    }

    #[test]
    fn knob_stops_at_hard_left_and_right() {
        assert_eq!(knob_drag(0.5, -500.0), 1.0);
        assert_eq!(knob_drag(-0.5, 500.0), -1.0);
    }

    #[test]
    fn knob_points_up_when_centered_and_at_stops_when_hard_panned() {
        assert_eq!(knob_angle(0.0), 0.0);
        assert_eq!(knob_angle(-1.0), -KNOB_STOP_DEG);
        assert_eq!(knob_angle(1.0), KNOB_STOP_DEG);
    }
}
