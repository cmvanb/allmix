//! Translation of libpulse introspection records into domain objects.

use std::borrow::Cow;
use std::collections::BTreeSet;

use libpulse_binding::channelmap::Map;
use libpulse_binding::context::introspect::{
    CardInfo, ServerInfo, SinkInfo, SinkInputInfo, SourceInfo, SourceOutputInfo,
};
use libpulse_binding::def::{PortAvailable, SinkFlagSet, SourceFlagSet};
use libpulse_binding::format::{self, Encoding as PulseEncoding};
use libpulse_binding::proplist::Proplist;
use libpulse_binding::proplist::properties::DEVICE_DESCRIPTION;
use libpulse_binding::volume::ChannelVolumes as PulseVolumes;

use super::classify::{device_kind, is_mixer_stream, stream_kind, stream_labels};
use super::routing::{Part, part_of};
use super::volume::from_pulse;
use crate::domain::model::{
    Availability, Card, CardId, CardPort, Defaults, Device, DeviceId, Direction, Encoding, Port,
    Profile, Stream, StreamId,
};
use crate::domain::routing::AuxSend;
use crate::domain::volume::ChannelVolumes;

pub fn sink(info: &SinkInfo, formats: Option<BTreeSet<Encoding>>) -> Device {
    Device {
        id: DeviceId {
            direction: Direction::Output,
            index: info.index,
        },
        name: text(&info.name),
        description: text(&info.description),
        kind: device_kind(
            None,
            info.flags.contains(SinkFlagSet::HARDWARE) && part_of(&info.proplist).is_none(),
        ),
        volume: from_pulse(&info.volume, &info.channel_map),
        muted: info.mute,
        ports: info
            .ports
            .iter()
            .map(|p| port(&p.name, &p.description, p.available))
            .collect(),
        active_port: info.active_port.as_deref().map(|p| text(&p.name)),
        card: info.card.map(CardId),
        formats,
    }
}

pub fn source(info: &SourceInfo) -> Device {
    Device {
        id: DeviceId {
            direction: Direction::Input,
            index: info.index,
        },
        name: text(&info.name),
        description: text(&info.description),
        kind: device_kind(
            info.monitor_of_sink,
            info.flags.contains(SourceFlagSet::HARDWARE) && part_of(&info.proplist).is_none(),
        ),
        volume: from_pulse(&info.volume, &info.channel_map),
        muted: info.mute,
        ports: info
            .ports
            .iter()
            .map(|p| port(&p.name, &p.description, p.available))
            .collect(),
        active_port: info.active_port.as_deref().map(|p| text(&p.name)),
        card: info.card.map(CardId),
        formats: None,
    }
}

/// `None` for streams that mixers hide.
pub fn sink_input(info: &SinkInputInfo) -> Option<Stream> {
    let send = match part_of(&info.proplist) {
        Some(Part::Send(send)) => Some(send),
        _ => None,
    };
    stream(StreamRecord {
        id: StreamId {
            direction: Direction::Output,
            index: info.index,
        },
        name: info.name.as_deref(),
        props: &info.proplist,
        client: info.client,
        send,
        volume: stream_volume(
            info.has_volume,
            info.volume_writable,
            &info.volume,
            &info.channel_map,
        ),
        muted: info.mute,
        device: DeviceId {
            direction: Direction::Output,
            index: info.sink,
        },
    })
}

/// `None` for streams that mixers hide, which include the recording half of a send: its
/// playback half carries the send's level.
pub fn source_output(info: &SourceOutputInfo) -> Option<Stream> {
    if matches!(part_of(&info.proplist), Some(Part::Send(_))) {
        return None;
    }
    stream(StreamRecord {
        id: StreamId {
            direction: Direction::Input,
            index: info.index,
        },
        name: info.name.as_deref(),
        props: &info.proplist,
        client: info.client,
        send: None,
        volume: stream_volume(
            info.has_volume,
            info.volume_writable,
            &info.volume,
            &info.channel_map,
        ),
        muted: info.mute,
        device: DeviceId {
            direction: Direction::Input,
            index: info.source,
        },
    })
}

pub fn card(info: &CardInfo) -> Card {
    Card {
        id: CardId(info.index),
        name: text(&info.name),
        description: info
            .proplist
            .get_str(DEVICE_DESCRIPTION)
            .unwrap_or_else(|| text(&info.name)),
        profiles: info
            .profiles
            .iter()
            .map(|p| Profile {
                name: text(&p.name),
                description: text(&p.description),
                available: p.available,
                priority: p.priority,
            })
            .collect(),
        active_profile: info.active_profile.as_deref().map(|p| text(&p.name)),
        ports: info
            .ports
            .iter()
            .map(|p| CardPort {
                name: text(&p.name),
                latency_offset_us: p.latency_offset,
            })
            .collect(),
    }
}

