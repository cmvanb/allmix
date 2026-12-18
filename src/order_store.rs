//! Keeps the strip order between runs in `$XDG_STATE_HOME/darkfader/order.toml`.

use std::path::PathBuf;

use toml::{Table, Value};

use crate::domain::order::Order;
use crate::domain::view::Section;
use crate::state_file;

const TOPIC: &str = "order";

pub struct Store {
    path: PathBuf,
}

impl Store {
    /// The user's order file, from `$XDG_STATE_HOME` or `$HOME`.
    pub fn locate() -> Option<Store> {
        state_file::locate("order.toml").map(Store::at)
    }

    fn at(path: PathBuf) -> Store {
        Store { path }
    }

    pub fn load(&self) -> Order {
        state_file::read(&self.path, TOPIC).map_or_else(Order::default, |text| parse(&text))
    }

    pub fn save(&self, order: &Order) {
        state_file::write(&self.path, &format(order), TOPIC);
    }
}

fn key(section: Section) -> &'static str {
    match section {
        Section::Outputs => "outputs",
        Section::Playback => "playback",
        Section::Inputs => "inputs",
        Section::Recording => "recording",
    }
}

fn format(order: &Order) -> String {
    let mut file = Table::new();
    for section in Section::ALL {
        let keys = order.keys(section);
        if !keys.is_empty() {
            let keys = keys.iter().cloned().map(Value::String).collect();
            file.insert(key(section).into(), Value::Array(keys));
        }
    }
    file.to_string()
}

fn parse(text: &str) -> Order {
    let mut order = Order::default();
    let file = match text.parse::<Table>() {
        Ok(file) => file,
        Err(err) => {
            warn(format_args!("{}, using the default order", err.message()));
            return order;
        }
    };
    for section in Section::ALL {
        let name = key(section);
        match file.get(name) {
            Some(Value::Array(keys)) => {
                let keys = keys.iter().filter_map(Value::as_str).map(str::to_owned);
                order.set_keys(section, keys.collect());
            }
            Some(_) => warn(format_args!(
                "{name} is not a list, using the default order"
            )),
            None => {}
        }
    }
    order
}

fn warn(message: std::fmt::Arguments) {
    state_file::warn(TOPIC, message);
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use super::*;
    use crate::state_file::tests::scratch_dir;

    #[test]
    fn order_round_trips_through_the_file() -> io::Result<()> {
        let dir = scratch_dir("order-round-trip")?;
        let store = Store::at(dir.join("darkfader").join("order.toml"));
        let mut order = Order::default();
        order.move_onto(Section::Outputs, &["hdmi", "speakers"], "speakers", "hdmi");
        order.move_onto(Section::Recording, &["OBS", "Discord"], "OBS", "Discord");
        store.save(&order);
        assert_eq!(store.load(), order);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn missing_or_unreadable_file_yields_default_order() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(
            Store::at(dir.join("no-such-order.toml")).load(),
            Order::default()
        );
        assert_eq!(Store::at(dir).load(), Order::default());
    }

    #[test]
    fn malformed_file_yields_default_order() {
        assert_eq!(parse("outputs = [\"hdmi\"\nplayback"), Order::default());
        assert_eq!(parse("outputs = 3"), Order::default());
    }
}
