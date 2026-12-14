//! Keeps the strip order between runs in `$XDG_STATE_HOME/darkfader/order.toml`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs, io};

use toml::{Table, Value};

use crate::domain::order::Order;
use crate::domain::view::Section;

pub struct Store {
    path: PathBuf,
}

impl Store {
    /// The user's order file, from `$XDG_STATE_HOME` or `$HOME`.
    pub fn locate() -> Option<Store> {
        path_from(env::var_os("XDG_STATE_HOME"), env::var_os("HOME")).map(Store::at)
    }

    fn at(path: PathBuf) -> Store {
        Store { path }
    }

    pub fn load(&self) -> Order {
        match fs::read_to_string(&self.path) {
            Ok(text) => parse(&text),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Order::default(),
            Err(err) => {
                warn(format_args!("{}: {err}", self.path.display()));
                Order::default()
            }
        }
    }

    /// Writes the order; a failure is logged, since the order in memory stays usable.
    pub fn save(&self, order: &Order) {
        if let Err(err) = self.write(order) {
            warn(format_args!("{}: {err}", self.path.display()));
        }
    }

    /// Replaces the file by rename, so a crash mid-write never leaves half a file.
    fn write(&self, order: &Order) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let staged = self.path.with_extension("toml.new");
        fs::write(&staged, format(order))?;
        fs::rename(&staged, &self.path)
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
    eprintln!("darkfader: order: {message}");
}

fn path_from(xdg_state_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = match xdg_state_home.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(home?).join(".local").join("state"),
    };
    Some(base.join("darkfader").join("order.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_prefers_xdg_state_home() {
        assert_eq!(
            path_from(Some("/xdg".into()), Some("/home/u".into())),
            Some(PathBuf::from("/xdg/darkfader/order.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home_local_state() {
        let expected = Some(PathBuf::from("/home/u/.local/state/darkfader/order.toml"));
        assert_eq!(path_from(None, Some("/home/u".into())), expected);
        assert_eq!(path_from(Some("".into()), Some("/home/u".into())), expected);
        assert_eq!(path_from(None, None), None);
    }

    fn scratch_dir(name: &str) -> io::Result<PathBuf> {
        let dir = env::temp_dir().join(format!("darkfader-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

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
