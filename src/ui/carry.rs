//! Picking a strip up by its label, carrying it along its section, and setting it down.

use std::collections::HashMap;

use super::layout::{Rect, STRIP_W};
use super::mixer::STRIP_GAP;
use crate::domain::model::NodeId;
use crate::domain::view::Section;

/// Pointer travel that turns a press on a label into a lift.
const LIFT_THRESHOLD: f32 = 4.0;
/// Distance between the left edges of neighboring strips.
pub const PITCH: f32 = STRIP_W + STRIP_GAP;

/// What a step needs to know about the mixer this frame.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    /// The carried strip's section, in order.
    pub nodes: &'a [NodeId],
    /// The mixer's horizontal scroll offset.
    pub scroll: f32,
    /// The mixer's left and right edges in window space.
    pub left: f32,
    pub right: f32,
}

/// A carried strip set down at `index` of its section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landing {
    pub section: Section,
    pub key: String,
    pub index: usize,
}

/// The strip under the pointer since the press on its label.
#[derive(Debug, Clone, PartialEq)]
pub struct Grip {
    pub node: NodeId,
    pub section: Section,
    pub key: String,
    /// The card in window space at the press.
    pub card: Rect,
    /// The strip's place in its section at the press.
    index: usize,
    /// The mixer's horizontal scroll offset at the press.
    scroll: f32,
    /// Where the pointer holds the card, from its top left corner.
    grab: (f32, f32),
}

impl Grip {
    pub fn new(
        node: NodeId,
        section: Section,
        key: String,
        card: Rect,
        index: usize,
        scroll: f32,
        pointer: (f32, f32),
    ) -> Grip {
        Grip {
            node,
            section,
            key,
            card,
            index,
            scroll,
            grab: (pointer.0 - card.x, pointer.1 - card.y),
        }
    }

    pub fn grab(&self) -> (f32, f32) {
        self.grab
    }

    /// The left edge of the section's first slot in window space, with the mixer at `scroll`.
    fn section_x(&self, scroll: f32) -> f32 {
        self.card.x - self.index as f32 * PITCH + (scroll - self.scroll)
    }

    /// Where the grab point sits with the card in `slot` of a section starting at `section_x`.
    fn seat(&self, section_x: f32, slot: usize) -> (f32, f32) {
        (
            section_x + slot as f32 * PITCH + self.grab.0,
            self.card.y + self.grab.1,
        )
    }
}

/// From the press on a label to the card back in its socket.
#[derive(Debug, Clone, Default)]
pub enum Carry {
    #[default]
    Idle,
    Pressed {
        grip: Grip,
        from: (f32, f32),
    },
    Lifted(Lifted),
    Settling(Settling),
}

/// Strip positions in slots, eased toward where each strip belongs.
type Slides = HashMap<NodeId, f32>;

#[derive(Debug, Clone)]
pub struct Lifted {
    grip: Grip,
    pointer: (f32, f32),
    /// The pointer at the last step, for its speed.
    seen: (f32, f32),
    /// The left edge of the section's first slot in window space.
    section_x: f32,
    slot: usize,
    hang: Hang,
    elapsed: f32,
    slides: Slides,
}

#[derive(Debug, Clone)]
pub struct Settling {
    grip: Grip,
    from: Pose,
    /// Where the grab point sits once the card is back in its socket.
    seat: (f32, f32),
    elapsed: f32,
    slides: Slides,
}

impl Lifted {
    fn new(grip: Grip, pointer: (f32, f32)) -> Lifted {
        Lifted {
            section_x: grip.section_x(grip.scroll),
            slot: grip.index,
            grip,
            pointer,
            seen: pointer,
            hang: Hang::default(),
            elapsed: 0.0,
            slides: Slides::new(),
        }
    }

    fn rest(&self) -> f32 {
        rest_kink(self.grip.grab.0, self.grip.card.w)
    }

    fn step(&mut self, dt: f32, view: &View, index: usize) -> f32 {
        let vx = if dt > 0.0 {
            (self.pointer.0 - self.seen.0) / dt
        } else {
            0.0
        };
        self.seen = self.pointer;
        self.elapsed += dt;
        self.hang.step(dt, vx, self.rest());
        self.section_x = self.grip.section_x(view.scroll);
        let grab_x = self.grip.grab.0;
        self.slot = slot_at(self.pointer.0, grab_x, self.section_x, view.nodes.len());
        let targets = preview(view.nodes.len(), index, self.slot);
        ease(&mut self.slides, view.nodes, |i| targets[i], dt);
        self.scroll(view, dt)
    }

