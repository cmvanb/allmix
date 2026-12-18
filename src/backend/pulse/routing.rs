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

/// The devices on the server, by name.
#[derive(Debug, Default)]
pub struct Present {
    pub sinks: HashSet<String>,
    /// Each output's monitor source, by output.
    pub monitors: HashMap<String, String>,
    pub sources: HashSet<String>,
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
}
