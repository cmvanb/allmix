//! A fake sound server for `--demo`: fixture devices and streams that echo commands.

use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::{Duration, Instant};

use super::Backend;
use crate::domain::model::{
    Availability, Card, CardId, CardPort, Command, Defaults, Device, DeviceId, DeviceKind,
    Direction, Encoding, Event, NodeId, Port, Profile, Stream, StreamId, StreamKind,
};
use crate::domain::volume::{Channel, ChannelVolumes, Volume};

const TICK: Duration = Duration::from_millis(10);
const METER_INTERVAL: Duration = Duration::from_millis(40);

pub fn spawn() -> (Backend, async_channel::Receiver<Event>) {
    let (commands, command_rx) = async_channel::unbounded();
    let (events, event_rx) = async_channel::unbounded();
    thread::spawn(move || run(command_rx, events));
    (Backend { commands }, event_rx)
}

fn run(commands: async_channel::Receiver<Command>, events: async_channel::Sender<Event>) {
    let mut server = Server::fixture();
    let start = Instant::now();
    let mut next_meter = start;
    let send = |event| events.send_blocking(event).is_ok();
    if !server.snapshot().into_iter().all(send) {
        return;
    }
    loop {
        while let Ok(command) = commands.try_recv() {
            if !server.handle(command).into_iter().all(send) {
                return;
            }
        }
        let now = Instant::now();
        if now >= next_meter {
            next_meter = now + METER_INTERVAL;
            let t = (now - start).as_secs_f32();
            if !server.peaks(t).into_iter().all(send) {
                return;
            }
        }
        thread::sleep(TICK);
    }
}

struct Server {
    devices: BTreeMap<DeviceId, Device>,
    streams: BTreeMap<StreamId, Stream>,
    cards: BTreeMap<CardId, Card>,
    defaults: Defaults,
}

impl Server {
    fn snapshot(&self) -> Vec<Event> {
        let cards = self.cards.values().cloned().map(Event::CardChanged);
        let devices = self.devices.values().cloned().map(Event::DeviceChanged);
        let streams = self.streams.values().cloned().map(Event::StreamChanged);
        cards
            .chain(devices)
            .chain(streams)
            .chain([
                Event::DefaultsChanged(self.defaults.clone()),
                Event::Connected,
            ])
            .collect()
    }

    fn handle(&mut self, command: Command) -> Vec<Event> {
        match command {
            Command::SetVolume(NodeId::Device(id), volume) => {
                self.update_device(id, |d| d.volume = volume)
            }
            Command::SetVolume(NodeId::Stream(id), volume) => {
                self.update_stream(id, |s| s.volume = Some(volume))
            }
            Command::SetMute(NodeId::Device(id), muted) => {
                self.update_device(id, |d| d.muted = muted)
            }
            Command::SetMute(NodeId::Stream(id), muted) => {
                self.update_stream(id, |s| s.muted = muted)
            }
            Command::SetDefault(id) => {
                let Some(name) = self.devices.get(&id).map(|d| d.name.clone()) else {
                    return vec![];
                };
                match id.direction {
                    Direction::Output => self.defaults.output = Some(name),
                    Direction::Input => self.defaults.input = Some(name),
                }
                vec![Event::DefaultsChanged(self.defaults.clone())]
            }
            Command::MoveStream(id, device) => self.update_stream(id, |s| s.device = Some(device)),
            Command::SetPort(id, port) => self.update_device(id, |d| d.active_port = Some(port)),
            Command::SetFormats(id, formats) => {
                self.update_device(id, |d| d.formats = Some(formats))
            }
            Command::SetProfile(id, profile) => {
                self.update_card(id, |c| c.active_profile = Some(profile))
            }
            Command::SetLatencyOffset {
                card,
                port,
                offset_us,
            } => self.update_card(card, |c| {
                if let Some(p) = c.ports.iter_mut().find(|p| p.name == port) {
                    p.latency_offset_us = offset_us;
                }
            }),
            Command::PlayFeedback { .. } => vec![],
            Command::SetRouting(_) => vec![],
        }
    }