    /// How far the mixer scrolls in `dt` seconds with the pointer where it is.
    fn scroll(&self, view: &View, dt: f32) -> f32 {
        let amount = edge_scroll(self.pointer.0, view.left, view.right) * dt;
        let right = self.section_x + view.nodes.len() as f32 * PITCH - STRIP_GAP;
        within_section(amount, (self.section_x, right), (view.left, view.right))
    }

    fn pose(&self) -> Pose {
        let lift = lift(self.elapsed);
        Pose {
            pivot: self.pointer,
            scale: 1.0 + (LIFTED_SCALE - 1.0) * lift,
            angle: self.hang.angle(),
            lift,
        }
    }

    fn at_rest(&self, view_scrolls: bool) -> bool {
        lift(self.elapsed) >= 1.0 && self.hang.at_rest(self.rest()) && !view_scrolls
    }
}

impl Settling {
    fn step(&mut self, dt: f32, view: &View, index: usize) {
        self.elapsed += dt;
        self.seat = self.grip.seat(self.grip.section_x(view.scroll), index);
        ease(&mut self.slides, view.nodes, |i| i, dt);
    }

    fn pose(&self) -> Pose {
        settle(self.from, Pose::seated(self.seat), self.elapsed)
    }
}

/// Moves each strip's position toward `target(index)`, starting new strips at their place.
fn ease(slides: &mut Slides, nodes: &[NodeId], target: impl Fn(usize) -> usize, dt: f32) {
    slides.retain(|node, _| nodes.contains(node));
    for (i, node) in nodes.iter().enumerate() {
        let position = slides.entry(*node).or_insert(i as f32);
        *position = slide(*position, target(i) as f32, dt);
    }
}

fn settled(slides: &Slides, nodes: &[NodeId], target: impl Fn(usize) -> usize) -> bool {
    nodes
        .iter()
        .enumerate()
        .all(|(i, node)| slides.get(node).is_none_or(|&p| p == target(i) as f32))
}

impl Carry {
    pub fn press(grip: Grip, pointer: (f32, f32)) -> Carry {
        Carry::Pressed {
            grip,
            from: pointer,
        }
    }

    pub fn is_lifted(&self) -> bool {
        matches!(self, Carry::Lifted(_))
    }

    /// The strip drawn as an image while it is out of its socket.
    pub fn carried(&self) -> Option<&Grip> {
        match self {
            Carry::Lifted(Lifted { grip, .. }) | Carry::Settling(Settling { grip, .. }) => {
                Some(grip)
            }
            Carry::Idle | Carry::Pressed { .. } => None,
        }
    }

    /// The section whose strips move this frame.
    pub fn section(&self) -> Option<Section> {
        self.carried().map(|grip| grip.section)
    }

    pub fn pose(&self) -> Option<Pose> {
        match self {
            Carry::Lifted(lifted) => Some(lifted.pose()),
            Carry::Settling(settling) => Some(settling.pose()),
            Carry::Idle | Carry::Pressed { .. } => None,
        }
    }

    /// Follows the held pointer; a press becomes a lift once it travels far enough.
    pub fn pointer_moved(&mut self, pointer: (f32, f32)) {
        match self {
            Carry::Pressed { grip, from } => {
                let travel = (pointer.0 - from.0).hypot(pointer.1 - from.1);
                if travel > LIFT_THRESHOLD {
                    *self = Carry::Lifted(Lifted::new(grip.clone(), pointer));
                }
            }
            Carry::Lifted(lifted) => lifted.pointer = pointer,
            Carry::Idle | Carry::Settling(_) => {}
        }
    }

    /// Advances every animation by `dt` seconds. Returns how many pixels to scroll the mixer
    /// toward its end (negative: toward its start). A carried strip that left the section ends
    /// the carry.
    pub fn step(&mut self, dt: f32, view: &View) -> f32 {
        let Some(grip) = self.carried() else {
            return 0.0;
        };
        let Some(index) = view.nodes.iter().position(|&n| n == grip.node) else {
            *self = Carry::Idle;
            return 0.0;
        };
        match self {
            Carry::Lifted(lifted) => lifted.step(dt, view, index),
            Carry::Settling(settling) => {
                settling.step(dt, view, index);
                if settling.elapsed >= SETTLE_SECONDS {
                    *self = Carry::Idle;
                }
                0.0
            }
            Carry::Idle | Carry::Pressed { .. } => 0.0,
        }
    }

