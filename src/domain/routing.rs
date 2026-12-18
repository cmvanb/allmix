//! The user's own patching: buses, sends between devices, and the bus each app plays into.
//! Everything is kept by device name, which survives server restarts; the backend makes the
//! server match it.

use std::collections::{BTreeMap, BTreeSet};

use super::model::Direction;

const BUS_PREFIX: &str = "darkfader.bus.";
const MIC_PREFIX: &str = "darkfader.mic.";
const DEFAULT_LABEL: &str = "Bus";

/// A device by name; indexes change whenever the server restarts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceName {
    pub direction: Direction,
    pub name: String,
}

impl DeviceName {
    pub fn output(name: impl Into<String>) -> DeviceName {
        DeviceName {
            direction: Direction::Output,
            name: name.into(),
        }
    }

    pub fn input(name: impl Into<String>) -> DeviceName {
        DeviceName {
            direction: Direction::Input,
            name: name.into(),
        }
    }

    /// `output:<name>` or `input:<name>`, as files and stream properties store it.
    pub fn key(&self) -> String {
        let direction = match self.direction {
            Direction::Output => "output",
            Direction::Input => "input",
        };
        format!("{direction}:{}", self.name)
    }

    pub fn parse(key: &str) -> Option<DeviceName> {
        let (direction, name) = key.split_once(':')?;
        if name.is_empty() {
            return None;
        }
        match direction {
            "output" => Some(DeviceName::output(name)),
            "input" => Some(DeviceName::input(name)),
            _ => None,
        }
    }
}

/// A virtual output darkfader creates: apps play into it, and sends carry its mix on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bus {
    /// Unique, and safe inside device names.
    pub id: String,
    pub label: String,
    /// Also offers the mix as an input, for apps that record only from microphones.
    pub mic: bool,
}

impl Bus {
    /// The name of the output the bus is.
    pub fn sink(&self) -> String {
        format!("{BUS_PREFIX}{}", self.id)
    }

    /// The name of the input that offers the bus's mix.
    pub fn mic_source(&self) -> String {
        format!("{MIC_PREFIX}{}", self.id)
    }

    fn node(&self) -> DeviceName {
        DeviceName::output(self.sink())
    }
}

/// Copies what a device plays or records to an output, at a level of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AuxSend {
    pub from: DeviceName,
    /// The output's name.
    pub to: String,
}

impl AuxSend {
    pub fn new(from: DeviceName, to: impl Into<String>) -> AuxSend {
        AuxSend {
            from,
            to: to.into(),
        }
    }

