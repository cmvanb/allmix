//! Turns UI commands into server requests.

use std::collections::BTreeSet;
use std::thread;

use libpulse_binding::context::Context;
use libpulse_binding::context::introspect::Introspector;
use libpulse_binding::volume::ChannelVolumes as PulseVolumes;

use super::feedback::Feedback;
use super::formats;
use super::state::Shared;
use super::volume::to_pulse;
use crate::domain::model::{Command, Direction, Encoding, NodeId, Sound};
use crate::domain::volume::ChannelVolumes;

/// The object kind a per-object request addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Sink,
    Source,
    SinkInput,
    SourceOutput,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Volume(Target, u32, PulseVolumes),
    Mute(Target, u32, bool),
    DefaultSink(String),
    DefaultSource(String),
    MoveSinkInput {
        stream: u32,
        sink: u32,
    },
    MoveSourceOutput {
        stream: u32,
        source: u32,
    },
    Port(Target, u32, String),
    Profile(u32, String),
    LatencyOffset {
        card: String,
        port: String,
        offset_us: i64,
    },
    SinkFormats(u32, BTreeSet<Encoding>),
    PlayFeedback {
        sink: String,
        sound: Sound,
    },
}

/// `None` when the command refers to something unknown or cannot be expressed.
pub fn plan(command: Command, known: &Shared) -> Option<Request> {
    match command {
        Command::SetVolume(node, volume) => {
            let (target, index) = target(node);
            let channels = u8::try_from(current_volume(node, known)?.channels().len()).ok()?;
            Some(Request::Volume(target, index, to_pulse(&volume, channels)?))
        }
        Command::SetMute(node, muted) => {
            let known_node = match node {
                NodeId::Device(id) => known.devices.contains_key(&id),
                NodeId::Stream(id) => known.streams.contains_key(&id),
            };
            let (target, index) = target(node);
            known_node.then_some(Request::Mute(target, index, muted))
        }
        Command::SetDefault(id) => {
            let name = valid(known.devices.get(&id)?.name.clone())?;
            Some(match id.direction {
                Direction::Output => Request::DefaultSink(name),
                Direction::Input => Request::DefaultSource(name),
            })
        }
        Command::MoveStream(stream, device) => {
            let (index, to) = (index(stream.index)?, self::index(device.index)?);
            match (stream.direction, device.direction) {
                (Direction::Output, Direction::Output) => Some(Request::MoveSinkInput {
                    stream: index,
                    sink: to,
                }),
                (Direction::Input, Direction::Input) => Some(Request::MoveSourceOutput {
                    stream: index,
                    source: to,
                }),
                _ => None,
            }
        }
        Command::SetPort(device, port) => {
            let (target, index) = target(NodeId::Device(device));
            Some(Request::Port(target, self::index(index)?, valid(port)?))
        }
        Command::SetProfile(card, profile) => {
            Some(Request::Profile(index(card.0)?, valid(profile)?))
        }
        Command::SetLatencyOffset {
            card,
            port,
            offset_us,
        } => Some(Request::LatencyOffset {
            card: valid(known.cards.get(&card)?.name.clone())?,
            port: valid(port)?,
            offset_us,
        }),
        Command::SetFormats(device, formats) => (device.direction == Direction::Output)
            .then_some(Request::SinkFormats(index(device.index)?, formats)),
        Command::PlayFeedback { device, sound } => {
            if device.direction != Direction::Output {
                return None;
            }
            Some(Request::PlayFeedback {
                sink: valid(known.devices.get(&device)?.name.clone())?,
                sound: match sound {
                    Sound::Builtin => Sound::Builtin,
                    Sound::Event(name) => Sound::Event(valid(name)?),
                },
            })
        }
        // The backend keeps the routing itself and reconciles toward it.
        Command::SetRouting(_) => None,
    }
}

