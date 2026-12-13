//! What the backend knows about the server, shared with libpulse callbacks.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::{Rc, Weak};

use libpulse_binding::callbacks::ListResult;
use libpulse_binding::context::ext_device_restore::{DeviceRestore, Info as FormatsInfo};
use libpulse_binding::context::introspect::{
    CardInfo, Introspector, ServerInfo, SinkInfo, SinkInputInfo, SourceInfo, SourceOutputInfo,
};
use libpulse_binding::context::subscribe::{Facility, Operation};
use libpulse_binding::def::Device as DeviceType;

use super::classify::is_own_stream;
use super::convert;
use crate::domain::model::{
    Card, CardId, Device, DeviceId, Direction, Encoding, Event, NodeId, Stream, StreamId,
};

pub type SharedRef = Rc<RefCell<Shared>>;

/// Handles that exist only while connected.
pub struct Link {
    pub introspector: Introspector,
    /// module-device-restore, which stores each sink's passthrough formats.
    pub restore: DeviceRestore,
    /// This connection's client index on the server.
    pub client: Option<u32>,
}

pub struct Shared {
    this: Weak<RefCell<Shared>>,
    events: async_channel::Sender<Event>,
    pub link: Option<Link>,
    online: Option<bool>,
    pub devices: HashMap<DeviceId, Device>,
    /// Sink index to the index of the source that monitors it.
    pub sink_monitors: HashMap<u32, u32>,
    pub streams: HashMap<StreamId, Stream>,
    pub cards: HashMap<CardId, Card>,
    /// Passthrough formats by sink index, as last read from module-device-restore.
    formats: HashMap<u32, BTreeSet<Encoding>>,
    /// Set whenever the objects that need peak meters may have changed.
    pub meters_dirty: bool,
}

/// Builds a list callback that feeds each record into a `Shared` method.
macro_rules! feed {
    ($this:expr, $method:ident) => {{
        let this = $this.clone();
        move |result| {
            if let ListResult::Item(info) = result {
                if let Some(shared) = this.upgrade() {
                    shared.borrow_mut().$method(info);
                }
            }
        }
    }};
}

impl Shared {
    pub fn new_ref(events: async_channel::Sender<Event>) -> SharedRef {
        Rc::new_cyclic(|this| {
            RefCell::new(Shared {
                this: this.clone(),
                events,
                link: None,
                online: None,
                devices: HashMap::new(),
                sink_monitors: HashMap::new(),
                streams: HashMap::new(),
                cards: HashMap::new(),
                formats: HashMap::new(),
                meters_dirty: false,
            })
        })
    }

    pub fn weak(&self) -> Weak<RefCell<Shared>> {
        self.this.clone()
    }

    pub fn emit(&self, event: Event) {
        let _ = self.events.try_send(event);
    }

    /// Recording streams have no meter of their own and show their source's level.
    pub fn peak(&self, node: NodeId, level: f32) {
        self.emit(Event::Peak(node, level));
        let NodeId::Device(
            source @ DeviceId {
                direction: Direction::Input,
                ..
            },
        ) = node
        else {
            return;
        };
        for stream in self.streams.values() {
            if stream.device == Some(source) {
                self.emit(Event::Peak(NodeId::Stream(stream.id), level));
            }
        }
    }

    pub fn connected(&mut self, link: Link) {
        self.link = Some(link);
        self.online = Some(true);
        self.emit(Event::Connected);
        self.fetch_all();
    }

    /// Forgets the server; announces it once per outage.
    pub fn disconnected(&mut self) {
        self.link = None;
        self.devices.clear();
        self.sink_monitors.clear();
        self.streams.clear();
        self.cards.clear();
        self.formats.clear();
        self.meters_dirty = false;
        if self.online != Some(false) {
            self.emit(Event::Disconnected);
        }
        self.online = Some(false);
    }

    pub fn on_subscription(
        &mut self,
        facility: Option<Facility>,
        op: Option<Operation>,
        index: u32,
    ) {
        let Some(facility) = facility else { return };
        match op {
            Some(Operation::Removed) => self.removed(facility, index),
            Some(Operation::New | Operation::Changed) => self.fetch(facility, index),
            None => {}
        }
    }

    /// Re-reads a sink's formats after module-device-restore reports a change.
    pub fn on_formats_changed(&mut self, device_type: DeviceType, index: u32) {
        if device_type == DeviceType::Sink {
            self.fetch_formats(index);
        }
    }

    fn fetch_formats(&mut self, index: u32) {
        let Some(link) = &mut self.link else { return };
        let this = &self.this;
        link.restore
            .read_formats(DeviceType::Sink, index, feed!(this, formats));
    }

    fn fetch_all(&mut self) {
        let Some(link) = &mut self.link else { return };
        let this = &self.this;
        link.restore.read_formats_all(feed!(this, formats));
        let i = &link.introspector;
        i.get_server_info(server_callback(this));
        i.get_card_info_list(feed!(this, card));
        i.get_sink_info_list(feed!(this, sink));
        i.get_source_info_list(feed!(this, source));
        i.get_sink_input_info_list(feed!(this, sink_input));
        i.get_source_output_info_list(feed!(this, source_output));
    }