    /// The media name of the stream that carries the send.
    pub fn media_name(&self) -> String {
        format!("Send from {} to {}", self.from.name, self.to)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Routing {
    buses: Vec<Bus>,
    sends: BTreeSet<AuxSend>,
    /// The bus each app plays into, by app name.
    routes: BTreeMap<String, String>,
}

impl Routing {
    pub fn buses(&self) -> &[Bus] {
        &self.buses
    }

    pub fn sends(&self) -> impl Iterator<Item = &AuxSend> {
        self.sends.iter()
    }

    pub fn routes(&self) -> &BTreeMap<String, String> {
        &self.routes
    }

    pub fn bus(&self, id: &str) -> Option<&Bus> {
        self.buses.iter().find(|b| b.id == id)
    }

    /// The bus that is the output named `sink`.
    pub fn bus_of_sink(&self, sink: &str) -> Option<&Bus> {
        self.buses.iter().find(|b| b.sink() == sink)
    }

    /// Adds a bus labelled `label` and returns its id.
    pub fn add_bus(&mut self, label: &str) -> String {
        let label = match label.trim() {
            "" => DEFAULT_LABEL,
            trimmed => trimmed,
        };
        let id = self.unused_id(&slug(label));
        self.buses.push(Bus {
            id: id.clone(),
            label: label.to_owned(),
            mic: false,
        });
        id
    }

    /// Takes a bus as stored; `false` when its id is invalid or taken.
    pub fn insert_bus(&mut self, bus: Bus) -> bool {
        let fits = is_id(&bus.id) && self.bus(&bus.id).is_none();
        if fits {
            self.buses.push(bus);
        }
        fits
    }

    /// Removes the bus with every send and route that involves it.
    pub fn remove_bus(&mut self, id: &str) {
        let Some(bus) = self.bus(id).cloned() else {
            return;
        };
        let (sink, mic) = (bus.node(), DeviceName::input(bus.mic_source()));
        self.buses.retain(|b| b.id != id);
        self.sends
            .retain(|s| s.from != sink && s.from != mic && s.to != sink.name);
        self.routes.retain(|_, bus| bus != id);
    }

    pub fn set_mic(&mut self, id: &str, on: bool) {
        let Some(bus) = self.buses.iter_mut().find(|b| b.id == id) else {
            return;
        };
        bus.mic = on;
        if !on {
            let mic = DeviceName::input(bus.mic_source());
            self.sends.retain(|s| s.from != mic);
        }
    }

    pub fn has_send(&self, send: &AuxSend) -> bool {
        self.sends.contains(send)
    }

    /// Whether `send` can join without closing a loop, which would feed back on itself.
    pub fn allows(&self, send: &AuxSend) -> bool {
        let to = DeviceName::output(send.to.clone());
        send.from != to && !self.reaches(&to, &send.from)
    }

    /// Adds `send` unless it would close a loop; returns whether it is in place.
    pub fn add_send(&mut self, send: AuxSend) -> bool {
        if self.has_send(&send) {
            return true;
        }
        let allowed = self.allows(&send);
        if allowed {
            self.sends.insert(send);
        }
        allowed
    }

    pub fn remove_send(&mut self, send: &AuxSend) {
        self.sends.remove(send);
    }

    /// Points `send` at output `to`; keeps it as it is when that would close a loop, or when
    /// its source already sends to `to`.
    pub fn retarget(&mut self, send: &AuxSend, to: &str) {
        let moved = AuxSend::new(send.from.clone(), to);
        if !self.has_send(send) || self.has_send(&moved) {
            return;
        }
        self.sends.remove(send);
        if !self.add_send(moved) {
            self.sends.insert(send.clone());
        }
    }

    /// Records the bus `app` plays into, or that it plays into none.
    pub fn route(&mut self, app: &str, bus: Option<&str>) {
        match bus.filter(|id| self.bus(id).is_some()) {
            Some(id) => self.routes.insert(app.to_owned(), id.to_owned()),
            None => self.routes.remove(app),
        };
    }

    /// Gives `app` a bus of its own that sends on to `output`, where the app played before,
    /// so other sends can take the app elsewhere at other levels. Returns the bus id.
    pub fn split(&mut self, app: &str, output: &str) -> String {
        let id = self.add_bus(app);
        if let Some(bus) = self.bus(&id).map(Bus::node) {
            self.add_send(AuxSend::new(bus, output));
        }
        self.route(app, Some(&id));
        id
    }

    /// Whether audio at `start` flows on to `target` through sends and bus inputs.
    fn reaches(&self, start: &DeviceName, target: &DeviceName) -> bool {
        let mut seen = BTreeSet::new();
        let mut queue = vec![start.clone()];
        while let Some(node) = queue.pop() {
            if &node == target {
                return true;
            }
            if seen.insert(node.clone()) {
                queue.extend(self.downstream(&node));
            }
        }
        false
    }

    fn downstream(&self, node: &DeviceName) -> Vec<DeviceName> {
        let sends = self
            .sends
            .iter()
            .filter(|s| &s.from == node)
            .map(|s| DeviceName::output(s.to.clone()));
        let mic = (node.direction == Direction::Output)
            .then(|| self.bus_of_sink(&node.name))
            .flatten()
            .filter(|b| b.mic)
            .map(|b| DeviceName::input(b.mic_source()));
        sends.chain(mic).collect()
    }

    fn unused_id(&self, base: &str) -> String {
        let mut id = base.to_owned();
        let mut n = 2;
        while self.bus(&id).is_some() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }
}

/// A lowercase ASCII id for `label`: letters and digits, other runs become one dash.
fn slug(label: &str) -> String {
    let mut slug = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        DEFAULT_LABEL.to_ascii_lowercase()
    } else {
        slug.to_owned()
    }
}

fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADSET: &str = "alsa_output.headset";
    const HDMI: &str = "alsa_output.hdmi";
    const MIC: &str = "alsa_input.mic";

