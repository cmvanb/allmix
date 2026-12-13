//! What each tab shows, and pavucontrol's "Show:" filters.

use super::model::{Device, DeviceKind, Direction, Mixer, Stream, StreamKind};

/// Ordered by how often they are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Outputs,
    Playback,
    Inputs,
    Recording,
    Configuration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabContent {
    Devices(Direction),
    Streams(Direction),
    Cards,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Outputs,
        Tab::Playback,
        Tab::Inputs,
        Tab::Recording,
        Tab::Configuration,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Outputs => "Outputs",
            Tab::Playback => "Playback",
            Tab::Inputs => "Inputs",
            Tab::Recording => "Recording",
            Tab::Configuration => "Configuration",
        }
    }

    pub fn content(self) -> TabContent {
        match self {
            Tab::Outputs => TabContent::Devices(Direction::Output),
            Tab::Playback => TabContent::Streams(Direction::Output),
            Tab::Inputs => TabContent::Devices(Direction::Input),
            Tab::Recording => TabContent::Streams(Direction::Input),
            Tab::Configuration => TabContent::Cards,
        }
    }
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

    fn matches(self, stream: &Stream) -> bool {
        match self {
            StreamFilter::Applications => stream.kind == StreamKind::Application,
            StreamFilter::Virtual => stream.kind == StreamKind::Virtual,
            StreamFilter::All => true,
        }
    }
}

/// The per-tab "Show:" choices, kept while switching tabs.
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

impl Mixer {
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
    fn app_opens_on_outputs_tab() {
        assert_eq!(Tab::default(), Tab::Outputs);
    }

    #[test]
    fn tabs_ordered_by_usage() {
        assert_eq!(
            Tab::ALL.map(Tab::label),
            [
                "Outputs",
                "Playback",
                "Inputs",
                "Recording",
                "Configuration"
            ]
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
}
