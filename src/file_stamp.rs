//! Notices a file's creation, deletion, rewrite and replacement by rename, from its metadata.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

/// Inode and size catch a rename or rewrite landing within the clock's resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    modified: Option<SystemTime>,
    inode: u64,
    len: u64,
}

impl Stamp {
    /// `None` while the file is missing.
    pub fn of(path: &Path) -> Option<Stamp> {
        let meta = fs::metadata(path).ok()?;
        Some(Stamp {
            modified: meta.modified().ok(),
            inode: meta.ino(),
            len: meta.len(),
        })
    }
}
