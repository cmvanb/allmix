//! User configuration: fonts, console colors, and fader feedback, read from TOML.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::SystemTime;
use std::{env, fs, io};

use gpui::{Hsla, rgb, rgba};
use serde::de::DeserializeOwned;
use toml::{Table, Value};

use crate::domain::model::Sound;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub font: Fonts,
    pub colors: Colors,
    pub feedback: Feedback,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Empty selects the system UI font.
    pub family: String,
    pub mono: String,
}

impl Default for Fonts {
    fn default() -> Self {
        Fonts {
            family: String::new(),
            mono: "DejaVu Sans Mono".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feedback {
    pub enabled: bool,
    pub sound: Sound,
}

impl Default for Feedback {
    fn default() -> Self {
        Feedback {
            enabled: true,
            sound: Sound::Builtin,
        }
    }
}

/// Declares the color roles once: struct field, TOML key, and built-in default.
macro_rules! colors {
    ($($key:ident = $hex:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Colors {
            $(pub $key: Hsla,)*
        }

        impl Default for Colors {
            fn default() -> Self {
                Colors {
                    $($key: rgb($hex).into(),)*
                }
            }
        }

        impl Colors {
            #[cfg(test)]
            fn filled(color: Hsla) -> Self {
                Colors {
                    $($key: color,)*
                }
            }

            fn apply(&mut self, section: &Section) {
                $(
                    if let Some(color) = section.color(stringify!($key)) {
                        self.$key = color;
                    }
                )*
            }
        }
    };
}

colors! {
    background = 0x232836,
    bar = 0x30384b,
    panel = 0x293041,
    panel_edge = 0x3c4861,
    recess = 0x01080f,
    popover = 0x30384b,
    button = 0x364056,
    hover = 0x3c4861,
    shadow = 0x01080f,
    text = 0xe5ccbc,
    text_dim = 0xccaa99,
    text_faint = 0x93776e,
    lcd = 0x62ddc5,
    outputs = 0x3580e4,
    playback = 0x67da52,
    inputs = 0xffa321,
    recording = 0xb566ea,
    configuration = 0x3fd5b9,
    mute = 0xff2220,
    default = 0x7ce35b,
    meter_low = 0x67da52,
    meter_mid = 0xffdd3f,
    meter_high = 0xff2220,
    fader_cap = 0xadbcd2,
    knob = 0x42506c,
}

/// The config the UI renders with. Process-wide so the paint code, which mostly has no `App`
/// at hand, reads it through plain `theme::*` calls.
static ACTIVE: LazyLock<RwLock<Arc<Config>>> = LazyLock::new(RwLock::default);

pub fn active() -> Arc<Config> {
    ACTIVE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

pub fn set_active(config: Config) {
    *ACTIVE.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(config);
}

/// Where the config file lives, from `$XDG_CONFIG_HOME` or `$HOME`.
pub fn path() -> Option<PathBuf> {
    path_from(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
}

fn path_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = match xdg_config_home.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(home?).join(".config"),
    };
    Some(base.join("darkfader").join("config.toml"))
}

/// Follows the config file by polling its metadata, so it sees creation, deletion, and
/// replacement by rename alike.
pub struct Watch {
    path: PathBuf,
    stamp: Option<Stamp>,
}

/// Inode and size catch a rename or rewrite landing within the clock's resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: Option<SystemTime>,
    inode: u64,
    len: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Stamp> {
        let meta = fs::metadata(path).ok()?;
        Some(Stamp {
            modified: meta.modified().ok(),
            inode: meta.ino(),
            len: meta.len(),
        })
    }
}

impl Watch {
    /// Loads the file and starts following it.
    pub fn start(path: PathBuf) -> (Watch, Config) {
        // Stamp before reading, so a write in between shows up as a change on the next poll.
        let stamp = Stamp::of(&path);
        let config = load(&path);
        (Watch { path, stamp }, config)
    }

    /// The reloaded config when the file changed since the last look.
    pub fn poll(&mut self) -> Option<Config> {
        let stamp = Stamp::of(&self.path);
        if stamp == self.stamp {
            return None;
        }
        self.stamp = stamp;
        Some(load(&self.path))
    }
}

/// Reads the config file; a missing file means defaults.
fn load(path: &Path) -> Config {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Config::default(),
        Err(err) => {
            warn(format_args!("{}: {err}", path.display()));
            Config::default()
        }
    }
}

/// Reads a config file's text. Invalid values keep their defaults.
pub fn parse(text: &str) -> Config {
    let mut config = Config::default();
    let file = match text.parse::<Table>() {
        Ok(file) => file,
        Err(err) => {
            let before = err.span().and_then(|span| text.get(..span.start));
            let line = before.unwrap_or_default().matches('\n').count() + 1;
            warn(format_args!(
                "line {line}: {}, using defaults",
                err.message()
            ));
            return config;
        }
    };
    let font = Section::of(&file, "font");
    let colors = Section::of(&file, "colors");
    let feedback = Section::of(&file, "feedback");
    if let Some(family) = font.get("family") {
        config.font.family = family;
    }
    if let Some(mono) = font.get("mono") {
        config.font.mono = mono;
    }
    config.colors.apply(&colors);
    if let Some(enabled) = feedback.get("enabled") {
        config.feedback.enabled = enabled;
    }
    if let Some(sound) = feedback.get::<String>("sound") {
        config.feedback.sound = if sound.is_empty() {
            Sound::Builtin
        } else {
            Sound::Event(sound)
        };
    }
    config
}

fn warn(message: std::fmt::Arguments) {
    eprintln!("darkfader: config: {message}");
}

/// One `[section]` of the file; lookups log and skip values of the wrong shape.
struct Section<'a> {
    name: &'static str,
    table: Option<&'a Table>,
}

impl<'a> Section<'a> {
    fn of(file: &'a Table, name: &'static str) -> Self {
        let table = match file.get(name) {
            Some(Value::Table(table)) => Some(table),
            Some(_) => {
                warn(format_args!("[{name}] is not a table, using defaults"));
                None
            }
            None => None,
        };
        Section { name, table }
    }

    fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let value = self.table?.get(key)?;
        match value.clone().try_into() {
            Ok(value) => Some(value),
            Err(err) => {
                let name = self.name;
                warn(format_args!(
                    "{name}.{key}: {}, using default",
                    err.message()
                ));
                None
            }
        }
    }

    fn color(&self, key: &str) -> Option<Hsla> {
        let text: String = self.get(key)?;
        let color = hex(&text);
        if color.is_none() {
            let name = self.name;
            warn(format_args!(
                "{name}.{key}: {text:?} is not #rrggbb or #rrggbbaa, using default"
            ));
        }
        color
    }
}

/// Parses `#rrggbb` or `#rrggbbaa`.
pub fn hex(text: &str) -> Option<Hsla> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(rgb(value).into()),
        8 => Some(rgba(value).into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_file_documents_the_defaults() {
        let example = include_str!("../config.example.toml");
        assert_eq!(parse(example), Config::default());
    }

    #[test]
    fn every_documented_color_is_read() {
        let example = include_str!("../config.example.toml");
        let recolored: String = example
            .lines()
            .map(|line| match line.split_once("= \"#") {
                Some((key, _)) => format!("{key}= \"#123456\"\n"),
                None => format!("{line}\n"),
            })
            .collect();
        assert_eq!(
            parse(&recolored).colors,
            Colors::filled(rgb(0x123456).into())
        );
    }

    #[test]
    fn invalid_values_keep_their_defaults_and_the_rest_applies() {
        let config = parse(
            r##"
            unknown = 1

            [font]
            mono = 12

            [colors]
            panel = "#zzzzzz"
            bar = 0x1d1e22
            text = "#ffffff"
            sparkle = "#ffffff"

            [feedback]
            enabled = "yes"
            sound = "bell"
            "##,
        );
        let mut expected = Config::default();
        expected.colors.text = rgb(0xffffff).into();
        expected.feedback.sound = Sound::Event("bell".into());
        assert_eq!(config, expected);
    }

    #[test]
    fn unparseable_file_yields_defaults() {
        assert_eq!(parse("[colors\npanel = "), Config::default());
        assert_eq!(parse("colors = 3"), Config::default());
    }

    #[test]
    fn partial_file_overrides_only_its_keys() {
        let config = parse(
            r##"
            [font]
            family = "DejaVu Serif"

            [colors]
            panel = "#ffffff"
            mute = "#00ff0080"

            [feedback]
            enabled = false
            "##,
        );
        let mut expected = Config::default();
        expected.font.family = "DejaVu Serif".into();
        expected.colors.panel = rgb(0xffffff).into();
        expected.colors.mute = rgba(0x00ff0080).into();
        expected.feedback.enabled = false;
        assert_eq!(config, expected);
    }

    #[test]
    fn feedback_without_a_sound_plays_the_builtin_sound() {
        let config = parse("[feedback]\nenabled = true\n");
        assert_eq!(config.feedback.sound, Sound::Builtin);
    }

    #[test]
    fn empty_sound_selects_the_builtin_sound() {
        let config = parse("[feedback]\nsound = \"\"\n");
        assert_eq!(config.feedback.sound, Sound::Builtin);
    }

    #[test]
    fn path_prefers_xdg_config_home() {
        assert_eq!(
            path_from(Some("/xdg".into()), Some("/home/u".into())),
            Some(PathBuf::from("/xdg/darkfader/config.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home_config() {
        let expected = Some(PathBuf::from("/home/u/.config/darkfader/config.toml"));
        assert_eq!(path_from(None, Some("/home/u".into())), expected);
        assert_eq!(path_from(Some("".into()), Some("/home/u".into())), expected);
        assert_eq!(path_from(None, None), None);
    }

    #[test]
    fn missing_or_unreadable_file_yields_defaults() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(load(&dir.join("no-such-config.toml")), Config::default());
        assert_eq!(load(dir), Config::default());
    }

    fn scratch_dir(name: &str) -> io::Result<PathBuf> {
        let dir = env::temp_dir().join(format!("darkfader-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn white_panel() -> Config {
        let mut config = Config::default();
        config.colors.panel = rgb(0xffffff).into();
        config
    }

    #[test]
    fn watch_follows_creation_and_removal() -> io::Result<()> {
        let dir = scratch_dir("create")?;
        let path = dir.join("config.toml");
        let (mut watch, config) = Watch::start(path.clone());
        assert_eq!(config, Config::default());
        assert_eq!(watch.poll(), None);

        fs::write(&path, "[colors]\npanel = \"#ffffff\"\n")?;
        assert_eq!(watch.poll(), Some(white_panel()));
        assert_eq!(watch.poll(), None);

        fs::remove_file(&path)?;
        assert_eq!(watch.poll(), Some(Config::default()));
        fs::remove_dir_all(dir)
    }

    #[test]
    fn watch_follows_replacement_by_rename() -> io::Result<()> {
        let dir = scratch_dir("rename")?;
        let path = dir.join("config.toml");
        fs::write(&path, "[colors]\npanel = \"#ffffff\"\n")?;
        let (mut watch, config) = Watch::start(path.clone());
        assert_eq!(config, white_panel());

        let staged = dir.join("config.toml.new");
        fs::write(&staged, "[colors]\npanel = \"#000000\"\n")?;
        fs::rename(&staged, &path)?;
        let mut expected = Config::default();
        expected.colors.panel = rgb(0x000000).into();
        assert_eq!(watch.poll(), Some(expected));
        fs::remove_dir_all(dir)
    }

    #[test]
    fn hex_accepts_rgb_and_rgba() {
        assert_eq!(hex("#3d8bff"), Some(rgb(0x3d8bff).into()));
        assert_eq!(hex("#3D8BFF"), Some(rgb(0x3d8bff).into()));
        assert_eq!(hex("#3d8bff80"), Some(rgba(0x3d8bff80).into()));
    }

    #[test]
    fn hex_rejects_malformed_input() {
        for bad in [
            "", "#", "3d8bff", "#3d8bf", "#3d8bfff", "#3d8bzz", "#+d8bff", "# 3d8bff",
        ] {
            assert_eq!(hex(bad), None, "{bad:?}");
        }
    }
}