    fn send(from: DeviceName, to: &str) -> AuxSend {
        AuxSend::new(from, to)
    }

    fn bus_node(routing: &Routing, id: &str) -> DeviceName {
        routing
            .bus(id)
            .map(Bus::node)
            .unwrap_or_else(|| DeviceName::output(""))
    }

    #[test]
    fn device_name_round_trips_through_its_key() {
        for name in [DeviceName::output("a.b:c"), DeviceName::input("mic")] {
            assert_eq!(DeviceName::parse(&name.key()), Some(name));
        }
    }

    #[test]
    fn malformed_device_keys_are_rejected() {
        for key in ["mic", "speaker:x", "output:", ""] {
            assert_eq!(DeviceName::parse(key), None, "{key}");
        }
    }

    #[test]
    fn bus_id_comes_from_its_label() {
        let mut routing = Routing::default();
        assert_eq!(routing.add_bus("  Stream Mix! "), "stream-mix");
        assert_eq!(
            routing.bus("stream-mix").map(|b| b.label.as_str()),
            Some("Stream Mix!")
        );
    }

    #[test]
    fn bus_ids_stay_unique() {
        let mut routing = Routing::default();
        let ids: Vec<String> = ["Spotify", "spotify", "SPOTIFY"]
            .iter()
            .map(|label| routing.add_bus(label))
            .collect();
        assert_eq!(ids, ["spotify", "spotify-2", "spotify-3"]);
    }

    #[test]
    fn unnamed_or_non_ascii_bus_gets_a_generic_id() {
        let mut routing = Routing::default();
        assert_eq!(routing.add_bus(""), "bus");
        assert_eq!(routing.add_bus("Музыка"), "bus-2");
        assert_eq!(routing.bus("bus").map(|b| b.label.as_str()), Some("Bus"));
    }

    #[test]
    fn bus_devices_are_named_by_id() {
        let mut routing = Routing::default();
        let id = routing.add_bus("Spotify");
        let bus = routing.bus(&id).cloned();
        assert_eq!(
            bus.as_ref().map(Bus::sink).as_deref(),
            Some("darkfader.bus.spotify")
        );
        assert_eq!(
            bus.as_ref().map(Bus::mic_source).as_deref(),
            Some("darkfader.mic.spotify")
        );
        assert_eq!(routing.bus_of_sink("darkfader.bus.spotify"), bus.as_ref());
    }

    #[test]
    fn stored_bus_with_invalid_or_taken_id_is_refused() {
        let mut routing = Routing::default();
        let bus = |id: &str| Bus {
            id: id.into(),
            label: "X".into(),
            mic: false,
        };
        assert!(routing.insert_bus(bus("mix")));
        assert!(!routing.insert_bus(bus("mix")));
        assert!(!routing.insert_bus(bus("Mix Two")));
        assert!(!routing.insert_bus(bus("")));
        assert_eq!(routing.buses().len(), 1);
    }

    #[test]
    fn send_to_itself_is_refused() {
        let mut routing = Routing::default();
        assert!(!routing.add_send(send(DeviceName::output(HDMI), HDMI)));
    }

