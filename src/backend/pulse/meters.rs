//! Peak meters: one PEAK_DETECT record stream per metered node, like pavucontrol.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use libpulse_binding::context::Context;
use libpulse_binding::def::BufferAttr;
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::{FlagSet, PeekResult, State, Stream};

use super::session::app_proplist;
use super::state::{Shared, SharedRef};
use crate::domain::model::{Direction, NodeId};

/// The meter streams of one connection; dropping it disconnects them all.
#[derive(Default)]
pub struct Meters {
    live: HashMap<NodeId, Meter>,
    /// Stale meters still connecting. Dropped now, each would become ready on the
    /// server with no owner left to disconnect it, and keep its source running.
    closing: Vec<Meter>,
}

struct Meter {
    spec: MeterSpec,
    stream: Rc<RefCell<Stream>>,
}

impl Meter {
    fn is_connecting(&self) -> bool {
        self.stream.borrow().get_state() == State::Creating
    }

    fn silence(&mut self) {
        if let Ok(mut stream) = self.stream.try_borrow_mut() {
            stream.set_read_callback(None);
            stream.set_suspended_callback(None);
        }
    }
}

impl Drop for Meter {
    /// libpulse disconnects only ready streams, so a stream dropped while still
    /// connecting would call back into its freed closure.
    fn drop(&mut self) {
        self.silence();
    }
}

impl Meters {
    /// Opens meters for new nodes, closes stale ones, and reopens moved or failed ones.
    pub fn reconcile(&mut self, context: &mut Context, shared: &SharedRef) {
        let wanted = wanted(&shared.borrow());
        let stale = self.live.extract_if(|node, meter| {
            wanted.get(node) != Some(&meter.spec)
                || matches!(
                    meter.stream.borrow().get_state(),
                    State::Failed | State::Terminated
                )
        });
        for (_, mut meter) in stale {
            if meter.is_connecting() {
                meter.silence();
                self.closing.push(meter);
            }
        }
        let shared = Rc::downgrade(shared);
        for (node, spec) in wanted {
            if self.live.contains_key(&node) {
                continue;
            }
            if let Some(stream) = open(context, node, spec, shared.clone()) {
                self.live.insert(node, Meter { spec, stream });
            }
        }
    }

    /// Disconnects closing meters once they have finished connecting.
    pub fn close_connected(&mut self) {
        self.closing.retain(Meter::is_connecting);
    }
}

fn open(
    context: &mut Context,
    node: NodeId,
    spec: MeterSpec,
    shared: Weak<RefCell<Shared>>,
) -> Option<Rc<RefCell<Stream>>> {
    let sample_spec = Spec {
        format: Format::FLOAT32NE,
        channels: 1,
        rate: 25,
    };
    let mut props = app_proplist()?;
    let mut stream =
        Stream::new_with_proplist(context, "Peak detect", &sample_spec, None, &mut props)?;
    if let Some(sink_input) = spec.monitor_stream {
        stream.set_monitor_stream(sink_input).ok()?;
    }
    let stream = Rc::new(RefCell::new(stream));
    let this = Rc::downgrade(&stream);
    let silenced = shared.clone();
    stream
        .borrow_mut()
        .set_read_callback(Some(Box::new(move |_| {
            let Some(stream) = this.upgrade() else { return };
            let Some(level) = drain(&mut stream.borrow_mut()) else {
                return;
            };
            if let Some(shared) = shared.upgrade() {
                shared.borrow().peak(node, level);
            }
        })));
    // A stream stops receiving data once its source goes idle, so the last peak would stick.
    let this = Rc::downgrade(&stream);
    stream
        .borrow_mut()
        .set_suspended_callback(Some(Box::new(move || {
            let Some(stream) = this.upgrade() else { return };
            if stream.borrow().is_suspended() == Ok(true)
                && let Some(shared) = silenced.upgrade()
            {
                shared.borrow().peak(node, 0.0);
            }
        })));
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: size_of::<f32>() as u32,
    };
    let flags = FlagSet::PEAK_DETECT
        | FlagSet::ADJUST_LATENCY
        | FlagSet::DONT_MOVE
        | FlagSet::DONT_INHIBIT_AUTO_SUSPEND;
    stream
        .borrow_mut()
        .connect_record(Some(&spec.source.to_string()), Some(&attr), flags)
        .ok()?;
    Some(stream)
}

/// Consumes everything readable and returns its peak, if there was audio data.
fn drain(stream: &mut Stream) -> Option<f32> {
    let mut level = None;
    loop {
        match stream.peek() {
            Ok(PeekResult::Data(samples)) => {
                let peak = peak_level(samples);
                level = Some(level.map_or(peak, |l: f32| l.max(peak)));
            }
            Ok(PeekResult::Hole(_)) => {}
            Ok(PeekResult::Empty) | Err(_) => return level,
        }
        if stream.discard().is_err() {
            return level;
        }
    }
}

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
    use crate::domain::model::{Device, DeviceId, DeviceKind, Stream, StreamId, StreamKind};

    const SINK: DeviceId = DeviceId::output(1);
    const MONITOR: DeviceId = DeviceId::input(2);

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
        let id = StreamId::output(7);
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
        let id = StreamId::input(8);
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