pub fn defaults(info: &ServerInfo) -> Defaults {
    Defaults {
        output: info.default_sink_name.as_deref().map(str::to_owned),
        input: info.default_source_name.as_deref().map(str::to_owned),
    }
}

/// The passthrough encodings among a sink's formats; PCM is always on.
pub fn encodings(formats: &[format::Info]) -> BTreeSet<Encoding> {
    formats
        .iter()
        .filter_map(|f| encoding(f.get_encoding()))
        .collect()
}

pub fn pulse_encoding(encoding: Encoding) -> PulseEncoding {
    match encoding {
        Encoding::Ac3 => PulseEncoding::AC3_IEC61937,
        Encoding::Eac3 => PulseEncoding::EAC3_IEC61937,
        Encoding::Dts => PulseEncoding::DTS_IEC61937,
        Encoding::DtsHd => PulseEncoding::DTSHD_IEC61937,
        Encoding::Mpeg => PulseEncoding::MPEG_IEC61937,
        Encoding::Aac => PulseEncoding::MPEG2_AAC_IEC61937,
        Encoding::TrueHd => PulseEncoding::TRUEHD_IEC61937,
    }
}

fn encoding(encoding: PulseEncoding) -> Option<Encoding> {
    Encoding::ALL
        .into_iter()
        .find(|&e| pulse_encoding(e) == encoding)
}

struct StreamRecord<'a> {
    id: StreamId,
    name: Option<&'a str>,
    props: &'a Proplist,
    client: Option<u32>,
    send: Option<AuxSend>,
    volume: Option<ChannelVolumes>,
    muted: bool,
    device: DeviceId,
}

fn stream(record: StreamRecord) -> Option<Stream> {
    if is_mixer_stream(record.props) {
        return None;
    }
    let labels = stream_labels(record.name, record.props);
    Some(Stream {
        id: record.id,
        app_name: labels.app_name,
        title: labels.title,
        icon_name: labels.icon_name,
        kind: stream_kind(record.client, record.send),
        volume: record.volume,
        muted: record.muted,
        device: Some(record.device),
    })
}

fn stream_volume(
    has_volume: bool,
    writable: bool,
    volumes: &PulseVolumes,
    map: &Map,
) -> Option<ChannelVolumes> {
    (has_volume && writable).then(|| from_pulse(volumes, map))
}

fn port(name: &Option<Cow<str>>, description: &Option<Cow<str>>, available: PortAvailable) -> Port {
    Port {
        name: text(name),
        description: description
            .as_deref()
            .map_or_else(|| text(name), str::to_owned),
        availability: match available {
            PortAvailable::Unknown => Availability::Unknown,
            PortAvailable::No => Availability::Unplugged,
            PortAvailable::Yes => Availability::Plugged,
        },
    }
}

fn text(value: &Option<Cow<str>>) -> String {
    value.as_deref().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo() -> (PulseVolumes, Map) {
        let mut map = Map::default();
        map.init_stereo();
        let mut volumes = PulseVolumes::default();
        volumes.reset(2);
        (volumes, map)
    }

    #[test]
    fn stream_with_read_only_or_missing_volume_has_no_fader() {
        let (volumes, map) = stereo();
        assert_eq!(stream_volume(true, false, &volumes, &map), None);
        assert_eq!(stream_volume(false, true, &volumes, &map), None);
    }

    #[test]
    fn stream_with_writable_volume_has_a_fader() {
        let (volumes, map) = stereo();
        assert!(stream_volume(true, true, &volumes, &map).is_some());
    }

    fn format(encoding: PulseEncoding) -> format::Info {
        let mut info = format::Info::new().unwrap_or_else(|| panic!("format allocation"));
        info.set_encoding(encoding);
        info
    }

    #[test]
    fn sink_formats_list_passthrough_encodings_without_pcm() {
        let formats = [
            format(PulseEncoding::PCM),
            format(PulseEncoding::AC3_IEC61937),
            format(PulseEncoding::TRUEHD_IEC61937),
        ];
        assert_eq!(
            encodings(&formats),
            BTreeSet::from([Encoding::Ac3, Encoding::TrueHd])
        );
    }
}
