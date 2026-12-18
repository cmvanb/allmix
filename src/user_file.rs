//! darkfader's files in the user's config and state directories.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

/// The config file `name`, from `$XDG_CONFIG_HOME` or `$HOME`.
pub fn config(name: &str) -> Option<PathBuf> {
    path_from(
        env::var_os("XDG_CONFIG_HOME"),
        env::var_os("HOME"),
        ".config",
        name,
    )
}

/// The state file `name`, from `$XDG_STATE_HOME` or `$HOME`.
pub fn state(name: &str) -> Option<PathBuf> {
    path_from(
        env::var_os("XDG_STATE_HOME"),
        env::var_os("HOME"),
        ".local/state",
        name,
    )
}

/// The file's text. `None` when it is missing or unreadable, and `topic` logs the latter.
pub fn read(path: &Path, topic: &str) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => {
            warn(topic, format_args!("{}: {err}", path.display()));
            None
        }
    }
}

/// Replaces the file by rename, so a crash mid-write never leaves half a file. A failure is
/// logged, since the state in memory stays usable.
pub fn write(path: &Path, text: &str, topic: &str) {
    if let Err(err) = replace(path, text) {
        warn(topic, format_args!("{}: {err}", path.display()));
    }
}

fn replace(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let staged = path.with_extension("toml.new");
    fs::write(&staged, text)?;
    fs::rename(&staged, path)
}

pub fn warn(topic: &str, message: std::fmt::Arguments) {
    eprintln!("darkfader: {topic}: {message}");
}

/// `name` under the XDG directory `xdg`, or under `home_dir` in `$HOME` when `xdg` is unset.
fn path_from(
    xdg: Option<OsString>,
    home: Option<OsString>,
    home_dir: &str,
    name: &str,
) -> Option<PathBuf> {
    let base = match xdg.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(home?).join(home_dir),
    };
    Some(base.join("darkfader").join(name))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn path_prefers_the_xdg_directory() {
        assert_eq!(
            path_from(
                Some("/xdg".into()),
                Some("/home/u".into()),
                ".local/state",
                "order.toml"
            ),
            Some(PathBuf::from("/xdg/darkfader/order.toml"))
        );
    }

    #[test]
    fn path_falls_back_to_home() {
        let expected = Some(PathBuf::from("/home/u/.local/state/darkfader/order.toml"));
        let path = |xdg: Option<&str>, home: Option<&str>| {
            path_from(
                xdg.map(Into::into),
                home.map(Into::into),
                ".local/state",
                "order.toml",
            )
        };
        assert_eq!(path(None, Some("/home/u")), expected);
        assert_eq!(path(Some(""), Some("/home/u")), expected);
        assert_eq!(path(None, None), None);
    }

    /// An empty directory of its own for one test.
    pub fn scratch_dir(name: &str) -> io::Result<PathBuf> {
        let dir = env::temp_dir().join(format!("darkfader-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn written_text_reads_back() -> io::Result<()> {
        let dir = scratch_dir("state-file")?;
        let path = dir.join("darkfader").join("x.toml");
        write(&path, "a = 1\n", "test");
        assert_eq!(read(&path, "test").as_deref(), Some("a = 1\n"));
        fs::remove_dir_all(dir)
    }

    #[test]
    fn missing_or_unreadable_file_reads_as_none() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(read(&dir.join("no-such-file.toml"), "test"), None);
        assert_eq!(read(&dir, "test"), None);
    }
}
