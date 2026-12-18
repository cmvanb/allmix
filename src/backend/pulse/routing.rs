//! Makes the server's buses and sends match the user's routing, through modules that
//! PulseAudio and pipewire-pulse both offer: null sinks, remapped sources and loopbacks.
//! The modules outlive the connection, and the server restores their levels by name.

use std::collections::{HashMap, HashSet};

use libpulse_binding::proplist::Proplist;

use crate::domain::model::Direction;
use crate::domain::routing::{AuxSend, Bus, DeviceName, Routing};

const BUS_PROP: &str = "darkfader.bus";
const MIC_PROP: &str = "darkfader.mic";
const SEND_FROM_PROP: &str = "darkfader.send.from";
const SEND_TO_PROP: &str = "darkfader.send.to";

/// What one of darkfader's modules does on the server.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Part {
    Bus(String),
    Mic(String),
    Send(AuxSend),
}

/// The part a device or stream plays, from the properties darkfader gave it.
pub fn part_of(props: &Proplist) -> Option<Part> {
    if let Some(id) = props.get_str(BUS_PROP) {
        return Some(Part::Bus(id));
    }
    if let Some(id) = props.get_str(MIC_PROP) {
        return Some(Part::Mic(id));
    }
    let from = DeviceName::parse(&props.get_str(SEND_FROM_PROP)?)?;
    Some(Part::Send(AuxSend::new(from, props.get_str(SEND_TO_PROP)?)))
}

/// A module to load, by name and argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub name: &'static str,
    pub argument: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Load(Part, Module),
    Unload(u32),
}

/// The devices on the server, by name.
#[derive(Debug, Default)]
pub struct Present {
    pub sinks: HashSet<String>,
    /// Each output's monitor source, by output.
    pub monitors: HashMap<String, String>,
    pub sources: HashSet<String>,
}

/// A device or stream one of darkfader's modules made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    Sink(u32),
    Source(u32),
    SinkInput(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Owned {
    module: u32,
    object: Object,
}

/// What the backend knows of darkfader's modules on the server, and what it wants there.
#[derive(Debug, Default)]
pub struct Reconciler {
    desired: Option<Routing>,
    owned: HashMap<Part, Owned>,
    /// Requested and not yet seen; holds the module once the server answers.
    pending: HashMap<Part, Option<u32>>,
    /// Modules that duplicate an owned part, as two darkfaders racing would leave.
    extra: HashSet<u32>,
    /// Parts the server refused; tried again once the routing or the devices change.
    failed: HashSet<Part>,
    /// Requests whose answer is outstanding.
    inflight: usize,
    dirty: bool,
    settled: bool,
}

impl Reconciler {
    pub fn desired(&self) -> Option<&Routing> {
        self.desired.as_ref()
    }

    /// Whether anything changed since the last `take_actions`.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn set_desired(&mut self, routing: Routing) {
        self.desired = Some(routing);
        self.failed.clear();
        self.touch();
    }

    /// A device came or went, so parts waiting for it may load now.
    pub fn devices_changed(&mut self) {
        self.failed.clear();
        self.touch();
    }

    /// Forgets the server after a disconnect; the routing stays wanted.
    pub fn reset(&mut self) {
        *self = Reconciler {
            desired: self.desired.take(),
            dirty: true,
            ..Reconciler::default()
        };
    }

    /// Notes an object a module of darkfader's made; returns whether this run requested it.
    pub fn seen(&mut self, part: Part, module: Option<u32>, object: Object) -> bool {
        let Some(module) = module else {
            return false;
        };
        let requested = self.pending.remove(&part).is_some();
        match self.owned.get(&part) {
            Some(owned) if owned.module == module => {}
            Some(_) => {
                self.extra.insert(module);
                self.touch();
            }
            None => {
                self.owned.insert(part, Owned { module, object });
                self.touch();
            }
        }
        requested
    }

    pub fn object_removed(&mut self, object: Object) {
        let before = self.owned.len();
        self.owned.retain(|_, owned| owned.object != object);
        if self.owned.len() != before {
            self.touch();
        }
    }

    pub fn module_removed(&mut self, module: u32) {
        self.owned.retain(|_, owned| owned.module != module);
        self.pending.retain(|_, pending| *pending != Some(module));
        self.extra.remove(&module);
        self.touch();
    }

    /// The server's answer to loading `part`: the module, or `None` when it refused.
    pub fn loaded(&mut self, part: Part, module: Option<u32>) {
        self.answered();
        match module {
            Some(module) => {
                if let Some(pending) = self.pending.get_mut(&part) {
                    *pending = Some(module);
                }
            }
            None => {
                self.pending.remove(&part);
                self.failed.insert(part);
            }
        }
    }

    /// The server answered a request that changes nothing the reconciler tracks.
    pub fn answered(&mut self) {
        self.inflight = self.inflight.saturating_sub(1);
        self.touch();
    }

    /// A request whose answer comes back through `answered`.
    pub fn requested(&mut self) {
        self.inflight += 1;
        self.settled = false;
    }

    /// What to change on the server, once per change in what is known; marks loads pending.
    pub fn take_actions(&mut self, present: &Present) -> Vec<Action> {
        if !std::mem::take(&mut self.dirty) {
            return Vec::new();
        }
        let actions = self.plan(present);
        for action in &actions {
            if let Action::Load(part, _) = action {
                self.pending.insert(part.clone(), None);
            }
            self.inflight += 1;
        }
        actions
    }

    /// `true` once each time the server comes to match the routing.
    pub fn settle(&mut self) -> bool {
        let quiet = self.desired.is_some()
            && !self.dirty
            && self.pending.is_empty()
            && self.extra.is_empty()
            && self.inflight == 0;
        let newly = quiet && !self.settled;
        self.settled |= newly;
        newly
    }

    fn touch(&mut self) {
        self.dirty = true;
        self.settled = false;
    }

    fn plan(&self, present: &Present) -> Vec<Action> {
        let Some(desired) = &self.desired else {
            return Vec::new();
        };
        let (wanted, loadable) = wanted(desired, present);
        let unloads = self
            .owned
            .iter()
            .filter(|(part, _)| !wanted.contains(part))
            .map(|(_, owned)| owned.module)
            .chain(self.extra.iter().copied())
            .map(Action::Unload);
        let loads = loadable
            .into_iter()
            .filter(|(part, _)| {
                !self.owned.contains_key(part)
                    && !self.pending.contains_key(part)
                    && !self.failed.contains(part)
            })
            .map(|(part, module)| Action::Load(part, module));
        unloads.chain(loads).collect()
    }
}