/// Sends a request without waiting for its outcome; the server's change events
/// report the result.
pub fn execute(
    request: Request,
    context: &mut Context,
    introspector: &mut Introspector,
    feedback: &mut Feedback,
) {
    let i = introspector;
    match request {
        Request::Volume(target, index, volume) => drop(match target {
            Target::Sink => i.set_sink_volume_by_index(index, &volume, None),
            Target::Source => i.set_source_volume_by_index(index, &volume, None),
            Target::SinkInput => i.set_sink_input_volume(index, &volume, None),
            Target::SourceOutput => i.set_source_output_volume(index, &volume, None),
        }),
        Request::Mute(target, index, muted) => drop(match target {
            Target::Sink => i.set_sink_mute_by_index(index, muted, None),
            Target::Source => i.set_source_mute_by_index(index, muted, None),
            Target::SinkInput => i.set_sink_input_mute(index, muted, None),
            Target::SourceOutput => i.set_source_output_mute(index, muted, None),
        }),
        Request::DefaultSink(name) => drop(context.set_default_sink(&name, |_| {})),
        Request::DefaultSource(name) => drop(context.set_default_source(&name, |_| {})),
        Request::MoveSinkInput { stream, sink } => {
            drop(i.move_sink_input_by_index(stream, sink, None))
        }
        Request::MoveSourceOutput { stream, source } => {
            drop(i.move_source_output_by_index(stream, source, None))
        }
        Request::Port(target, index, port) => drop(match target {
            Target::Source => i.set_source_port_by_index(index, &port, None),
            _ => i.set_sink_port_by_index(index, &port, None),
        }),
        Request::Profile(card, profile) => drop(i.set_card_profile_by_index(card, &profile, None)),
        Request::LatencyOffset {
            card,
            port,
            offset_us,
        } => drop(i.set_port_latency_offset(&card, &port, offset_us, None)),
        Request::SinkFormats(sink, encodings) => {
            let saved = thread::Builder::new()
                .name("darkfader-formats".into())
                .spawn(move || {
                    if let Err(e) = formats::save_sink_formats(sink, &encodings) {
                        eprintln!("darkfader: saving formats of sink {sink} failed: {e:?}");
                    }
                });
            if let Err(e) = saved {
                eprintln!("darkfader: cannot save sink formats: {e}");
            }
        }
        Request::PlayFeedback { sink, sound } => feedback.play(context, &sink, &sound),
    }
}

/// libpulse panics on requests it rejects up front, so screen those out here.
fn valid(name: String) -> Option<String> {
    (!name.is_empty() && !name.contains('\0')).then_some(name)
}

fn index(index: u32) -> Option<u32> {
    (index != u32::MAX).then_some(index)
}

fn target(node: NodeId) -> (Target, u32) {
    match node {
        NodeId::Device(id) => match id.direction {
            Direction::Output => (Target::Sink, id.index),
            Direction::Input => (Target::Source, id.index),
        },
        NodeId::Stream(id) => match id.direction {
            Direction::Output => (Target::SinkInput, id.index),
            Direction::Input => (Target::SourceOutput, id.index),
        },
    }
}