    fn update_device(&mut self, id: DeviceId, change: impl FnOnce(&mut Device)) -> Vec<Event> {
        self.devices
            .get_mut(&id)
            .map(|d| {
                change(d);
                Event::DeviceChanged(d.clone())
            })
            .into_iter()
            .collect()
    }

    fn update_stream(&mut self, id: StreamId, change: impl FnOnce(&mut Stream)) -> Vec<Event> {
        self.streams
            .get_mut(&id)
            .map(|s| {
                change(s);
                Event::StreamChanged(s.clone())
            })
            .into_iter()
            .collect()
    }

    fn update_card(&mut self, id: CardId, change: impl FnOnce(&mut Card)) -> Vec<Event> {
        self.cards
            .get_mut(&id)
            .map(|c| {
                change(c);
                Event::CardChanged(c.clone())
            })
            .into_iter()
            .collect()
    }

    /// Smoothly wandering levels, scaled by each node's gain so faders visibly matter.
    fn peaks(&self, t: f32) -> Vec<Event> {
        let level = |seed: u32, volume: Option<&ChannelVolumes>, muted: bool| {
            if muted {
                return 0.0;
            }
            let s = seed as f32;
            let wave = 0.3
                + 0.12 * (t * (1.3 + s * 0.17) + s).sin()
                + 0.1 * (t * (5.1 + s * 0.31) + s * 2.0).sin()
                + 0.06 * (t * 13.7 + s * 3.0).sin();
            let gain = volume.map_or(1.0, |v| {
                (v.overall().0 as f32 / Volume::NORM.0 as f32).powi(3)
            });
            (wave * gain).clamp(0.0, 1.0)
        };
        let devices = self.devices.values().map(|d| {
            Event::Peak(
                NodeId::Device(d.id),
                level(d.id.index, Some(&d.volume), d.muted),
            )
        });
        let streams = self.streams.values().map(|s| {
            Event::Peak(
                NodeId::Stream(s.id),
                level(s.id.index, s.volume.as_ref(), s.muted),
            )
        });
        devices.chain(streams).collect()
    }