    #[test]
    fn send_that_closes_a_loop_is_refused() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        let mix_node = bus_node(&routing, &mix);
        assert!(routing.add_send(send(DeviceName::output(HEADSET), &mix_node.name)));
        assert!(!routing.add_send(send(mix_node, HEADSET)));
    }

    #[test]
    fn loop_through_a_bus_mic_is_refused() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        routing.set_mic(&mix, true);
        let mic = routing.bus(&mix).map(Bus::mic_source).unwrap_or_default();
        let sink = bus_node(&routing, &mix).name;
        assert!(!routing.allows(&send(DeviceName::input(mic), &sink)));
    }

    #[test]
    fn parallel_sends_are_no_loop() {
        let mut routing = Routing::default();
        let music = routing.add_bus("Music");
        let music = bus_node(&routing, &music);
        assert!(routing.add_send(send(music.clone(), HEADSET)));
        assert!(routing.add_send(send(music, HDMI)));
        assert!(routing.add_send(send(DeviceName::input(MIC), HDMI)));
    }

    #[test]
    fn removing_a_bus_drops_its_sends_and_routes() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        routing.set_mic(&mix, true);
        let node = bus_node(&routing, &mix);
        let mic = DeviceName::input(routing.bus(&mix).map(Bus::mic_source).unwrap_or_default());
        routing.add_send(send(node.clone(), HEADSET));
        routing.add_send(send(DeviceName::input(MIC), &node.name));
        routing.add_send(send(mic, HDMI));
        routing.add_send(send(DeviceName::input(MIC), HDMI));
        routing.route("Spotify", Some(&mix));
        routing.remove_bus(&mix);
        assert!(routing.buses().is_empty());
        assert_eq!(
            routing.sends().cloned().collect::<Vec<_>>(),
            [send(DeviceName::input(MIC), HDMI)]
        );
        assert!(routing.routes().is_empty());
    }

    #[test]
    fn turning_a_bus_mic_off_drops_sends_from_it() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        routing.set_mic(&mix, true);
        let mic = DeviceName::input(routing.bus(&mix).map(Bus::mic_source).unwrap_or_default());
        routing.add_send(send(mic, HDMI));
        routing.set_mic(&mix, false);
        assert_eq!(routing.sends().count(), 0);
    }

    #[test]
    fn retarget_moves_a_send_to_another_output() {
        let mut routing = Routing::default();
        let original = send(DeviceName::input(MIC), HEADSET);
        routing.add_send(original.clone());
        routing.retarget(&original, HDMI);
        assert_eq!(
            routing.sends().cloned().collect::<Vec<_>>(),
            [send(DeviceName::input(MIC), HDMI)]
        );
    }

    #[test]
    fn retarget_that_would_loop_keeps_the_send() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        let node = bus_node(&routing, &mix);
        routing.add_send(send(DeviceName::output(HEADSET), &node.name));
        let original = send(node.clone(), HDMI);
        routing.add_send(original.clone());
        routing.retarget(&original, HEADSET);
        assert!(routing.has_send(&original));
        assert!(!routing.has_send(&send(node, HEADSET)));
    }

    #[test]
    fn retarget_onto_an_existing_send_keeps_both() {
        let mut routing = Routing::default();
        let to_headset = send(DeviceName::input(MIC), HEADSET);
        let to_hdmi = send(DeviceName::input(MIC), HDMI);
        routing.add_send(to_headset.clone());
        routing.add_send(to_hdmi.clone());
        routing.retarget(&to_hdmi, HEADSET);
        assert_eq!(
            routing.sends().cloned().collect::<Vec<_>>(),
            [to_hdmi, to_headset]
        );
    }

    #[test]
    fn route_to_an_unknown_bus_clears_the_route() {
        let mut routing = Routing::default();
        let mix = routing.add_bus("Mix");
        routing.route("Spotify", Some(&mix));
        routing.route("Spotify", Some("nope"));
        assert!(routing.routes().is_empty());
    }

    #[test]
    fn split_gives_an_app_its_own_bus_that_sends_where_it_played() {
        let mut routing = Routing::default();
        let id = routing.split("Spotify", HEADSET);
        let node = bus_node(&routing, &id);
        assert_eq!(routing.bus(&id).map(|b| b.label.as_str()), Some("Spotify"));
        assert!(routing.has_send(&send(node, HEADSET)));
        assert_eq!(routing.routes().get("Spotify"), Some(&id));
    }
}