fn current_volume(node: NodeId, known: &Shared) -> Option<&ChannelVolumes> {
    match node {
        NodeId::Device(id) => known.devices.get(&id).map(|d| &d.volume),
        NodeId::Stream(id) => known.streams.get(&id)?.volume.as_ref(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::pulse::state::SharedRef;
    use crate::domain::model::{Card, CardId, Device, DeviceId, DeviceKind, StreamId};
    use crate::domain::volume::{Channel, Volume};

    const SINK: DeviceId = DeviceId {
        direction: Direction::Output,
        index: 5,
    };

    fn known() -> SharedRef {
        let (events, _) = async_channel::unbounded();
        let known = Shared::new_ref(events);
        known.borrow_mut().devices.insert(
            SINK,
            Device {
                id: SINK,
                name: "speakers".into(),
                description: "Speakers".into(),
                kind: DeviceKind::Hardware,
                volume: ChannelVolumes::new(vec![
                    (Channel::FrontLeft, Volume(0x10000)),
                    (Channel::FrontRight, Volume(0x10000)),
                ]),
                muted: false,
                ports: vec![],
                active_port: None,
                card: None,
                formats: None,
            },
        );
        known
    }

    #[test]
    fn device_volume_keeps_the_device_channel_count() {
        let mono = ChannelVolumes::new(vec![(Channel::Mono, Volume(0x8000))]);
        let mut expected = PulseVolumes::default();
        expected.set(2, libpulse_binding::volume::Volume(0x8000));
        assert_eq!(
            plan(
                Command::SetVolume(NodeId::Device(SINK), mono),
                &known().borrow()
            ),
            Some(Request::Volume(Target::Sink, 5, expected))
        );
    }

    #[test]
    fn unknown_node_gets_no_request() {
        let stream = NodeId::Stream(StreamId {
            direction: Direction::Output,
            index: 9,
        });
        assert_eq!(
            plan(Command::SetMute(stream, true), &known().borrow()),
            None
        );
    }

    #[test]
    fn mute_addresses_the_device() {
        assert_eq!(
            plan(
                Command::SetMute(NodeId::Device(SINK), true),
                &known().borrow()
            ),
            Some(Request::Mute(Target::Sink, 5, true))
        );
    }

    #[test]
    fn default_device_is_set_by_name() {
        assert_eq!(
            plan(Command::SetDefault(SINK), &known().borrow()),
            Some(Request::DefaultSink("speakers".into()))
        );
    }

    #[test]
    fn playback_stream_cannot_move_to_a_source() {
        let stream = StreamId {
            direction: Direction::Output,
            index: 9,
        };
        let source = DeviceId {
            direction: Direction::Input,
            index: 5,
        };
        assert_eq!(
            plan(Command::MoveStream(stream, source), &known().borrow()),
            None
        );
    }

    #[test]
    fn playback_stream_moves_to_a_sink() {
        let stream = StreamId {
            direction: Direction::Output,
            index: 9,
        };
        assert_eq!(
            plan(Command::MoveStream(stream, SINK), &known().borrow()),
            Some(Request::MoveSinkInput { stream: 9, sink: 5 })
        );
    }

    #[test]
    fn latency_offset_is_set_by_card_name() {
        let known = known();
        known.borrow_mut().cards.insert(
            CardId(2),
            Card {
                id: CardId(2),
                name: "alsa_card.usb".into(),
                description: "USB".into(),
                profiles: vec![],
                active_profile: None,
                ports: vec![],
            },
        );
        let command = Command::SetLatencyOffset {
            card: CardId(2),
            port: "analog-output".into(),
            offset_us: 2500,
        };
        assert_eq!(
            plan(command, &known.borrow()),
            Some(Request::LatencyOffset {
                card: "alsa_card.usb".into(),
                port: "analog-output".into(),
                offset_us: 2500,
            })
        );
    }

    #[test]
    fn feedback_plays_on_the_sink_by_name() {
        let command = Command::PlayFeedback {
            device: SINK,
            sound: Sound::Event("audio-volume-change".into()),
        };
        assert_eq!(
            plan(command, &known().borrow()),
            Some(Request::PlayFeedback {
                sink: "speakers".into(),
                sound: Sound::Event("audio-volume-change".into()),
            })
        );
    }

    #[test]
    fn builtin_feedback_plays_on_the_sink_by_name() {
        let command = Command::PlayFeedback {
            device: SINK,
            sound: Sound::Builtin,
        };
        assert_eq!(
            plan(command, &known().borrow()),
            Some(Request::PlayFeedback {
                sink: "speakers".into(),
                sound: Sound::Builtin,
            })
        );
    }

    #[test]
    fn feedback_with_a_name_libpulse_would_reject_is_dropped() {
        let command = Command::PlayFeedback {
            device: SINK,
            sound: Sound::Event("a\0b".into()),
        };
        assert_eq!(plan(command, &known().borrow()), None);
    }

    #[test]
    fn feedback_for_an_input_device_is_dropped() {
        let known = known();
        let source = DeviceId {
            direction: Direction::Input,
            index: 6,
        };
        let mut mic = known.borrow().devices[&SINK].clone();
        mic.id = source;
        mic.name = "mic".into();
        known.borrow_mut().devices.insert(source, mic);
        let command = Command::PlayFeedback {
            device: source,
            sound: Sound::Event("audio-volume-change".into()),
        };
        assert_eq!(plan(command, &known.borrow()), None);
    }

    #[test]
    fn names_libpulse_would_reject_are_dropped() {
        let port = |name: &str| Command::SetPort(SINK, name.into());
        assert_eq!(plan(port(""), &known().borrow()), None);
        assert_eq!(plan(port("a\0b"), &known().borrow()), None);
        assert_eq!(
            plan(port("hdmi"), &known().borrow()),
            Some(Request::Port(Target::Sink, 5, "hdmi".into()))
        );
    }
}