    /// Whether the next frame differs from this one without new input.
    pub fn is_moving(&self, view: &View) -> bool {
        let Some(grip) = self.carried() else {
            return false;
        };
        let Some(index) = view.nodes.iter().position(|&n| n == grip.node) else {
            return true;
        };
        match self {
            Carry::Lifted(lifted) => {
                let targets = preview(view.nodes.len(), index, lifted.slot);
                let scrolls = lifted.scroll(view, 1.0) != 0.0;
                !lifted.at_rest(scrolls) || !settled(&lifted.slides, view.nodes, |i| targets[i])
            }
            Carry::Settling(_) => true,
            Carry::Idle | Carry::Pressed { .. } => false,
        }
    }

    /// How far the strip `node`, shown at `index` of its section, is drawn from its place.
    pub fn shift(&self, node: NodeId, index: usize) -> f32 {
        let slides = match self {
            Carry::Lifted(Lifted { slides, .. }) | Carry::Settling(Settling { slides, .. }) => {
                slides
            }
            Carry::Idle | Carry::Pressed { .. } => return 0.0,
        };
        slides
            .get(&node)
            .map_or(0.0, |&position| (position - index as f32) * PITCH)
    }

    /// Sets the carried card down where it is; `None` when nothing was lifted.
    pub fn release(&mut self) -> Option<Landing> {
        let lifted = match std::mem::take(self) {
            Carry::Lifted(lifted) => lifted,
            Carry::Settling(settling) => {
                *self = Carry::Settling(settling);
                return None;
            }
            Carry::Idle | Carry::Pressed { .. } => return None,
        };
        let landing = Landing {
            section: lifted.grip.section,
            key: lifted.grip.key.clone(),
            index: lifted.slot,
        };
        *self = Carry::Settling(Settling {
            from: lifted.pose(),
            seat: lifted.grip.seat(lifted.section_x, lifted.slot),
            elapsed: 0.0,
            grip: lifted.grip,
            slides: lifted.slides,
        });
        Some(landing)
    }
}

/// The slot a carried card covers: its left edge snapped to the strip pitch.
pub fn slot_at(pointer_x: f32, grab_x: f32, section_x: f32, count: usize) -> usize {
    let last = count.saturating_sub(1) as f32;
    ((pointer_x - grab_x - section_x) / PITCH)
        .round()
        .clamp(0.0, last) as usize
}

/// Where each of `count` strips shows while the one at `from` is carried over slot `to`: the
/// others close ranks around the empty socket, which sits at `to` (the carried strip's entry).
pub fn preview(count: usize, from: usize, to: usize) -> Vec<usize> {
    (0..count)
        .map(|i| match i {
            i if i == from => to,
            i if from < i && i <= to => i - 1,
            i if to <= i && i < from => i + 1,
            i => i,
        })
        .collect()
}

const LIFT_SECONDS: f32 = 0.16;

/// How far a card has risen out of its socket, 0 to 1, `elapsed` seconds after the lift.
pub fn lift(elapsed: f32) -> f32 {
    ease_out(elapsed / LIFT_SECONDS)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

const SETTLE_SECONDS: f32 = 0.2;
pub const LIFTED_SCALE: f32 = 1.06;

/// Where and how a carried card is drawn. `pivot` is the grab point in window space; scale and
/// tilt turn the card about it. `lift` (0 to 1) grows the shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub pivot: (f32, f32),
    pub scale: f32,
    pub angle: f32,
    pub lift: f32,
}

impl Pose {
    /// A card sitting in its socket with its grab point at `pivot`.
    pub fn seated(pivot: (f32, f32)) -> Pose {
        Pose {
            pivot,
            scale: 1.0,
            angle: 0.0,
            lift: 0.0,
        }
    }
}

/// A dropped card on its way from `from` back into its socket at `to`.
pub fn settle(from: Pose, to: Pose, elapsed: f32) -> Pose {
    let t = ease_out(elapsed / SETTLE_SECONDS);
    if t >= 1.0 {
        return to;
    }
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Pose {
        pivot: (mix(from.pivot.0, to.pivot.0), mix(from.pivot.1, to.pivot.1)),
        scale: mix(from.scale, to.scale),
        angle: mix(from.angle, to.angle),
        lift: mix(from.lift, to.lift),
    }
}