/// Every part the routing calls for, and those whose devices are present to load now.
fn wanted(desired: &Routing, present: &Present) -> (HashSet<Part>, Vec<(Part, Module)>) {
    let mut wanted = HashSet::new();
    let mut loadable = Vec::new();
    for bus in desired.buses() {
        let part = Part::Bus(bus.id.clone());
        wanted.insert(part.clone());
        // A device already holding the name, perhaps left by hand, takes the bus's place.
        if !present.sinks.contains(&bus.sink())
            && let Some(module) = null_sink(bus)
        {
            loadable.push((part, module));
        }
        if !bus.mic {
            continue;
        }
        let part = Part::Mic(bus.id.clone());
        wanted.insert(part.clone());
        if let Some(monitor) = present.monitors.get(&bus.sink())
            && !present.sources.contains(&bus.mic_source())
            && let Some(module) = remap_source(bus, monitor)
        {
            loadable.push((part, module));
        }
    }
    for send in desired.sends() {
        let part = Part::Send(send.clone());
        wanted.insert(part.clone());
        let source = match send.from.direction {
            Direction::Output => present.monitors.get(&send.from.name),
            Direction::Input => present.sources.get(&send.from.name),
        };
        if let Some(source) = source
            && present.sinks.contains(&send.to)
            && let Some(module) = loopback(send, source)
        {
            loadable.push((part, module));
        }
    }
    (wanted, loadable)
}

fn null_sink(bus: &Bus) -> Option<Module> {
    let sink = plain(bus.sink())?;
    let label = label(&bus.label);
    Some(Module {
        name: "module-null-sink",
        argument: format!(
            "sink_name={sink} sink_properties='device.description=\"{label}\" {BUS_PROP}=\"{}\"'",
            bus.id
        ),
    })
}

fn remap_source(bus: &Bus, monitor: &str) -> Option<Module> {
    let (master, source) = (plain(monitor.to_owned())?, plain(bus.mic_source())?);
    let label = label(&bus.label);
    Some(Module {
        name: "module-remap-source",
        argument: format!(
            "master={master} source_name={source} \
             source_properties='device.description=\"{label}\" {MIC_PROP}=\"{}\"'",
            bus.id
        ),
    })
}

