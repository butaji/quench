//! Source watching: each watched file's stamp, and the poll that finds its stable edits.

use super::graph::HmrState;
use sha1::Digest;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The watcher's cadence: polls closer together than this find nothing new.
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// An edit is applied once its file has kept one stamp this long (editors write in steps).
pub(super) const STABLE_INTERVAL: Duration = Duration::from_millis(30);
/// SHA-1's digest size: a content digest tells a rewrite of the same bytes from an edit.
const DIGEST_BYTES: usize = 20;

/// A file's identity and size at one poll; equal metadata means an unchanged file.
#[derive(Clone, PartialEq, Eq)]
struct FileMetadata {
    length: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}

fn file_metadata(path: &Path) -> Option<FileMetadata> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(FileMetadata {
        length: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        identity: {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        },
    })
}

/// A watched file's version: its metadata, and the digest of the bytes it then held.
#[derive(Clone)]
struct FileStamp {
    metadata: FileMetadata,
    digest: [u8; DIGEST_BYTES],
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let bytes = std::fs::read(path).ok()?;
    Some(FileStamp {
        metadata: file_metadata(path)?,
        digest: sha1::Sha1::digest(&bytes).into(),
    })
}

/// A watched file whose metadata moved, waiting to hold still for `STABLE_INTERVAL`.
struct PendingEdit {
    metadata: Option<FileMetadata>,
    since: Instant,
}

/// How a changed file is handled.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WatchRole {
    /// Replaced in place when accepted.
    Source,
    /// Read when a module loads (package scope); any change restarts.
    Metadata,
}

pub(super) struct Watched {
    role: WatchRole,
    stamp: Option<FileStamp>,
    pending: Option<PendingEdit>,
}

/// What a polled edit asks of the process.
pub(crate) enum Update {
    /// Replace these source modules, in order.
    Replace(Vec<PathBuf>),
    /// Metadata changed or a source vanished: only a new process sees it consistently.
    Restart,
}

impl HmrState {
    pub(super) fn watch(&mut self, path: &Path, role: WatchRole) {
        self.watched
            .entry(path.to_path_buf())
            .or_insert_with(|| Watched {
                role,
                stamp: file_stamp(path),
                pending: None,
            });
    }

    /// The edits that held still since the last poll, at most once per `POLL_INTERVAL`.
    /// Metadata is compared each poll; a file is read only once its new metadata is stable.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<Update> {
        if self
            .last_poll
            .is_some_and(|last| now.saturating_duration_since(last) < POLL_INTERVAL)
        {
            return None;
        }
        self.last_poll = Some(now);
        let mut changed = Vec::new();
        let mut restart = false;
        for (path, watched) in &mut self.watched {
            let metadata = file_metadata(path);
            if metadata == watched.stamp.as_ref().map(|stamp| stamp.metadata.clone()) {
                watched.pending = None;
                continue;
            }
            if !held_still(watched, &metadata, now) {
                observe_moved(watched, metadata, now);
                continue;
            }
            let (edited, restarts) = settle(path, watched);
            restart |= restarts;
            if edited {
                changed.push(path.clone());
            }
        }
        if restart {
            return Some(Update::Restart);
        }
        (!changed.is_empty()).then(|| {
            changed.sort();
            Update::Replace(changed)
        })
    }
}

/// Whether `watched`'s pending edit has kept `metadata` for `STABLE_INTERVAL` by `now`.
fn held_still(watched: &Watched, metadata: &Option<FileMetadata>, now: Instant) -> bool {
    watched.pending.as_ref().is_some_and(|pending| {
        pending.metadata == *metadata
            && now.saturating_duration_since(pending.since) >= STABLE_INTERVAL
    })
}

/// Records moved metadata as the pending edit, restarting its stability clock.
fn observe_moved(watched: &mut Watched, metadata: Option<FileMetadata>, now: Instant) {
    if watched
        .pending
        .as_ref()
        .is_none_or(|pending| pending.metadata != metadata)
    {
        watched.pending = Some(PendingEdit {
            metadata,
            since: now,
        });
    }
}

/// Re-stamps a file whose edit held still. Returns whether its content changed, and whether
/// that change restarts the process.
fn settle(path: &Path, watched: &mut Watched) -> (bool, bool) {
    watched.pending = None;
    let stamp = file_stamp(path);
    let edited = match (&watched.stamp, &stamp) {
        (Some(before), Some(after)) => before.digest != after.digest,
        (None, None) => false,
        _ => true,
    };
    let restart = edited && (watched.role == WatchRole::Metadata || stamp.is_none());
    watched.stamp = stamp;
    (edited, restart)
}