    fn fetch(&self, facility: Facility, index: u32) {
        let Some(link) = &self.link else { return };
        let i = &link.introspector;
        let this = &self.this;
        match facility {
            Facility::Sink => drop(i.get_sink_info_by_index(index, feed!(this, sink))),
            Facility::Source => drop(i.get_source_info_by_index(index, feed!(this, source))),
            Facility::SinkInput => drop(i.get_sink_input_info(index, feed!(this, sink_input))),
            Facility::SourceOutput => {
                drop(i.get_source_output_info(index, feed!(this, source_output)))
            }
            Facility::Card => drop(i.get_card_info_by_index(index, feed!(this, card))),
            Facility::Server => drop(i.get_server_info(server_callback(this))),
            _ => {}
        }
    }

    fn removed(&mut self, facility: Facility, index: u32) {
        let device = |direction| DeviceId { direction, index };
        let stream = |direction| StreamId { direction, index };
        match facility {
            Facility::Sink => {
                self.sink_monitors.remove(&index);
                self.formats.remove(&index);
                self.remove_device(device(Direction::Output));
            }
            Facility::Source => self.remove_device(device(Direction::Input)),
            Facility::SinkInput => self.remove_stream(stream(Direction::Output)),
            Facility::SourceOutput => self.remove_stream(stream(Direction::Input)),
            Facility::Card if self.cards.remove(&CardId(index)).is_some() => {
                self.emit(Event::CardRemoved(CardId(index)));
            }
            _ => {}
        }
    }

    fn sink(&mut self, info: &SinkInfo) {
        let is_new = self
            .sink_monitors
            .insert(info.index, info.monitor_source)
            .is_none();
        let formats = self.formats.get(&info.index).cloned();
        let unread = formats.is_none();
        self.update_device(convert::sink(info, formats));
        if is_new && unread {
            self.fetch_formats(info.index);
        }
    }

    fn formats(&mut self, info: &FormatsInfo) {
        if info.dtype != DeviceType::Sink {
            return;
        }
        let formats = convert::encodings(&info.formats);
        self.formats.insert(info.index, formats.clone());
        let id = DeviceId {
            direction: Direction::Output,
            index: info.index,
        };
        if let Some(mut device) = self.devices.get(&id).cloned() {
            device.formats = Some(formats);
            self.update_device(device);
        }
    }

    fn source(&mut self, info: &SourceInfo) {
        self.update_device(convert::source(info));
    }

    fn sink_input(&mut self, info: &SinkInputInfo) {
        if is_own_stream(info.client, self.link.as_ref().and_then(|l| l.client)) {
            return;
        }
        if let Some(stream) = convert::sink_input(info) {
            self.update_stream(stream);
        }
    }

    fn source_output(&mut self, info: &SourceOutputInfo) {
        if let Some(stream) = convert::source_output(info) {
            self.update_stream(stream);
        }
    }

    fn card(&mut self, info: &CardInfo) {
        let card = convert::card(info);
        self.cards.insert(card.id, card.clone());
        self.emit(Event::CardChanged(card));
    }

    fn server(&mut self, info: &ServerInfo) {
        self.emit(Event::DefaultsChanged(convert::defaults(info)));
    }

    fn update_device(&mut self, device: Device) {
        self.devices.insert(device.id, device.clone());
        self.meters_dirty = true;
        self.emit(Event::DeviceChanged(device));
    }

    fn remove_device(&mut self, id: DeviceId) {
        if self.devices.remove(&id).is_some() {
            self.meters_dirty = true;
            self.emit(Event::DeviceRemoved(id));
        }
    }

    fn update_stream(&mut self, stream: Stream) {
        self.streams.insert(stream.id, stream.clone());
        self.meters_dirty = true;
        self.emit(Event::StreamChanged(stream));
    }

    fn remove_stream(&mut self, id: StreamId) {
        if self.streams.remove(&id).is_some() {
            self.meters_dirty = true;
            self.emit(Event::StreamRemoved(id));
        }
    }
}

fn server_callback(this: &Weak<RefCell<Shared>>) -> impl FnMut(&ServerInfo) + 'static {
    let this = this.clone();
    move |info| {
        if let Some(shared) = this.upgrade() {
            shared.borrow_mut().server(info);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::StreamKind;

    #[test]
    fn source_peak_also_drives_streams_recording_from_it() {
        let (events, received) = async_channel::unbounded();
        let shared = Shared::new_ref(events);
        let source = DeviceId {
            direction: Direction::Input,
            index: 3,
        };
        let recording = StreamId {
            direction: Direction::Input,
            index: 9,
        };
        shared.borrow_mut().streams.insert(
            recording,
            Stream {
                id: recording,
                app_name: String::new(),
                title: String::new(),
                icon_name: None,
                kind: StreamKind::Application,
                volume: None,
                muted: false,
                device: Some(source),
            },
        );
        shared.borrow().peak(NodeId::Device(source), 0.5);
        let peaks: Vec<Event> = std::iter::from_fn(|| received.try_recv().ok()).collect();
        assert_eq!(
            peaks,
            vec![
                Event::Peak(NodeId::Device(source), 0.5),
                Event::Peak(NodeId::Stream(recording), 0.5),
            ]
        );
    }
}