/// The loopback stays on its devices: moved elsewhere, a send would play where nobody asked.
fn loopback(send: &AuxSend, source: &str) -> Option<Module> {
    let (source, sink) = (plain(source.to_owned())?, plain(send.to.clone())?);
    let from = plain(send.from.key())?;
    let tags = format!("{SEND_FROM_PROP}=\"{from}\" {SEND_TO_PROP}=\"{sink}\"");
    // The server restores a stream's level by its media name, so it names the send exactly.
    let media = format!("Send from {} to {sink}", send.from.name);
    Some(Module {
        name: "module-loopback",
        argument: format!(
            "source={source} sink={sink} source_dont_move=true sink_dont_move=true \
             sink_input_properties='media.name=\"{media}\" {tags}' \
             source_output_properties='{tags}'"
        ),
    })
}

/// A device name that needs no escaping inside module arguments.
fn plain(name: String) -> Option<String> {
    let safe = !name.is_empty()
        && !name
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\'));
    safe.then_some(name)
}

/// The label without the characters that would end its quotes.
fn label(text: &str) -> String {
    text.chars()
        .filter(|&c| !c.is_control() && !matches!(c, '"' | '\'' | '\\'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADSET: &str = "alsa_output.headset";
    const MIC: &str = "alsa_input.mic";

    fn present(sinks: &[&str], sources: &[&str]) -> Present {
        Present {
            sinks: sinks.iter().map(|s| s.to_string()).collect(),
            monitors: sinks
                .iter()
                .map(|s| (s.to_string(), format!("{s}.monitor")))
                .collect(),
            sources: sources.iter().map(|s| s.to_string()).collect(),
        }
    }

    /// The modules `routing` loads on a server with `present`'s devices.
    fn loads(routing: &Routing, present: &Present) -> Vec<(Part, Module)> {
        wanted(routing, present).1
    }

    fn mix_with_mic() -> (Routing, String) {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Stream \"Mix\"");
        routing.set_mic(&mix, true);
        (routing, mix)
    }

    #[test]
    fn bus_loads_as_a_null_sink_tagged_with_its_id() {
        let (routing, mix) = mix_with_mic();
        assert_eq!(
            loads(&routing, &present(&[], &[])),
            [(
                Part::Bus(mix),
                Module {
                    name: "module-null-sink",
                    argument: "sink_name=darkfader.bus.stream-mix sink_properties=\
                        'device.description=\"Stream Mix\" darkfader.bus=\"stream-mix\"'"
                        .into(),
                }
            )]
        );
    }

    #[test]
    fn bus_mic_waits_for_the_bus_and_remaps_its_monitor() {
        let (routing, mix) = mix_with_mic();
        let early = loads(&routing, &present(&[], &[]));
        assert!(!early.iter().any(|(part, _)| matches!(part, Part::Mic(_))));
        let loaded = loads(&routing, &present(&["darkfader.bus.stream-mix"], &[]));
        let [(Part::Mic(id), module)] = loaded.as_slice() else {
            panic!("expected the mic alone to load: {loaded:?}");
        };
        assert_eq!(*id, mix);
        assert_eq!(module.name, "module-remap-source");
        assert!(module.argument.starts_with(
            "master=darkfader.bus.stream-mix.monitor source_name=darkfader.mic.stream-mix "
        ));
    }

    #[test]
    fn send_loads_as_a_loopback_once_both_devices_are_present() {
        let mut routing = Routing::default();
        routing.add_send(AuxSend::new(DeviceName::input(MIC), HEADSET));
        assert_eq!(loads(&routing, &present(&[], &[MIC])), []);
        let loaded = loads(&routing, &present(&[HEADSET], &[MIC]));
        let [(Part::Send(_), module)] = loaded.as_slice() else {
            panic!("expected one loopback: {loaded:?}");
        };
        assert_eq!(
            module.argument,
            "source=alsa_input.mic sink=alsa_output.headset source_dont_move=true \
             sink_dont_move=true sink_input_properties='media.name=\"Send from alsa_input.mic \
             to alsa_output.headset\" darkfader.send.from=\"input:alsa_input.mic\" \
             darkfader.send.to=\"alsa_output.headset\"' source_output_properties='\
             darkfader.send.from=\"input:alsa_input.mic\" darkfader.send.to=\"alsa_output.headset\"'"
        );
    }

    #[test]
    fn send_from_an_output_records_its_monitor() {
        let mut routing = Routing::default();
        routing.add_send(AuxSend::new(DeviceName::output("hdmi"), HEADSET));
        let loaded = loads(&routing, &present(&[HEADSET, "hdmi"], &[]));
        let [(_, module)] = loaded.as_slice() else {
            panic!("expected one loopback: {loaded:?}");
        };
        assert!(
            module
                .argument
                .starts_with("source=hdmi.monitor sink=alsa_output.headset ")
        );
    }

    #[test]
    fn device_names_that_need_quoting_are_not_loaded() {
        let mut routing = Routing::default();
        routing.add_send(AuxSend::new(DeviceName::input("odd mic"), HEADSET));
        assert_eq!(loads(&routing, &present(&[HEADSET], &["odd mic"])), []);
    }

    #[test]
    fn labels_lose_quotes_and_control_characters() {
        assert_eq!(label("a\"b'c\\d\ne"), "abcde");
    }

    fn reconciler(routing: Routing) -> Reconciler {
        let mut reconciler = Reconciler::default();
        reconciler.set_desired(routing);
        reconciler
    }

    fn parts(actions: &[Action]) -> Vec<Part> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Load(part, _) => Some(part.clone()),
                Action::Unload(_) => None,
            })
            .collect()
    }

    #[test]
    fn requested_part_is_not_requested_again_while_pending() {
        let (routing, _) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        assert_eq!(reconciler.take_actions(&present(&[], &[])).len(), 1);
        reconciler.devices_changed();
        assert_eq!(reconciler.take_actions(&present(&[], &[])), []);
    }

    #[test]
    fn refused_part_waits_for_a_device_change() {
        let (routing, mix) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        reconciler.take_actions(&present(&[], &[]));
        reconciler.loaded(Part::Bus(mix), None);
        assert_eq!(reconciler.take_actions(&present(&[], &[])), []);
        reconciler.devices_changed();
        assert_eq!(reconciler.take_actions(&present(&[], &[])).len(), 1);
    }

    #[test]
    fn owned_part_the_routing_dropped_is_unloaded() {
        let mut reconciler = reconciler(Routing::default());
        reconciler.seen(Part::Bus("old".into()), Some(7), Object::Sink(3));
        assert_eq!(
            reconciler.take_actions(&present(&["darkfader.bus.old"], &[])),
            [Action::Unload(7)]
        );
    }

    #[test]
    fn duplicate_module_for_an_owned_part_is_unloaded() {
        let (routing, mix) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        reconciler.seen(Part::Bus(mix.clone()), Some(7), Object::Sink(3));
        reconciler.seen(Part::Bus(mix), Some(8), Object::Sink(4));
        let actions = reconciler.take_actions(&present(&["darkfader.bus.stream-mix"], &[]));
        assert!(actions.contains(&Action::Unload(8)), "{actions:?}");
        assert!(!actions.contains(&Action::Unload(7)), "{actions:?}");
    }

    #[test]
    fn seen_part_reports_whether_this_run_requested_it() {
        let (routing, mix) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        reconciler.take_actions(&present(&[], &[]));
        assert!(reconciler.seen(Part::Bus(mix.clone()), Some(7), Object::Sink(3)));
        reconciler.object_removed(Object::Sink(3));
        assert!(!reconciler.seen(Part::Bus(mix), Some(9), Object::Sink(5)));
    }

    #[test]
    fn settles_once_everything_loaded_is_seen() {
        let (routing, mix) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        let bus_present = present(&["darkfader.bus.stream-mix"], &[]);
        reconciler.take_actions(&present(&[], &[]));
        assert!(!reconciler.settle());
        reconciler.loaded(Part::Bus(mix.clone()), Some(7));
        reconciler.seen(Part::Bus(mix.clone()), Some(7), Object::Sink(3));
        assert_eq!(
            parts(&reconciler.take_actions(&bus_present)),
            [Part::Mic(mix.clone())]
        );
        reconciler.loaded(Part::Mic(mix.clone()), Some(8));
        reconciler.seen(Part::Mic(mix), Some(8), Object::Source(4));
        assert!(!reconciler.settle());
        assert_eq!(reconciler.take_actions(&bus_present), []);
        assert!(reconciler.settle());
        assert!(!reconciler.settle());
    }

    #[test]
    fn module_removal_forgets_what_it_made() {
        let (routing, mix) = mix_with_mic();
        let mut reconciler = reconciler(routing);
        reconciler.seen(Part::Bus(mix.clone()), Some(7), Object::Sink(3));
        reconciler.take_actions(&present(&["darkfader.bus.stream-mix"], &[]));
        reconciler.module_removed(7);
        assert_eq!(
            parts(&reconciler.take_actions(&present(&[], &[]))),
            [Part::Bus(mix)]
        );
    }
}
