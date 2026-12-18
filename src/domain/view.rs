//! What the mixer shows, section by section, and pavucontrol's "Show:" filters.

use super::model::{Device, DeviceKind, Direction, Mixer, NodeId, Stream, StreamKind};
use super::order::Order;

/// The mixer with every strip, and the sound cards' profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Mixer,
    Configuration,
}

impl Tab {
    pub const ALL: [Tab; 2] = [Tab::Mixer, Tab::Configuration];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Mixer => "Mixer",
            Tab::Configuration => "Configuration",
        }
    }
}

/// A group of strips in the mixer, ordered by how often they are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Outputs,
    Playback,
    Inputs,
    Recording,
}

impl Section {
    pub const ALL: [Section; 4] = [
        Section::Outputs,
        Section::Playback,
        Section::Inputs,
        Section::Recording,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::Outputs => "Outputs",
            Section::Playback => "Playback",
            Section::Inputs => "Inputs",
            Section::Recording => "Recording",
        }
    }

    /// The section a strip belongs to.
    pub fn of(node: NodeId) -> Section {
        match node {
            NodeId::Device(id) => match id.direction {
                Direction::Output => Section::Outputs,
                Direction::Input => Section::Inputs,
            },
            NodeId::Stream(id) => match id.direction {
                Direction::Output => Section::Playback,
                Direction::Input => Section::Recording,
            },
        }
    }

    pub fn content(self) -> SectionContent {
        match self {
            Section::Outputs => SectionContent::Devices(Direction::Output),
            Section::Playback => SectionContent::Streams(Direction::Output),
            Section::Inputs => SectionContent::Devices(Direction::Input),
            Section::Recording => SectionContent::Streams(Direction::Input),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionContent {
    Devices(Direction),
    Streams(Direction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceFilter {
    All,
    AllExceptMonitors,
    Hardware,
    Virtual,
    Monitors,
}

impl DeviceFilter {
    pub fn options(direction: Direction) -> &'static [DeviceFilter] {
        match direction {
            Direction::Output => &[
                DeviceFilter::All,
                DeviceFilter::Hardware,
                DeviceFilter::Virtual,
            ],
            Direction::Input => &[
                DeviceFilter::AllExceptMonitors,
                DeviceFilter::All,
                DeviceFilter::Hardware,
                DeviceFilter::Virtual,
                DeviceFilter::Monitors,
            ],
        }
    }

    pub fn default_for(direction: Direction) -> DeviceFilter {
        Self::options(direction)[0]
    }

    pub fn label(self) -> &'static str {
        match self {
            DeviceFilter::All => "All",
            DeviceFilter::AllExceptMonitors => "No monitors",
            DeviceFilter::Hardware => "Hardware",
            DeviceFilter::Virtual => "Virtual",
            DeviceFilter::Monitors => "Monitors",
        }
    }

    fn matches(self, device: &Device) -> bool {
        match self {
            DeviceFilter::All => true,
            DeviceFilter::AllExceptMonitors => device.kind != DeviceKind::Monitor,
            DeviceFilter::Hardware => device.kind == DeviceKind::Hardware,
            DeviceFilter::Virtual => device.kind == DeviceKind::Virtual,
            DeviceFilter::Monitors => device.kind == DeviceKind::Monitor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamFilter {
    #[default]
    Applications,
    Virtual,
    All,
}

impl StreamFilter {
    pub const ALL: [StreamFilter; 3] = [
        StreamFilter::Applications,
        StreamFilter::Virtual,
        StreamFilter::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StreamFilter::Applications => "Applications",
            StreamFilter::Virtual => "Virtual",
            StreamFilter::All => "All",
        }
    }

    /// Sends show beside applications: they carry the user's own routing.
    fn matches(self, stream: &Stream) -> bool {
        match self {
            StreamFilter::Applications => {
                matches!(stream.kind, StreamKind::Application | StreamKind::Send(_))
            }
            StreamFilter::Virtual => stream.kind == StreamKind::Virtual,
            StreamFilter::All => true,
        }
    }
}

/// The per-section "Show:" choices.
#[derive(Debug, Clone, Copy)]
pub struct Filters {
    outputs: DeviceFilter,
    inputs: DeviceFilter,
    playback: StreamFilter,
    recording: StreamFilter,
}

impl Default for Filters {
    fn default() -> Self {
        Filters {
            outputs: DeviceFilter::default_for(Direction::Output),
            inputs: DeviceFilter::default_for(Direction::Input),
            playback: StreamFilter::default(),
            recording: StreamFilter::default(),
        }
    }
}

impl Filters {
    pub fn device(&self, direction: Direction) -> DeviceFilter {
        match direction {
            Direction::Output => self.outputs,
            Direction::Input => self.inputs,
        }
    }

    pub fn set_device(&mut self, direction: Direction, filter: DeviceFilter) {
        match direction {
            Direction::Output => self.outputs = filter,
            Direction::Input => self.inputs = filter,
        }
    }

    pub fn stream(&self, direction: Direction) -> StreamFilter {
        match direction {
            Direction::Output => self.playback,
            Direction::Input => self.recording,
        }
    }

    pub fn set_stream(&mut self, direction: Direction, filter: StreamFilter) {
        match direction {
            Direction::Output => self.playback = filter,
            Direction::Input => self.recording = filter,
        }
    }
}

/// One channel strip in the mixer.
#[derive(Debug, Clone, Copy)]
pub enum Strip<'a> {
    Device(&'a Device),
    Stream(&'a Stream),
}

impl<'a> Strip<'a> {
    /// The name the order remembers the strip by.
    pub fn key(self) -> &'a str {
        match self {
            Strip::Device(d) => &d.name,
            Strip::Stream(s) => &s.app_name,
        }
    }

    pub fn node(self) -> NodeId {
        match self {
            Strip::Device(d) => NodeId::Device(d.id),
            Strip::Stream(s) => NodeId::Stream(s.id),
        }
    }
}

impl Mixer {
    /// The strips a section shows, in the user's order.
    pub fn strips(&self, section: Section, filters: &Filters, order: &Order) -> Vec<Strip<'_>> {
        let mut strips: Vec<Strip> = match section.content() {
            SectionContent::Devices(direction) => self
                .devices_shown(direction, filters.device(direction))
                .into_iter()
                .map(Strip::Device)
                .collect(),
            SectionContent::Streams(direction) => self
                .streams_shown(direction, filters.stream(direction))
                .into_iter()
                .map(Strip::Stream)
                .collect(),
        };
        order.arrange(section, &mut strips, |s| s.key());
        strips
    }

    pub fn devices_shown(&self, direction: Direction, filter: DeviceFilter) -> Vec<&Device> {
        self.devices
            .values()
            .filter(|d| d.id.direction == direction && filter.matches(d))
            .collect()
    }

    pub fn streams_shown(&self, direction: Direction, filter: StreamFilter) -> Vec<&Stream> {
        self.streams
            .values()
            .filter(|s| s.id.direction == direction && filter.matches(s))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{DeviceId, Event, StreamId};
    use crate::domain::routing::{AuxSend, DeviceName};
    use crate::domain::volume::ChannelVolumes;

    fn device(direction: Direction, index: u32, kind: DeviceKind) -> Device {
        Device {
            id: DeviceId { direction, index },
            name: format!("dev{index}"),
            description: String::new(),
            kind,
            volume: ChannelVolumes::default(),
            muted: false,
            ports: vec![],
            active_port: None,
            card: None,
            formats: None,
        }
    }

    fn stream(direction: Direction, index: u32, kind: StreamKind) -> Stream {
        Stream {
            id: StreamId { direction, index },
            app_name: String::new(),
            title: String::new(),
            icon_name: None,
            kind,
            volume: None,
            muted: false,
            device: None,
        }
    }

    fn mixer(events: impl IntoIterator<Item = Event>) -> Mixer {
        let mut mixer = Mixer::default();
        events.into_iter().for_each(|e| mixer.apply(e));
        mixer
    }

    fn indices<T>(items: &[&T], index: impl Fn(&T) -> u32) -> Vec<u32> {
        items.iter().map(|i| index(i)).collect()
    }

    #[test]
    fn app_opens_on_mixer_tab() {
        assert_eq!(Tab::default().label(), "Mixer");
    }

    #[test]
    fn tab_bar_offers_mixer_and_configuration() {
        assert_eq!(Tab::ALL.map(Tab::label), ["Mixer", "Configuration"]);
    }

    #[test]
    fn mixer_lists_sections_in_usage_order() {
        assert_eq!(
            Section::ALL.map(Section::label),
            ["Outputs", "Playback", "Inputs", "Recording"]
        );
    }

    #[test]
    fn outputs_show_only_sinks_in_index_order() {
        let m = mixer([
            Event::DeviceChanged(device(Direction::Output, 9, DeviceKind::Hardware)),
            Event::DeviceChanged(device(Direction::Input, 2, DeviceKind::Hardware)),
            Event::DeviceChanged(device(Direction::Output, 4, DeviceKind::Virtual)),
        ]);
        let shown = m.devices_shown(Direction::Output, DeviceFilter::All);
        assert_eq!(indices(&shown, |d| d.id.index), [4, 9]);
    }

    #[test]
    fn hardware_filter_hides_virtual_devices() {
        let m = mixer([
            Event::DeviceChanged(device(Direction::Output, 1, DeviceKind::Hardware)),
            Event::DeviceChanged(device(Direction::Output, 2, DeviceKind::Virtual)),
        ]);
        let shown = m.devices_shown(Direction::Output, DeviceFilter::Hardware);
        assert_eq!(indices(&shown, |d| d.id.index), [1]);
    }

    #[test]
    fn inputs_hide_monitors_by_default() {
        let m = mixer([
            Event::DeviceChanged(device(Direction::Input, 1, DeviceKind::Monitor)),
            Event::DeviceChanged(device(Direction::Input, 2, DeviceKind::Hardware)),
        ]);
        let shown = m.devices_shown(
            Direction::Input,
            DeviceFilter::default_for(Direction::Input),
        );
        assert_eq!(indices(&shown, |d| d.id.index), [2]);
    }

    #[test]
    fn outputs_offer_no_monitor_filters() {
        assert!(!DeviceFilter::options(Direction::Output).contains(&DeviceFilter::Monitors));
    }

    #[test]
    fn playback_hides_virtual_streams_by_default() {
        let m = mixer([
            Event::StreamChanged(stream(Direction::Output, 1, StreamKind::Virtual)),
            Event::StreamChanged(stream(Direction::Output, 2, StreamKind::Application)),
            Event::StreamChanged(stream(Direction::Input, 3, StreamKind::Application)),
        ]);
        let shown = m.streams_shown(Direction::Output, StreamFilter::default());
        assert_eq!(indices(&shown, |s| s.id.index), [2]);
    }

    #[test]
    fn playback_shows_sends_by_default() {
        let send = AuxSend::new(DeviceName::input("mic"), "headset");
        let m = mixer([Event::StreamChanged(stream(
            Direction::Output,
            4,
            StreamKind::Send(send),
        ))]);
        let shown = m.streams_shown(Direction::Output, StreamFilter::default());
        assert_eq!(indices(&shown, |s| s.id.index), [4]);
    }
}
