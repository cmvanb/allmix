//! Normalized mixer state, updated only by applying backend events.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::routing::{AuxSend, DeviceName, Routing};
use super::volume::{ChannelVolumes, Volume};

/// Sinks and playback streams are outputs; sources and recording streams are inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Output,
    Input,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId {
    pub direction: Direction,
    pub index: u32,
}

impl DeviceId {
    pub const fn output(index: u32) -> Self {
        DeviceId {
            direction: Direction::Output,
            index,
        }
    }

    pub const fn input(index: u32) -> Self {
        DeviceId {
            direction: Direction::Input,
            index,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamId {
    pub direction: Direction,
    pub index: u32,
}

impl StreamId {
    pub const fn output(index: u32) -> Self {
        StreamId {
            direction: Direction::Output,
            index,
        }
    }

    pub const fn input(index: u32) -> Self {
        StreamId {
            direction: Direction::Input,
            index,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CardId(pub u32);

/// Anything with a fader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeId {
    Device(DeviceId),
    Stream(StreamId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Unknown,
    Unplugged,
    Plugged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub description: String,
    pub availability: Availability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Hardware,
    Virtual,
    /// A source that captures what a sink plays.
    Monitor,
}

/// Compressed passthrough formats a sink may accept besides PCM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Encoding {
    Ac3,
    Eac3,
    Dts,
    DtsHd,
    Mpeg,
    Aac,
    TrueHd,
}

impl Encoding {
    pub const ALL: [Encoding; 7] = [
        Encoding::Ac3,
        Encoding::Eac3,
        Encoding::Dts,
        Encoding::DtsHd,
        Encoding::Mpeg,
        Encoding::Aac,
        Encoding::TrueHd,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Encoding::Ac3 => "AC-3",
            Encoding::Eac3 => "E-AC-3",
            Encoding::Dts => "DTS",
            Encoding::DtsHd => "DTS-HD",
            Encoding::Mpeg => "MPEG",
            Encoding::Aac => "AAC",
            Encoding::TrueHd => "TrueHD",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub description: String,
    pub kind: DeviceKind,
    pub volume: ChannelVolumes,
    pub muted: bool,
    pub ports: Vec<Port>,
    pub active_port: Option<String>,
    pub card: Option<CardId>,
    /// Enabled passthrough formats; `None` when the sink cannot report them.
    pub formats: Option<BTreeSet<Encoding>>,
}

impl Device {
    pub fn device_name(&self) -> DeviceName {
        DeviceName {
            direction: self.id.direction,
            name: self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamKind {
    Application,
    /// Owned by a module rather than a client, such as a loopback.
    Virtual,
    /// Carries a send of the user's routing; its volume is the send level.
    Send(AuxSend),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub id: StreamId,
    pub app_name: String,
    pub title: String,
    pub icon_name: Option<String>,
    pub kind: StreamKind,
    /// `None` for streams whose volume cannot be set.
    pub volume: Option<ChannelVolumes>,
    pub muted: bool,
    /// The device this stream plays to or records from.
    pub device: Option<DeviceId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub description: String,
    pub available: bool,
    pub priority: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardPort {
    pub name: String,
    pub latency_offset_us: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: CardId,
    pub name: String,
    pub description: String,
    pub profiles: Vec<Profile>,
    pub active_profile: Option<String>,
    pub ports: Vec<CardPort>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Defaults {
    pub output: Option<String>,
    pub input: Option<String>,
}

impl Defaults {
    pub fn get(&self, direction: Direction) -> Option<&str> {
        match direction {
            Direction::Output => self.output.as_deref(),
            Direction::Input => self.input.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Connection {
    #[default]
    Connecting,
    Ready,
}

/// Everything the backend reports; the only way mixer state changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Connected,
    Disconnected,
    DeviceChanged(Device),
    DeviceRemoved(DeviceId),
    StreamChanged(Stream),
    StreamRemoved(StreamId),
    CardChanged(Card),
    CardRemoved(CardId),
    DefaultsChanged(Defaults),
    /// Linear peak level in 0.0..=1.0.
    Peak(NodeId, f32),
    /// The server matches the last routing as far as its devices allow.
    RoutingSettled,
}

/// Everything the UI asks the backend to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    SetVolume(NodeId, ChannelVolumes),
    SetMute(NodeId, bool),
    SetDefault(DeviceId),
    MoveStream(StreamId, DeviceId),
    SetPort(DeviceId, String),
    SetProfile(CardId, String),
    SetLatencyOffset {
        card: CardId,
        port: String,
        offset_us: i64,
    },
    SetFormats(DeviceId, BTreeSet<Encoding>),
    /// Plays a sound on an output device as volume-change feedback.
    PlayFeedback {
        device: DeviceId,
        sound: Sound,
    },
    /// Makes the server's buses and sends match `Routing`, now and whenever devices change.
    SetRouting(Routing),
}

/// A volume-change feedback sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// The sound bundled with darkfader.
    Builtin,
    /// A named sample from the server's sample cache.
    Event(String),
}

#[derive(Debug, Clone, Default)]
pub struct Mixer {
    pub connection: Connection,
    pub devices: BTreeMap<DeviceId, Device>,
    pub streams: BTreeMap<StreamId, Stream>,
    pub cards: BTreeMap<CardId, Card>,
    pub defaults: Defaults,
    pub peaks: HashMap<NodeId, f32>,
}

impl Mixer {
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Connected => self.connection = Connection::Ready,
            Event::Disconnected => *self = Mixer::default(),
            Event::DeviceChanged(device) => {
                self.devices.insert(device.id, device);
            }
            Event::DeviceRemoved(id) => {
                self.devices.remove(&id);
                self.peaks.remove(&NodeId::Device(id));
            }
            Event::StreamChanged(stream) => {
                self.streams.insert(stream.id, stream);
            }
            Event::StreamRemoved(id) => {
                self.streams.remove(&id);
                self.peaks.remove(&NodeId::Stream(id));
            }
            Event::CardChanged(card) => {
                self.cards.insert(card.id, card);
            }
            Event::CardRemoved(id) => {
                self.cards.remove(&id);
            }
            Event::DefaultsChanged(defaults) => self.defaults = defaults,
            Event::Peak(node, level) => {
                if self.has_node(node) {
                    self.peaks.insert(node, level);
                }
            }
            Event::RoutingSettled => {}
        }
    }

    pub fn device_named(&self, name: &DeviceName) -> Option<&Device> {
        self.devices
            .values()
            .find(|d| d.id.direction == name.direction && d.name == name.name)
    }

    pub fn is_default(&self, id: DeviceId) -> bool {
        self.devices
            .get(&id)
            .is_some_and(|d| self.defaults.get(id.direction) == Some(d.name.as_str()))
    }

    pub fn muted(&self, node: NodeId) -> Option<bool> {
        match node {
            NodeId::Device(id) => self.devices.get(&id).map(|d| d.muted),
            NodeId::Stream(id) => self.streams.get(&id).map(|s| s.muted),
        }
    }

    /// `None` for unknown nodes and streams with fixed volume.
    pub fn volume(&self, node: NodeId) -> Option<&ChannelVolumes> {
        match node {
            NodeId::Device(id) => self.devices.get(&id).map(|d| &d.volume),
            NodeId::Stream(id) => self.streams.get(&id).and_then(|s| s.volume.as_ref()),
        }
    }

    pub fn set_fader(&self, node: NodeId, position: f32) -> Option<Command> {
        let volume = self
            .volume(node)?
            .with_overall(Volume::from_fader(position));
        Some(Command::SetVolume(node, volume))
    }

    pub fn set_balance(&self, node: NodeId, balance: f32) -> Option<Command> {
        let volume = self.volume(node)?.with_balance(balance);
        Some(Command::SetVolume(node, volume))
    }

    pub fn toggle_mute(&self, node: NodeId) -> Option<Command> {
        Some(Command::SetMute(node, !self.muted(node)?))
    }

    fn has_node(&self, node: NodeId) -> bool {
        self.muted(node).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::volume::Channel;

    const SINK: DeviceId = DeviceId::output(3);
    const SOURCE: DeviceId = DeviceId::input(3);
    const PLAYBACK: StreamId = StreamId::output(7);

    fn stereo(l: u32, r: u32) -> ChannelVolumes {
        ChannelVolumes::new(vec![
            (Channel::FrontLeft, Volume(l)),
            (Channel::FrontRight, Volume(r)),
        ])
    }

    pub(crate) fn device(id: DeviceId, name: &str) -> Device {
        Device {
            id,
            name: name.into(),
            description: name.into(),
            kind: DeviceKind::Hardware,
            volume: stereo(0x10000, 0x10000),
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
            app_name: "Firefox".into(),
            title: "Video".into(),
            icon_name: None,
            kind: StreamKind::Application,
            volume: Some(stereo(0x8000, 0x8000)),
            muted: false,
            device: Some(device),
        }
    }

    #[test]
    fn changed_device_is_listed() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::DeviceChanged(device(SINK, "hdmi")));
        assert_eq!(
            mixer.devices.get(&SINK).map(|d| d.name.as_str()),
            Some("hdmi")
        );
    }

    #[test]
    fn sink_and_source_with_same_index_are_distinct() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::DeviceChanged(device(SINK, "speakers")));
        mixer.apply(Event::DeviceChanged(device(SOURCE, "mic")));
        assert_eq!(mixer.devices.len(), 2);
    }

    #[test]
    fn removed_device_and_its_meter_disappear() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::DeviceChanged(device(SINK, "hdmi")));
        mixer.apply(Event::Peak(NodeId::Device(SINK), 0.5));
        mixer.apply(Event::DeviceRemoved(SINK));
        assert!(mixer.devices.is_empty());
        assert!(mixer.peaks.is_empty());
    }

    #[test]
    fn removed_stream_and_its_meter_disappear() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::StreamChanged(stream(PLAYBACK, SINK)));
        mixer.apply(Event::Peak(NodeId::Stream(PLAYBACK), 0.5));
        mixer.apply(Event::StreamRemoved(PLAYBACK));
        assert!(mixer.streams.is_empty());
        assert!(mixer.peaks.is_empty());
    }

    #[test]
    fn peak_for_known_node_is_recorded() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::DeviceChanged(device(SINK, "hdmi")));
        mixer.apply(Event::Peak(NodeId::Device(SINK), 0.25));
        assert_eq!(mixer.peaks.get(&NodeId::Device(SINK)), Some(&0.25));
    }

