//! Which fader gestures sound volume-change feedback.

use super::{Control, Drag};
use crate::domain::model::{DeviceId, Direction, NodeId};

/// Only output device faders give feedback; streams and inputs stay silent.
pub fn target(node: NodeId, control: Control) -> Option<DeviceId> {
    match (node, control) {
        (NodeId::Device(id), Control::Fader) if id.direction == Direction::Output => Some(id),
        _ => None,
    }
}

/// A released drag sounds only if it moved the fader.
pub fn on_release(drag: &Drag) -> Option<DeviceId> {
    if drag.value == drag.start {
        return None;
    }
    target(drag.node, drag.control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::StreamId;
    use gpui::px;

    const SINK: DeviceId = DeviceId {
        direction: Direction::Output,
        index: 4,
    };
    const SOURCE: DeviceId = DeviceId {
        direction: Direction::Input,
        index: 4,
    };

    fn drag(node: NodeId, start: f32, value: f32) -> Drag {
        Drag {
            node,
            control: Control::Fader,
            start_y: px(0.),
            start,
            travel: 100.,
            value,
        }
    }

    #[test]
    fn output_device_fader_gives_feedback() {
        assert_eq!(target(NodeId::Device(SINK), Control::Fader), Some(SINK));
    }

    #[test]
    fn inputs_streams_and_balance_stay_silent() {
        let playback = NodeId::Stream(StreamId {
            direction: Direction::Output,
            index: 4,
        });
        assert_eq!(target(NodeId::Device(SOURCE), Control::Fader), None);
        assert_eq!(target(playback, Control::Fader), None);
        assert_eq!(target(NodeId::Device(SINK), Control::Balance), None);
    }

    #[test]
    fn release_after_moving_sounds() {
        assert_eq!(
            on_release(&drag(NodeId::Device(SINK), 0.5, 0.6)),
            Some(SINK)
        );
    }

    #[test]
    fn release_without_moving_stays_silent() {
        assert_eq!(on_release(&drag(NodeId::Device(SINK), 0.5, 0.5)), None);
    }
}
