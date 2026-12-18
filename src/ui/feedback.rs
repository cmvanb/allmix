//! Which fader gestures sound volume-change feedback.

use super::Control;
use crate::domain::model::{DeviceId, Direction, NodeId};

/// Only output device faders give feedback; streams and inputs stay silent.
pub fn target(node: NodeId, control: Control) -> Option<DeviceId> {
    match (node, control) {
        (NodeId::Device(id), Control::Fader) if id.direction == Direction::Output => Some(id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::StreamId;

    const SINK: DeviceId = DeviceId::output(4);
    const SOURCE: DeviceId = DeviceId::input(4);

    #[test]
    fn output_device_fader_gives_feedback() {
        assert_eq!(target(NodeId::Device(SINK), Control::Fader), Some(SINK));
    }

    #[test]
    fn inputs_streams_and_balance_stay_silent() {
        let playback = NodeId::Stream(StreamId::output(4));
        assert_eq!(target(NodeId::Device(SOURCE), Control::Fader), None);
        assert_eq!(target(playback, Control::Fader), None);
        assert_eq!(target(NodeId::Device(SINK), Control::Balance), None);
    }
}