    #[test]
    fn late_peak_for_removed_node_is_ignored() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::Peak(NodeId::Device(SINK), 0.25));
        assert!(mixer.peaks.is_empty());
    }

    #[test]
    fn connected_marks_ready() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::Connected);
        assert_eq!(mixer.connection, Connection::Ready);
    }

    #[test]
    fn disconnect_forgets_everything_and_reconnects() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::Connected);
        mixer.apply(Event::DeviceChanged(device(SINK, "hdmi")));
        mixer.apply(Event::StreamChanged(stream(PLAYBACK, SINK)));
        mixer.apply(Event::DefaultsChanged(Defaults {
            output: Some("hdmi".into()),
            input: None,
        }));
        mixer.apply(Event::Disconnected);
        assert_eq!(mixer.connection, Connection::Connecting);
        assert!(mixer.devices.is_empty() && mixer.streams.is_empty());
        assert_eq!(mixer.defaults, Defaults::default());
    }

    #[test]
    fn default_device_is_matched_by_name() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::DeviceChanged(device(SINK, "hdmi")));
        mixer.apply(Event::DefaultsChanged(Defaults {
            output: Some("hdmi".into()),
            input: None,
        }));
        assert!(mixer.is_default(SINK));
        assert!(!mixer.is_default(SOURCE));
    }

    #[test]
    fn fader_move_scales_all_channels() {
        let mut mixer = Mixer::default();
        let mut dev = device(SINK, "hdmi");
        dev.volume = stereo(0x10000, 0x8000);
        mixer.apply(Event::DeviceChanged(dev));
        let target = Volume::from_fader(0.5);
        assert_eq!(
            mixer.set_fader(NodeId::Device(SINK), 0.5),
            Some(Command::SetVolume(
                NodeId::Device(SINK),
                stereo(target.0, target.0 / 2)
            ))
        );
    }

    #[test]
    fn fader_on_fixed_volume_stream_does_nothing() {
        let mut mixer = Mixer::default();
        let mut s = stream(PLAYBACK, SINK);
        s.volume = None;
        mixer.apply(Event::StreamChanged(s));
        assert_eq!(mixer.set_fader(NodeId::Stream(PLAYBACK), 0.5), None);
    }

    #[test]
    fn balance_knob_keeps_overall() {
        let mut mixer = Mixer::default();
        mixer.apply(Event::StreamChanged(stream(PLAYBACK, SINK)));
        assert_eq!(
            mixer.set_balance(NodeId::Stream(PLAYBACK), 0.5),
            Some(Command::SetVolume(
                NodeId::Stream(PLAYBACK),
                stereo(0x4000, 0x8000)
            ))
        );
    }

    #[test]
    fn mute_button_toggles() {
        let mut mixer = Mixer::default();
        let mut dev = device(SINK, "hdmi");
        dev.muted = true;
        mixer.apply(Event::DeviceChanged(dev));
        assert_eq!(
            mixer.toggle_mute(NodeId::Device(SINK)),
            Some(Command::SetMute(NodeId::Device(SINK), false))
        );
    }

    #[test]
    fn unknown_node_yields_no_command() {
        let mixer = Mixer::default();
        assert_eq!(mixer.toggle_mute(NodeId::Device(SINK)), None);
    }
}
