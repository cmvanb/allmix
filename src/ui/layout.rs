//! Where each part of a channel strip sits: one source for the live strip and its lifted image.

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Device,
    Stream,
}

/// The parts of one strip, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StripLayout {
    pub card: Rect,
    pub scribble: Rect,
    /// Devices only.
    pub setup: Option<Rect>,
    pub knob: Rect,
    pub fader: Rect,
    pub readout: Rect,
    pub mute: Rect,
    /// DEFAULT on devices, the routing key on streams.
    pub bottom: Rect,
}

impl StripLayout {
    pub fn new(kind: Kind, height: f32) -> StripLayout {
        let card = Rect::new(0., 0., STRIP_W, height);
        let (setup_h, bottom_h) = match kind {
            Kind::Device => (Some(SETUP_H), KEY_H),
            Kind::Stream => (None, ROUTE_H),
        };
        let fixed = [Some(SCRIBBLE_H), setup_h, Some(KNOB_ROW_H), Some(READOUT_H)]
            .into_iter()
            .flatten()
            .chain([KEY_H, bottom_h]);
        let gaps = fixed.clone().count() as f32 * GAP;
        let inner_h = height - 2. * (BORDER + PAD);
        let fader_h = (inner_h - gaps - fixed.sum::<f32>()).max(FADER_MIN_H);
        let mut y = BORDER + PAD;
        let mut next = |h: f32| {
            let part = Rect::new(BORDER + PAD, y, INNER_W, h);
            y += h + GAP;
            part
        };
        StripLayout {
            card,
            scribble: next(SCRIBBLE_H),
            setup: setup_h.map(&mut next),
            knob: next(KNOB_ROW_H),
            fader: next(fader_h),
            readout: next(READOUT_H),
            mute: next(KEY_H),
            bottom: next(bottom_h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(layout: &StripLayout) -> Vec<Rect> {
        [
            Some(layout.scribble),
            layout.setup,
            Some(layout.knob),
            Some(layout.fader),
            Some(layout.readout),
            Some(layout.mute),
            Some(layout.bottom),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    #[test]
    fn device_parts_stack_inside_the_padding_and_the_fader_takes_the_rest() {
        let layout = StripLayout::new(Kind::Device, 560.);
        let parts = parts(&layout);
        let heights: Vec<f32> = parts.iter().map(|r| r.h).collect();
        let fixed = [SCRIBBLE_H, SETUP_H, KNOB_ROW_H, READOUT_H, KEY_H, KEY_H];
        let fader = 560. - 2. * (BORDER + PAD) - 6. * GAP - fixed.iter().sum::<f32>();
        assert_eq!(
            heights,
            [
                SCRIBBLE_H, SETUP_H, KNOB_ROW_H, fader, READOUT_H, KEY_H, KEY_H
            ]
        );
        assert_eq!(parts[0].y, BORDER + PAD);
        assert!(parts.windows(2).all(|w| w[1].y == w[0].bottom() + GAP));
        assert_eq!(parts[6].bottom(), 560. - BORDER - PAD);
        assert!(parts.iter().all(|r| r.x == BORDER + PAD && r.w == INNER_W));
    }

    #[test]
    fn stream_strips_have_no_setup_and_a_tall_routing_key() {
        let layout = StripLayout::new(Kind::Stream, 560.);
        assert_eq!(layout.setup, None);
        assert_eq!(layout.knob.y, layout.scribble.bottom() + GAP);
        assert_eq!(layout.bottom.h, ROUTE_H);
        assert_eq!(layout.bottom.bottom(), 560. - BORDER - PAD);
        let device = StripLayout::new(Kind::Device, 560.);
        assert_eq!(
            layout.fader.h,
            device.fader.h + SETUP_H + GAP - (ROUTE_H - KEY_H)
        );
    }

    #[test]
    fn a_short_strip_keeps_a_usable_fader_and_overflows() {
        let layout = StripLayout::new(Kind::Device, 250.);
        assert_eq!(layout.fader.h, FADER_MIN_H);
        assert!(layout.bottom.bottom() > 250.);
    }
}