    fn fixture() -> Server {
        let output = |index| DeviceId {
            direction: Direction::Output,
            index,
        };
        let input = |index| DeviceId {
            direction: Direction::Input,
            index,
        };
        let devices = [
            device(
                output(50),
                "alsa_output.pci-0000_03_00.1.hdmi-stereo",
                "Navi 31 HDMI/DP Audio Digital Stereo (HDMI) [PL2790QS]",
                stereo(100.0),
                vec![port(
                    "hdmi-output-0",
                    "HDMI / DisplayPort",
                    Availability::Plugged,
                )],
                Some(CardId(0)),
            )
            .with_formats(&[Encoding::Ac3]),
            device(
                output(51),
                "alsa_output.usb-HP_HyperX_Cloud_III_Wireless-00.analog-stereo",
                "HyperX Cloud III Wireless Analog Stereo",
                stereo(60.0),
                vec![port(
                    "analog-output",
                    "Analog Output",
                    Availability::Plugged,
                )],
                Some(CardId(1)),
            ),
            device(
                output(52),
                "alsa_output.usb-Generic_USB_Audio-00.iec958-stereo",
                "USB Audio S/PDIF Output",
                stereo(68.0),
                vec![port(
                    "iec958-stereo-output",
                    "S/PDIF Output",
                    Availability::Unknown,
                )],
                Some(CardId(2)),
            )
            .with_formats(&[]),
            device(
                output(53),
                "alsa_output.usb-Generic_USB_Audio-00.analog-stereo-speakers",
                "USB Audio Speakers",
                stereo(100.0),
                vec![
                    port("analog-output-speaker", "Speakers", Availability::Unplugged),
                    port("analog-output-lineout", "Line Out", Availability::Plugged),
                ],
                Some(CardId(2)),
            ),
            device(
                output(54),
                "alsa_output.usb-Generic_USB_Audio-00.analog-stereo-headphones",
                "USB Audio Front Headphones",
                stereo(100.0),
                vec![port(
                    "analog-output-headphones",
                    "Front Headphones",
                    Availability::Unplugged,
                )],
                Some(CardId(2)),
            ),
            device(
                input(60),
                "alsa_input.usb-HP_HyperX_Cloud_III_Wireless-00.mono-fallback",
                "HyperX Cloud III Wireless Mono",
                mono(85.0),
                vec![port(
                    "analog-input-mic",
                    "Microphone",
                    Availability::Plugged,
                )],
                Some(CardId(1)),
            ),
            device(
                input(61),
                "alsa_input.usb-Generic_USB_Audio-00.analog-stereo",
                "USB Audio Microphone",
                stereo(100.0),
                vec![
                    port("analog-input-mic", "Microphone", Availability::Unplugged),
                    port("analog-input-linein", "Line In", Availability::Unknown),
                ],
                Some(CardId(2)),
            ),
            device(
                input(62),
                "alsa_output.usb-HP_HyperX_Cloud_III_Wireless-00.analog-stereo.monitor",
                "Monitor of HyperX Cloud III Wireless Analog Stereo",
                stereo(100.0),
                vec![],
                None,
            )
            .with_kind(DeviceKind::Monitor),
            device(
                input(63),
                "alsa_output.pci-0000_03_00.1.hdmi-stereo.monitor",
                "Monitor of Navi 31 HDMI/DP Audio Digital Stereo (HDMI) [PL2790QS]",
                stereo(100.0),
                vec![],
                None,
            )
            .with_kind(DeviceKind::Monitor),
        ];
        let playback = |index| StreamId {
            direction: Direction::Output,
            index,
        };
        let recording = |index| StreamId {
            direction: Direction::Input,
            index,
        };
        let streams = [
            stream(
                playback(100),
                "Firefox",
                "Lofi Girl - lofi hip hop radio - YouTube",
                StreamKind::Application,
                output(51),
                Some(stereo(100.0)),
            ),
            stream(
                playback(101),
                "Spotify",
                "Daft Punk - Digital Love",
                StreamKind::Application,
                output(51),
                Some(stereo(72.0)),
            ),
            stream(
                playback(102),
                "Discord",
                "Playback",
                StreamKind::Application,
                output(51),
                Some(stereo(100.0)),
            ),
            stream(
                playback(103),
                "Loopback",
                "Loopback from Monitor of HyperX Cloud III Wireless",
                StreamKind::Virtual,
                output(50),
                Some(stereo(100.0)),
            ),
            stream(
                recording(200),
                "Discord",
                "Microphone",
                StreamKind::Application,
                input(60),
                Some(mono(100.0)),
            ),
            stream(
                recording(201),
                "Loopback",
                "Loopback to Navi 31 HDMI/DP Audio",
                StreamKind::Virtual,
                input(62),
                Some(stereo(100.0)),
            ),
        ];
        let cards = [
            Card {
                id: CardId(0),
                name: "alsa_card.pci-0000_03_00.1".into(),
                description: "Navi 31 HDMI/DP Audio".into(),
                profiles: vec![
                    profile(
                        "output:hdmi-stereo",
                        "Digital Stereo (HDMI) Output",
                        5900,
                        true,
                    ),
                    profile(
                        "output:hdmi-surround",
                        "Digital Surround 5.1 (HDMI) Output",
                        800,
                        true,
                    ),
                    profile(
                        "output:hdmi-stereo-extra1",
                        "Digital Stereo (HDMI 2) Output",
                        5700,
                        false,
                    ),
                    profile("off", "Off", 0, true),
                ],
                active_profile: Some("output:hdmi-stereo".into()),
                ports: vec![card_port("hdmi-output-0", 0)],
            },
            Card {
                id: CardId(1),
                name: "alsa_card.usb-HP_HyperX_Cloud_III_Wireless-00".into(),
                description: "HyperX Cloud III Wireless".into(),
                profiles: vec![
                    profile(
                        "output:analog-stereo+input:mono-fallback",
                        "Analog Stereo Output + Mono Input",
                        6501,
                        true,
                    ),
                    profile("output:analog-stereo", "Analog Stereo Output", 6500, true),
                    profile("input:mono-fallback", "Mono Input", 1, true),
                    profile("off", "Off", 0, true),
                ],
                active_profile: Some("output:analog-stereo+input:mono-fallback".into()),
                ports: vec![
                    card_port("analog-output", 0),
                    card_port("analog-input-mic", 0),
                ],
            },
            Card {
                id: CardId(2),
                name: "alsa_card.usb-Generic_USB_Audio-00".into(),
                description: "USB Audio".into(),
                profiles: vec![
                    profile("HiFi", "Play HiFi quality Music", 8000, true),
                    profile("HiFi 5+1", "Play 5.1 HiFi quality Music", 7000, false),
                    profile("off", "Off", 0, true),
                ],
                active_profile: Some("HiFi".into()),
                ports: vec![
                    card_port("iec958-stereo-output", 0),
                    card_port("analog-output-speaker", 12_000),
                    card_port("analog-output-lineout", 0),
                    card_port("analog-output-headphones", 0),
                    card_port("analog-input-mic", 0),
                    card_port("analog-input-linein", 0),
                ],
            },
        ];
        let defaults = Defaults {
            output: Some(devices[1].name.clone()),
            input: Some(devices[5].name.clone()),
        };
        Server {
            devices: devices.into_iter().map(|d| (d.id, d)).collect(),
            streams: streams.into_iter().map(|s| (s.id, s)).collect(),
            cards: cards.into_iter().map(|c| (c.id, c)).collect(),
            defaults,
        }
    }
}