/// Time constant of strips sliding aside, in seconds, and the distance (in slots) that counts
/// as arrived.
const SLIDE_SMOOTHING: f32 = 0.02;
const SLIDE_SNAP: f32 = 0.005;

/// A strip position, in slots, eased `dt` seconds toward `target` without overshoot.
pub fn slide(current: f32, target: f32, dt: f32) -> f32 {
    let next = target + (current - target) * (-dt / SLIDE_SMOOTHING).exp();
    if (next - target).abs() < SLIDE_SNAP {
        target
    } else {
        next
    }
}

/// How close to the mixer's side edge the pointer starts scrolling it, and the top speed.
const EDGE: f32 = 48.0;
const EDGE_SPEED: f32 = 1200.0;

/// Pixels per second the mixer scrolls with the pointer at `x` over a view from `left` to
/// `right`: negative toward the start, positive toward the end, faster nearer the edge.
pub fn edge_scroll(x: f32, left: f32, right: f32) -> f32 {
    let depth = |distance: f32| ((EDGE - distance) / EDGE).clamp(0.0, 1.0).powi(2);
    EDGE_SPEED * (depth(right - x) - depth(x - left))
}

/// Limits a scroll by `amount` pixels toward the mixer's end (negative: its start) to what
/// brings the carried strip's section, spanning `section`, inside the edge zones of `view`.
/// Scrolling further would carry the strip past every slot it can land in.
pub fn within_section(amount: f32, section: (f32, f32), view: (f32, f32)) -> f32 {
    if amount > 0.0 {
        amount.min((section.1 - (view.1 - EDGE)).max(0.0))
    } else {
        amount.max(-((view.0 + EDGE) - section.0).max(0.0))
    }
}

const REST_KINK: f32 = 2.5;
/// A grab this close to the center gets a fixed clockwise kink instead.
const CENTER_GRAB: f32 = 6.0;
const CENTER_KINK: f32 = 2.0;
/// Degrees of swing per pixel per second of horizontal pointer speed.
const SWING_GAIN: f32 = 0.01;
/// The swing never tilts the card further than this, in degrees.
pub const MAX_TILT: f32 = 10.0;
/// Natural frequency (rad/s) and damping ratio: slightly underdamped, so it overshoots a little.
const HANG_OMEGA: f32 = 20.0;
const HANG_DAMPING: f32 = 0.6;
/// Time constant of the pointer speed the swing follows, in seconds.
const SWING_SMOOTHING: f32 = 0.04;
const HANG_SUBSTEP: f32 = 0.002;

/// The tilt a card held at `grab_x` of its `width` rests at: its center of mass swings toward
/// under the pointer, so a card held left of center turns clockwise.
pub fn rest_kink(grab_x: f32, width: f32) -> f32 {
    let lean = width / 2.0 - grab_x;
    if lean.abs() < CENTER_GRAB {
        CENTER_KINK
    } else {
        REST_KINK.copysign(lean)
    }
}

/// The tilt of a card hanging off the pointer, in degrees, clockwise on screen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hang {
    angle: f32,
    velocity: f32,
    swing: f32,
}

impl Hang {
    pub fn angle(&self) -> f32 {
        self.angle
    }

    fn at_rest(&self, rest: f32) -> bool {
        (self.angle - rest).abs() < 0.01 && self.velocity.abs() < 0.01 && self.swing.abs() < 1.0
    }

