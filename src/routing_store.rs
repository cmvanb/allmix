//! Keeps buses, sends and app routes between runs in `$XDG_STATE_HOME/darkfader/routing.toml`.

use std::path::PathBuf;

use toml::{Table, Value};

use crate::domain::routing::{AuxSend, Bus, DeviceName, Routing};
use crate::file_stamp::Stamp;
use crate::state_file;

const TOPIC: &str = "routing";

pub struct Store {
    path: PathBuf,
    /// The file as this run last read or wrote it.
    stamp: Option<Stamp>,
}

impl Store {
    /// The user's routing file, from `$XDG_STATE_HOME` or `$HOME`.
    pub fn locate() -> Option<Store> {
        state_file::locate("routing.toml").map(Store::at)
    }

    fn at(path: PathBuf) -> Store {
        Store { path, stamp: None }
    }

    pub fn load(&mut self) -> Routing {
        // Stamp before reading, so a write in between shows up as a change on the next poll.
        self.stamp = Stamp::of(&self.path);
        state_file::read(&self.path, TOPIC).map_or_else(Routing::default, |text| parse(&text))
    }

    pub fn save(&mut self, routing: &Routing) {
        state_file::write(&self.path, &format(routing), TOPIC);
        self.stamp = Stamp::of(&self.path);
    }

    /// The routing as another darkfader left it, when the file changed since the last look.
    pub fn poll(&mut self) -> Option<Routing> {
        (Stamp::of(&self.path) != self.stamp).then(|| self.load())
    }
}

fn format(routing: &Routing) -> String {
    let buses = routing.buses().iter().map(|bus| {
        let mut table = Table::new();
        table.insert("id".into(), Value::String(bus.id.clone()));
        table.insert("label".into(), Value::String(bus.label.clone()));
        table.insert("mic".into(), Value::Boolean(bus.mic));
        Value::Table(table)
    });
    let sends = routing.sends().map(|send| {
        let mut table = Table::new();
        table.insert("from".into(), Value::String(send.from.key()));
        table.insert("to".into(), Value::String(send.to.clone()));
        Value::Table(table)
    });
    let routes = routing
        .routes()
        .iter()
        .map(|(app, bus)| (app.clone(), Value::String(bus.clone())));
    let mut file = Table::new();
    file.insert("bus".into(), Value::Array(buses.collect()));
    file.insert("send".into(), Value::Array(sends.collect()));
    file.insert("routes".into(), Value::Table(routes.collect()));
    file.to_string()
}

/// Reads what it can: malformed entries, and sends that would close a loop, are skipped.
fn parse(text: &str) -> Routing {
    let mut routing = Routing::default();
    let file = match text.parse::<Table>() {
        Ok(file) => file,
        Err(err) => {
            warn(format_args!(
                "{}, starting without buses or sends",
                err.message()
            ));
            return routing;
        }
    };
    for entry in tables(&file, "bus") {
        let bus = bus(entry);
        if !bus.is_some_and(|bus| routing.insert_bus(bus)) {
            warn(format_args!("skipping bus {entry}"));
        }
    }
    for entry in tables(&file, "send") {
        let send = send(entry);
        if !send.is_some_and(|send| routing.add_send(send)) {
            warn(format_args!("skipping send {entry}"));
        }
    }
    if let Some(Value::Table(routes)) = file.get("routes") {
        for (app, bus) in routes {
            routing.route(app, bus.as_str());
        }
    }
    routing
}

fn tables<'a>(file: &'a Table, key: &str) -> impl Iterator<Item = &'a Table> {
    let entries = match file.get(key) {
        Some(Value::Array(entries)) => entries.as_slice(),
        _ => &[],
    };
    entries.iter().filter_map(Value::as_table)
}

fn bus(entry: &Table) -> Option<Bus> {
    Some(Bus {
        id: entry.get("id")?.as_str()?.to_owned(),
        label: entry.get("label")?.as_str()?.to_owned(),
        mic: entry.get("mic").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn send(entry: &Table) -> Option<AuxSend> {
    let from = DeviceName::parse(entry.get("from")?.as_str()?)?;
    let to = entry.get("to")?.as_str()?;
    (!to.is_empty()).then(|| AuxSend::new(from, to))
}

fn warn(message: std::fmt::Arguments) {
    state_file::warn(TOPIC, message);
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use super::*;
    use crate::state_file::tests::scratch_dir;

    fn sample() -> Routing {
        let mut routing = Routing::default();
        let spotify = routing.split("Spotify", "alsa_output.headset");
        let mix = routing.add_bus("Stream Mix");
        routing.set_mic(&mix, true);
        let sink = |id: &str| routing.bus(id).map(Bus::sink).unwrap_or_default();
        let (spotify, mix) = (sink(&spotify), sink(&mix));
        routing.add_send(AuxSend::new(DeviceName::output(spotify), mix.clone()));
        routing.add_send(AuxSend::new(DeviceName::input("alsa_input.mic"), mix));
        routing
    }

    #[test]
    fn routing_round_trips_through_the_file() -> io::Result<()> {
        let dir = scratch_dir("routing-round-trip")?;
        let mut store = Store::at(dir.join("darkfader").join("routing.toml"));
        let routing = sample();
        assert_eq!(routing.sends().count(), 3);
        store.save(&routing);
        assert_eq!(store.load(), routing);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn poll_sees_another_writer_but_not_its_own() -> io::Result<()> {
        let dir = scratch_dir("routing-poll")?;
        let path = dir.join("darkfader").join("routing.toml");
        let (mut mine, mut theirs) = (Store::at(path.clone()), Store::at(path));
        mine.load();
        mine.save(&Routing::default());
        assert_eq!(mine.poll(), None);
        theirs.save(&sample());
        assert_eq!(mine.poll(), Some(sample()));
        assert_eq!(mine.poll(), None);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn missing_file_yields_no_routing() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            Store::at(dir.join("no-such-routing.toml")).load(),
            Routing::default()
        );
    }

    #[test]
    fn malformed_entries_are_skipped_and_the_rest_applies() {
        let routing = parse(
            r#"
            bus = [
                { id = "mix", label = "Mix" },
                { id = "Bad Id", label = "Bad" },
                { label = "No id" },
            ]
            send = [
                { from = "input:alsa_input.mic", to = "darkfader.bus.mix" },
                { from = "speaker:x", to = "y" },
                { from = "output:darkfader.bus.mix", to = "darkfader.bus.mix" },
            ]
            [routes]
            Spotify = "mix"
            Firefox = "gone"
            "#,
        );
        let ids: Vec<&str> = routing.buses().iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["mix"]);
        assert_eq!(routing.sends().count(), 1);
        assert_eq!(routing.routes().len(), 1);
    }

    #[test]
    fn unreadable_text_yields_no_routing() {
        assert_eq!(parse("bus = [ {"), Routing::default());
    }
}
