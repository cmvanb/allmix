//! Conversion between libpulse `pa_cvolume` and the domain's per-channel volumes.

use libpulse_binding::channelmap::{Map, Position};
use libpulse_binding::volume::{ChannelVolumes as PulseVolumes, Volume as PulseVolume};

use crate::domain::volume::{Channel, ChannelVolumes, Volume};

pub fn from_pulse(volumes: &PulseVolumes, map: &Map) -> ChannelVolumes {
    let positions = map.get();
    let channels = volumes
        .get()
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let position = positions.get(i).copied().unwrap_or(Position::Invalid);
            (channel(position), Volume(v.0))
        })
        .collect();
    ChannelVolumes::new(channels)
}

/// Builds a cvolume for an object with `channels` channels in its channel-map order.
pub fn to_pulse(volumes: &ChannelVolumes, channels: u8) -> Option<PulseVolumes> {
    if channels == 0 || channels > PulseVolumes::CHANNELS_MAX {
        return None;
    }
    let clamp = |v: Volume| PulseVolume(v.0.min(PulseVolume::MAX.0));
    let mut cvolume = PulseVolumes::default();
    cvolume.set_len(channels);
    let source = volumes.channels();
    if source.len() == channels as usize {
        for (slot, &(_, v)) in cvolume.get_mut().iter_mut().zip(source) {
            *slot = clamp(v);
        }
    } else {
        cvolume.get_mut().fill(clamp(volumes.overall()));
    }
    Some(cvolume)
}

/// Collapses positions onto the domain's coarser set, keeping each channel's side.
fn channel(position: Position) -> Channel {
    match position {
        Position::Mono => Channel::Mono,
        Position::FrontLeft | Position::FrontLeftOfCenter | Position::TopFrontLeft => {
            Channel::FrontLeft
        }
        Position::FrontRight | Position::FrontRightOfCenter | Position::TopFrontRight => {
            Channel::FrontRight
        }
        Position::FrontCenter => Channel::FrontCenter,
        Position::RearLeft | Position::TopRearLeft => Channel::RearLeft,
        Position::RearRight | Position::TopRearRight => Channel::RearRight,
        Position::RearCenter => Channel::RearCenter,
        Position::SideLeft => Channel::SideLeft,
        Position::SideRight => Channel::SideRight,
        Position::Lfe => Channel::Lfe,
        _ => Channel::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pulse_stereo(l: u32, r: u32) -> (PulseVolumes, Map) {
        let mut map = Map::default();
        map.init_stereo();
        let mut volumes = PulseVolumes::default();
        volumes.set_len(2);
        volumes.get_mut()[0] = PulseVolume(l);
        volumes.get_mut()[1] = PulseVolume(r);
        (volumes, map)
    }

    #[test]
    fn stereo_pulse_volume_becomes_left_and_right_channels() {
        let (volumes, map) = pulse_stereo(0x8000, 0x10000);
        assert_eq!(
            from_pulse(&volumes, &map),
            ChannelVolumes::new(vec![
                (Channel::FrontLeft, Volume(0x8000)),
                (Channel::FrontRight, Volume(0x10000)),
            ])
        );
    }

    #[test]
    fn pulse_volume_round_trips_through_domain() {
        let (volumes, map) = pulse_stereo(0x8000, 0x10000);
        assert_eq!(to_pulse(&from_pulse(&volumes, &map), 2), Some(volumes));
    }

    #[test]
    fn mismatched_channel_count_sets_every_channel_to_the_overall_volume() {
        let mono = ChannelVolumes::new(vec![(Channel::Mono, Volume(0x4000))]);
        let (expected, _) = pulse_stereo(0x4000, 0x4000);
        assert_eq!(to_pulse(&mono, 2), Some(expected));
    }

    #[test]
    fn object_without_valid_channel_count_gets_no_volume() {
        let mono = ChannelVolumes::new(vec![(Channel::Mono, Volume(0x4000))]);
        assert_eq!(to_pulse(&mono, 0), None);
        assert_eq!(to_pulse(&mono, PulseVolumes::CHANNELS_MAX + 1), None);
    }

    #[test]
    fn volume_beyond_pulse_maximum_is_clamped() {
        let loud = ChannelVolumes::new(vec![(Channel::Mono, Volume(u32::MAX))]);
        let max = to_pulse(&loud, 1).map(|v| v.get()[0]);
        assert_eq!(max, Some(PulseVolume::MAX));
    }
}