    /// Advances `dt` seconds while the pointer moves at `pointer_vx` px/s toward `rest`.
    pub fn step(&mut self, dt: f32, pointer_vx: f32, rest: f32) {
        let substeps = (dt / HANG_SUBSTEP).ceil().max(1.0);
        let h = dt / substeps;
        let follow = 1.0 - (-h / SWING_SMOOTHING).exp();
        for _ in 0..substeps as usize {
            self.swing += (pointer_vx - self.swing) * follow;
            let target = (rest + SWING_GAIN * self.swing).clamp(-MAX_TILT, MAX_TILT);
            let pull = HANG_OMEGA * HANG_OMEGA * (target - self.angle);
            let drag = 2.0 * HANG_DAMPING * HANG_OMEGA * self.velocity;
            self.velocity += (pull - drag) * h;
            self.angle += self.velocity * h;
            if self.angle.abs() > MAX_TILT {
                self.angle = self.angle.clamp(-MAX_TILT, MAX_TILT);
                self.velocity = 0.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(index: u32) -> NodeId {
        NodeId::Device(crate::domain::model::DeviceId {
            direction: crate::domain::model::Direction::Output,
            index,
        })
    }

    /// Strip 1 of a section starting at x = 6, its card 88 px wide, held 20 px into the label.
    fn pressed() -> Carry {
        let card = Rect {
            x: 6.0 + PITCH,
            y: 30.0,
            w: 88.0,
            h: 500.0,
        };
        let grip = Grip::new(
            node(1),
            Section::Outputs,
            "b".into(),
            card,
            1,
            0.0,
            (118.0, 45.0),
        );
        Carry::press(grip, (118.0, 45.0))
    }

    #[test]
    fn a_press_lifts_the_card_only_after_4_px_of_travel() {
        let mut carry = pressed();
        carry.pointer_moved((121.0, 46.0));
        assert!(!carry.is_lifted());
        carry.pointer_moved((118.0, 50.0));
        assert!(carry.is_lifted());
    }

    const NODES: [u32; 4] = [0, 1, 2, 3];

    fn steps(carry: &mut Carry, frames: usize, nodes: &[NodeId]) {
        let view = View {
            nodes,
            scroll: 0.0,
            left: 0.0,
            right: 2000.0,
        };
        for _ in 0..frames {
            carry.step(0.016, &view);
        }
    }

    #[test]
    fn carrying_right_opens_the_socket_there_and_drops_the_strip_into_it() {
        let nodes = NODES.map(node);
        let mut carry = pressed();
        carry.pointer_moved((118.0 + PITCH * 1.2, 50.0));
        steps(&mut carry, 20, &nodes);
        assert_eq!(carry.shift(node(0), 0), 0.0);
        assert_eq!(carry.shift(node(1), 1), PITCH);
        assert_eq!(carry.shift(node(2), 2), -PITCH);
        assert_eq!(carry.shift(node(3), 3), 0.0);
        let landing = Landing {
            section: Section::Outputs,
            key: "b".into(),
            index: 2,
        };
        assert_eq!(carry.release(), Some(landing));
    }

    #[test]
    fn releasing_before_the_lift_moves_nothing() {
        let mut carry = pressed();
        carry.pointer_moved((120.0, 46.0));
        assert_eq!(carry.release(), None);
        assert!(matches!(carry, Carry::Idle));
    }

    #[test]
    fn a_second_release_lets_the_settle_finish() {
        let nodes = NODES.map(node);
        let mut carry = pressed();
        carry.pointer_moved((140.0, 50.0));
        steps(&mut carry, 2, &nodes);
        assert!(carry.release().is_some());
        assert_eq!(carry.release(), None);
        assert!(matches!(carry, Carry::Settling(_)));
    }

    #[test]
    fn a_strip_that_vanishes_while_carried_ends_the_carry() {
        let mut carry = pressed();
        carry.pointer_moved((140.0, 50.0));
        steps(&mut carry, 1, &[node(0), node(2)]);
        assert!(matches!(carry, Carry::Idle));
        assert_eq!(carry.release(), None);
    }

    #[test]
    fn a_dropped_card_glides_into_its_new_slot_then_the_carry_ends() {
        let mut nodes = NODES.map(node);
        let mut carry = pressed();
        carry.pointer_moved((118.0 + PITCH * 2.0, 50.0));
        steps(&mut carry, 3, &nodes);
        let carried = carry.pose().map(|p| p.scale);
        assert!(carried.is_some_and(|s| s > 1.0));
        carry.release();
        nodes.swap(1, 2);
        nodes.swap(2, 3);
        steps(&mut carry, 11, &nodes);
        let seat = (6.0 + PITCH * 3.0 + 20.0, 45.0);
        let pose = carry.pose().unwrap_or(Pose::seated((0.0, 0.0)));
        assert!((pose.pivot.0 - seat.0).abs() < 0.5 && (pose.pivot.1 - seat.1).abs() < 0.5);
        assert!(pose.scale < 1.001 && pose.angle.abs() < 0.01);
        assert!(carry.is_moving(&View {
            nodes: &nodes,
            scroll: 0.0,
            left: 0.0,
            right: 2000.0,
        }));
        steps(&mut carry, 2, &nodes);
        assert!(matches!(carry, Carry::Idle));
    }

    #[test]
    fn a_card_held_still_stops_asking_for_frames() {
        let nodes = NODES.map(node);
        let view = View {
            nodes: &nodes,
            scroll: 0.0,
            left: 0.0,
            right: 2000.0,
        };
        let mut carry = pressed();
        carry.pointer_moved((140.0, 50.0));
        steps(&mut carry, 2, &nodes);
        assert!(carry.is_moving(&view));
        steps(&mut carry, 120, &nodes);
        assert!(!carry.is_moving(&view));
    }

    #[test]
    fn scrolling_shifts_the_slots_with_the_section() {
        let nodes = NODES.map(node);
        let mut carry = pressed();
        carry.pointer_moved((140.0, 50.0));
        let scrolled = View {
            nodes: &nodes,
            scroll: -PITCH * 2.0,
            left: 0.0,
            right: 2000.0,
        };
        carry.step(0.016, &scrolled);
        assert_eq!(carry.release().map(|l| l.index), Some(3));
    }

    #[test]
    fn holding_at_the_edge_asks_to_scroll() {
        let nodes = NODES.map(node);
        let mut carry = pressed();
        carry.pointer_moved((140.0, 50.0));
        let view = View {
            nodes: &nodes,
            scroll: 0.0,
            left: 0.0,
            right: 150.0,
        };
        assert!(carry.step(0.016, &view) > 0.0);
    }

    #[test]
    fn slot_follows_the_card_left_edge_and_stays_in_the_section() {
        let section_x = 100.0;
        let grab_x = 30.0;
        let slot = |pointer_x| slot_at(pointer_x, grab_x, section_x, 4);
        assert_eq!(slot(130.0), 0);
        assert_eq!(slot(130.0 + PITCH * 0.6), 1);
        assert_eq!(slot(130.0 + PITCH * 2.4), 2);
        assert_eq!(slot(-500.0), 0);
        assert_eq!(slot(5000.0), 3);
    }

    #[test]
    fn strips_make_room_for_the_socket() {
        assert_eq!(preview(4, 0, 2), [2, 0, 1, 3]);
        assert_eq!(preview(4, 3, 1), [0, 2, 3, 1]);
        assert_eq!(preview(4, 1, 1), [0, 1, 2, 3]);
    }

    #[test]
    fn a_lift_eases_out_and_completes_in_160_ms() {
        assert_eq!(lift(0.0), 0.0);
        assert!(lift(0.08) > 0.6, "{}", lift(0.08));
        assert!(lift(0.15) < 1.0);
        assert_eq!(lift(0.16), 1.0);
        assert_eq!(lift(3.0), 1.0);
        let samples: Vec<f32> = (0..=20).map(|i| lift(i as f32 * 0.01)).collect();
        assert!(samples.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn a_dropped_card_glides_into_its_socket_in_200_ms() {
        let carried = Pose {
            pivot: (300.0, 120.0),
            scale: LIFTED_SCALE,
            angle: 6.0,
            lift: 1.0,
        };
        let seated = Pose::seated((210.0, 100.0));
        assert_eq!(settle(carried, seated, 0.0), carried);
        let halfway = settle(carried, seated, 0.1);
        assert!(halfway.pivot.0 < 255.0 && halfway.pivot.0 > 210.0);
        assert!(halfway.angle < 3.0 && halfway.angle > 0.0);
        assert!(halfway.scale < 1.03 && halfway.scale > 1.0);
        assert!(halfway.lift < 0.5 && halfway.lift > 0.0);
        assert_eq!(settle(carried, seated, 0.2), seated);
        assert_eq!(settle(carried, seated, 1.0), seated);
    }

    #[test]
    fn strips_slide_aside_smoothly_and_arrive_within_120_ms() {
        let mut position = 0.0;
        let mut trail = vec![position];
        for _ in 0..8 {
            position = slide(position, 1.0, 0.016);
            trail.push(position);
        }
        assert!(trail[1] < 0.6, "{trail:?}");
        assert!(trail.windows(2).all(|w| w[0] <= w[1] && w[1] <= 1.0));
        assert_eq!(position, 1.0, "{trail:?}");
        let halves = slide(slide(0.0, 1.0, 0.008), 1.0, 0.008);
        assert!((halves - slide(0.0, 1.0, 0.016)).abs() < 1e-5);
    }

    #[test]
    fn holding_near_a_side_scrolls_that_way_faster_toward_the_edge() {
        let scroll = |x| edge_scroll(x, 0.0, 800.0);
        assert_eq!(scroll(400.0), 0.0);
        assert_eq!(scroll(60.0), 0.0);
        assert!(scroll(30.0) < 0.0);
        assert!(scroll(5.0) < scroll(30.0));
        assert!(scroll(770.0) > 0.0);
        assert!(scroll(795.0) > scroll(770.0));
        assert_eq!(scroll(-50.0), scroll(0.0));
        assert_eq!(scroll(900.0), -scroll(0.0));
    }

    #[test]
    fn edge_scrolling_stops_once_the_sections_far_end_is_in_view() {
        let view = (0.0, 800.0);
        assert_eq!(within_section(20.0, (100.0, 1500.0), view), 20.0);
        assert_eq!(within_section(20.0, (100.0, 760.0), view), 8.0);
        assert_eq!(within_section(20.0, (100.0, 700.0), view), 0.0);
        assert_eq!(within_section(-20.0, (-600.0, 700.0), view), -20.0);
        assert_eq!(within_section(-20.0, (40.0, 700.0), view), -8.0);
        assert_eq!(within_section(-20.0, (100.0, 700.0), view), 0.0);
    }

    #[test]
    fn a_card_rests_kinked_toward_its_heavier_side() {
        assert_eq!(rest_kink(10.0, 88.0), 2.5);
        assert_eq!(rest_kink(80.0, 88.0), -2.5);
        assert_eq!(rest_kink(44.0, 88.0), 2.0);
        assert_eq!(rest_kink(47.0, 88.0), 2.0);
    }

    fn run(hang: &mut Hang, seconds: f32, pointer_vx: f32, rest: f32) {
        for _ in 0..(seconds / 0.016).round() as usize {
            hang.step(0.016, pointer_vx, rest);
        }
    }

    #[test]
    fn a_still_card_settles_at_its_rest_kink() {
        let mut hang = Hang::default();
        run(&mut hang, 2.0, 0.0, 2.5);
        assert!((hang.angle() - 2.5).abs() < 0.01, "{}", hang.angle());
    }

    #[test]
    fn moving_right_swings_the_bottom_left_then_it_hangs_again() {
        let mut hang = Hang::default();
        run(&mut hang, 1.0, 0.0, -2.5);
        run(&mut hang, 0.15, 600.0, -2.5);
        assert!(hang.angle() > 1.0, "{}", hang.angle());
        run(&mut hang, 2.0, 0.0, -2.5);
        assert!((hang.angle() + 2.5).abs() < 0.01, "{}", hang.angle());
    }

    #[test]
    fn a_flick_never_tilts_past_the_limit() {
        let mut hang = Hang::default();
        let mut widest: f32 = 0.0;
        for vx in [8000.0, -8000.0, 8000.0, 0.0] {
            for _ in 0..40 {
                hang.step(0.016, vx, 2.5);
                widest = widest.max(hang.angle().abs());
            }
        }
        assert!(widest <= MAX_TILT, "{widest}");
    }

    #[test]
    fn the_swing_does_not_depend_on_the_frame_rate() {
        let mut coarse = Hang::default();
        let mut fine = Hang::default();
        for frame in 0..60 {
            let vx = if frame < 20 { 700.0 } else { 0.0 };
            coarse.step(0.016, vx, 2.5);
            fine.step(0.008, vx, 2.5);
            fine.step(0.008, vx, 2.5);
            assert!(
                (coarse.angle() - fine.angle()).abs() < 0.05,
                "frame {frame}: {} vs {}",
                coarse.angle(),
                fine.angle()
            );
        }
        let mut odd = Hang::default();
        let mut even = Hang::default();
        for _ in 0..30 {
            odd.step(0.0333, 400.0, 2.5);
            even.step(0.0111, 400.0, 2.5);
            even.step(0.0111, 400.0, 2.5);
            even.step(0.0111, 400.0, 2.5);
        }
        assert!((odd.angle() - even.angle()).abs() < 0.05);
    }
}