fn stereo(percent: f64) -> ChannelVolumes {
    let v = Volume::from_percent(percent);
    ChannelVolumes::new(vec![(Channel::FrontLeft, v), (Channel::FrontRight, v)])
}

fn mono(percent: f64) -> ChannelVolumes {
    ChannelVolumes::new(vec![(Channel::Mono, Volume::from_percent(percent))])
}

fn port(name: &str, description: &str, availability: Availability) -> Port {
    Port {
        name: name.into(),
        description: description.into(),
        availability,
    }
}

fn card_port(name: &str, latency_offset_us: i64) -> CardPort {
    CardPort {
        name: name.into(),
        latency_offset_us,
    }
}

fn profile(name: &str, description: &str, priority: u32, available: bool) -> Profile {
    Profile {
        name: name.into(),
        description: description.into(),
        available,
        priority,
    }
}

fn device(
    id: DeviceId,
    name: &str,
    description: &str,
    volume: ChannelVolumes,
    ports: Vec<Port>,
    card: Option<CardId>,
) -> Device {
    let active_port = ports
        .iter()
        .find(|p| p.availability != Availability::Unplugged)
        .or(ports.first())
        .map(|p| p.name.clone());
    Device {
        id,
        name: name.into(),
        description: description.into(),
        kind: DeviceKind::Hardware,
        volume,
        muted: false,
        ports,
        active_port,
        card,
        formats: None,
    }
}

trait DeviceFixture {
    fn with_kind(self, kind: DeviceKind) -> Self;
    fn with_formats(self, formats: &[Encoding]) -> Self;
}

impl DeviceFixture for Device {
    fn with_kind(self, kind: DeviceKind) -> Self {
        Device { kind, ..self }
    }

    fn with_formats(self, formats: &[Encoding]) -> Self {
        Device {
            formats: Some(formats.iter().copied().collect::<BTreeSet<_>>()),
            ..self
        }
    }
}

