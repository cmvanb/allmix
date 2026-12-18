//! The user's own patching: buses, sends between devices, and the bus each app plays into.
//! Everything is kept by device name, which survives server restarts; the backend makes the
//! server match it.

const BUS_PREFIX: &str = "darkfader.bus.";
const MIC_PREFIX: &str = "darkfader.mic.";
const DEFAULT_LABEL: &str = "Bus";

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
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Routing {
    buses: Vec<Bus>,
}

impl Routing {
    pub fn buses(&self) -> &[Bus] {
        &self.buses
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

    pub fn remove_bus(&mut self, id: &str) {
        self.buses.retain(|b| b.id != id);
    }

    pub fn set_mic(&mut self, id: &str, on: bool) {
        if let Some(bus) = self.buses.iter_mut().find(|b| b.id == id) {
            bus.mic = on;
        }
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
}
