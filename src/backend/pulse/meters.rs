//! Peak meters: one PEAK_DETECT record stream per metered node, like pavucontrol.

use std::collections::HashMap;

use super::state::Shared;
use crate::domain::model::{Direction, NodeId};

/// Where a meter records: a source, optionally narrowed to one sink input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeterSpec {
    pub source: u32,
    pub monitor_stream: Option<u32>,
}

/// Meters for sinks (on their monitor), sources, and sink inputs; source
/// outputs reuse their source's meter.
pub fn wanted(known: &Shared) -> HashMap<NodeId, MeterSpec> {
    let on = |source, monitor_stream| MeterSpec {
        source,
        monitor_stream,
    };
    let devices = known.devices.keys().filter_map(|&id| {
        let source = match id.direction {
            Direction::Output => *known.sink_monitors.get(&id.index)?,
            Direction::Input => id.index,
        };
        Some((NodeId::Device(id), on(source, None)))
    });
    let streams = known.streams.values().filter_map(|stream| {
        let device = stream.device?;
        if stream.id.direction != Direction::Output {
            return None;
        }
        let monitor = *known.sink_monitors.get(&device.index)?;
        Some((
            NodeId::Stream(stream.id),
            on(monitor, Some(stream.id.index)),
        ))
    });
    devices.chain(streams).collect()
}

/// Loudest sample magnitude in a buffer of native-endian `f32` samples, clamped to 0..=1.
pub fn peak_level(samples: &[u8]) -> f32 {
    let (samples, _) = samples.as_chunks::<4>();
    samples
        .iter()
        .map(|&sample| f32::from_ne_bytes(sample).abs())
        .fold(0.0, f32::max)
        .min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::pulse::state::SharedRef;
    use crate::domain::model::{
        Device, DeviceId, DeviceKind, Direction, Stream, StreamId, StreamKind,
    };

    const SINK: DeviceId = DeviceId {
        direction: Direction::Output,
        index: 1,
    };
    const MONITOR: DeviceId = DeviceId {
        direction: Direction::Input,
        index: 2,
    };

    fn device(id: DeviceId) -> Device {
        Device {
            id,
            name: format!("{id:?}"),
            description: String::new(),
            kind: DeviceKind::Virtual,
            volume: Default::default(),
            muted: false,
            ports: vec![],
            active_port: None,
            card: None,
            formats: None,
        }
    }

    fn stream(id: StreamId, device: DeviceId) -> Stream {
        Stream {
            id,
            app_name: String::new(),
            title: String::new(),
            icon_name: None,
            kind: StreamKind::Application,
            volume: None,
            muted: false,
            device: Some(device),
        }
    }

    fn known() -> SharedRef {
        let (events, _) = async_channel::unbounded();
        let known = Shared::new_ref(events);
        let mut k = known.borrow_mut();
        k.devices.insert(SINK, device(SINK));
        k.devices.insert(MONITOR, device(MONITOR));
        k.sink_monitors.insert(SINK.index, MONITOR.index);
        drop(k);
        known
    }

    #[test]
    fn sink_is_metered_on_its_monitor() {
        assert_eq!(
            wanted(&known().borrow()).get(&NodeId::Device(SINK)),
            Some(&MeterSpec {
                source: MONITOR.index,
                monitor_stream: None
            })
        );
    }

    #[test]
    fn source_is_metered_directly() {
        assert_eq!(
            wanted(&known().borrow()).get(&NodeId::Device(MONITOR)),
            Some(&MeterSpec {
                source: MONITOR.index,
                monitor_stream: None
            })
        );
    }

    #[test]
    fn playback_stream_is_metered_on_its_sink_monitor() {
        let known = known();
        let id = StreamId {
            direction: Direction::Output,
            index: 7,
        };
        known.borrow_mut().streams.insert(id, stream(id, SINK));
        assert_eq!(
            wanted(&known.borrow()).get(&NodeId::Stream(id)),
            Some(&MeterSpec {
                source: MONITOR.index,
                monitor_stream: Some(7)
            })
        );
    }

    #[test]
    fn recording_stream_gets_no_meter_of_its_own() {
        let known = known();
        let id = StreamId {
            direction: Direction::Input,
            index: 8,
        };
        known.borrow_mut().streams.insert(id, stream(id, MONITOR));
        assert_eq!(wanted(&known.borrow()).get(&NodeId::Stream(id)), None);
    }

    fn bytes(samples: &[f32]) -> Vec<u8> {
        samples.iter().flat_map(|s| s.to_ne_bytes()).collect()
    }

    #[test]
    fn peak_is_the_loudest_magnitude() {
        assert_eq!(peak_level(&bytes(&[0.25, -0.5, 0.125])), 0.5);
    }

    #[test]
    fn clipping_peak_is_clamped_to_full_scale() {
        assert_eq!(peak_level(&bytes(&[1.5])), 1.0);
    }

    #[test]
    fn non_numbers_read_as_silence() {
        assert_eq!(peak_level(&bytes(&[f32::NAN])), 0.0);
    }
}