fn stream(
    id: StreamId,
    app_name: &str,
    title: &str,
    kind: StreamKind,
    device: DeviceId,
    volume: Option<ChannelVolumes>,
) -> Stream {
    Stream {
        id,
        app_name: app_name.into(),
        title: title.into(),
        icon_name: None,
        kind,
        volume,
        muted: false,
        device: Some(device),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::Mixer;

    fn connected() -> (Server, Mixer) {
        let server = Server::fixture();
        let mut mixer = Mixer::default();
        server.snapshot().into_iter().for_each(|e| mixer.apply(e));
        (server, mixer)
    }

    fn roundtrip(server: &mut Server, mixer: &mut Mixer, command: Command) {
        server
            .handle(command)
            .into_iter()
            .for_each(|e| mixer.apply(e));
    }

    fn first(mixer: &Mixer, direction: Direction) -> DeviceId {
        mixer
            .devices
            .keys()
            .copied()
            .find(|id| id.direction == direction)
            .unwrap_or(DeviceId {
                direction,
                index: u32::MAX,
            })
    }

    #[test]
    fn snapshot_connects_with_default_headset() {
        let (_, mixer) = connected();
        let headset = DeviceId {
            direction: Direction::Output,
            index: 51,
        };
        assert!(mixer.is_default(headset));
        assert_eq!(
            mixer
                .devices_shown(Direction::Output, crate::domain::view::DeviceFilter::All)
                .len(),
            5
        );
    }

    #[test]
    fn fader_move_is_echoed() {
        let (mut server, mut mixer) = connected();
        let node = NodeId::Device(first(&mixer, Direction::Output));
        let command = mixer.set_fader(node, 0.25);
        command
            .into_iter()
            .for_each(|c| roundtrip(&mut server, &mut mixer, c));
        assert_eq!(
            mixer.volume(node).map(|v| v.overall()),
            Some(Volume::from_fader(0.25))
        );
    }

    #[test]
    fn mute_is_echoed() {
        let (mut server, mut mixer) = connected();
        let node = NodeId::Device(first(&mixer, Direction::Output));
        roundtrip(&mut server, &mut mixer, Command::SetMute(node, true));
        assert_eq!(mixer.muted(node), Some(true));
    }

    #[test]
    fn default_device_change_is_echoed() {
        let (mut server, mut mixer) = connected();
        let hdmi = first(&mixer, Direction::Output);
        roundtrip(&mut server, &mut mixer, Command::SetDefault(hdmi));
        assert!(mixer.is_default(hdmi));
    }

    #[test]
    fn moved_stream_follows_its_new_device() {
        let (mut server, mut mixer) = connected();
        let hdmi = first(&mixer, Direction::Output);
        let firefox = StreamId {
            direction: Direction::Output,
            index: 100,
        };
        roundtrip(&mut server, &mut mixer, Command::MoveStream(firefox, hdmi));
        assert_eq!(
            mixer.streams.get(&firefox).and_then(|s| s.device),
            Some(hdmi)
        );
    }

    #[test]
    fn port_profile_latency_and_formats_are_echoed() {
        let (mut server, mut mixer) = connected();
        let speakers = DeviceId {
            direction: Direction::Output,
            index: 53,
        };
        let hdmi = first(&mixer, Direction::Output);
        let commands = [
            Command::SetPort(speakers, "analog-output-speaker".into()),
            Command::SetProfile(CardId(0), "off".into()),
            Command::SetLatencyOffset {
                card: CardId(2),
                port: "analog-output-speaker".into(),
                offset_us: 5_000,
            },
            Command::SetFormats(hdmi, [Encoding::Dts].into()),
        ];
        commands
            .into_iter()
            .for_each(|c| roundtrip(&mut server, &mut mixer, c));
        let device = |id| mixer.devices.get(&id);
        assert_eq!(
            device(speakers).and_then(|d| d.active_port.as_deref()),
            Some("analog-output-speaker")
        );
        assert_eq!(
            mixer
                .cards
                .get(&CardId(0))
                .and_then(|c| c.active_profile.as_deref()),
            Some("off")
        );
        let offset = mixer.cards.get(&CardId(2)).and_then(|c| {
            c.ports
                .iter()
                .find(|p| p.name == "analog-output-speaker")
                .map(|p| p.latency_offset_us)
        });
        assert_eq!(offset, Some(5_000));
        assert_eq!(
            device(hdmi).and_then(|d| d.formats.clone()),
            Some([Encoding::Dts].into())
        );
    }

    #[test]
    fn muted_node_meters_silence() {
        let (mut server, mut mixer) = connected();
        let node = NodeId::Device(first(&mixer, Direction::Output));
        roundtrip(&mut server, &mut mixer, Command::SetMute(node, true));
        let peak = server.peaks(1.0).into_iter().find_map(|e| match e {
            Event::Peak(n, level) if n == node => Some(level),
            _ => None,
        });
        assert_eq!(peak, Some(0.0));
    }
}
