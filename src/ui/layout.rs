//! Where each part of a channel strip sits.

pub const STRIP_W: f32 = 88.;
pub const BORDER: f32 = 1.;
pub const PAD: f32 = 5.;
/// Space between the parts stacked in a strip.
pub const GAP: f32 = 5.;
pub const SCRIBBLE_H: f32 = 32.;
pub const SETUP_H: f32 = 16.;
pub const KNOB_ROW_H: f32 = 32.;
pub const FADER_MIN_H: f32 = 120.;
/// Border, vertical padding, then the level line over the percent line.
pub const READOUT_H: f32 = 2. * (BORDER + 2.) + 13. + 10.;
pub const KEY_H: f32 = 20.;
pub const ROUTE_H: f32 = 30.;
/// The width parts get inside the strip's border and padding.
pub const INNER_W: f32 = STRIP_W - 2. * (BORDER + PAD);

/// A rectangle; strip parts use the card's top left corner as origin.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }

    pub fn inset(&self, amount: f32) -> Rect {
        Rect::new(
            self.x + amount,
            self.y + amount,
            self.w - 2. * amount,
            self.h - 2. * amount,
        )
    }
}
