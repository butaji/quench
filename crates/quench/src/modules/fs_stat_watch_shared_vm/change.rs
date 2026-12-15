//! The stat poll of a due watcher: rearm it, compare the file's stat with the last poll's,
//! and emit `change` on the watcher when the file changed.

use super::{Active, PollState, State};
use crate::modules::js::{get, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};
use std::time::Instant;

/// A change to report: the watcher, whether its stats are BigInt, and the file's stat before
/// and after the poll (`None` where the file was missing).
struct Change {
    watcher: RootId,
    bigint: bool,
    current: Option<std::fs::Metadata>,
    previous: Option<std::fs::Metadata>,
}

/// The first watcher whose poll is due at `now`.
pub(super) fn due_watcher(watch: &State, now: Instant) -> Option<usize> {
    watch.watchers.iter().position(|entry| {
        entry
            .active
            .as_ref()
            .is_some_and(|active| active.due <= now)
    })
}

pub(crate) fn dispatch(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let now = Instant::now();
    let Some(index) = due_watcher(&shared.borrow().modules.fs_stat_watch, now) else {
        return Ok(context.undefined());
    };
    let change = {
        let mut state = shared.borrow_mut();
        poll_due(&mut state.modules.fs_stat_watch, index, now)
    };
    let Some(change) = change else {
        return Ok(context.undefined());
    };
    emit_change(context, change)
}

/// Polls watcher `index` at `now`: rearms it, records the stat it found, and returns the
/// change to report, if any.
fn poll_due(watch: &mut State, index: usize, now: Instant) -> Option<Change> {
    let active = watch.watchers[index]
        .active
        .as_mut()
        .expect("due active watcher");
    active.due = now + active.interval;
    let current = std::fs::metadata(&active.path);
    let previous = std::mem::replace(&mut active.previous, PollState::Initial);
    let (next, change) = match current {
        Ok(metadata) => present_transition(active, previous, metadata),
        Err(error) => missing_transition(active, previous, error),
    };
    active.previous = next;
    change
}

/// The state of a file that exists, and the change from the last poll's state to it.
fn present_transition(
    active: &Active,
    previous: PollState,
    metadata: std::fs::Metadata,
) -> (PollState, Option<Change>) {
    let change = match &previous {
        PollState::Initial => false,
        PollState::Present(old) => !same_stat(old, &metadata),
        PollState::Missing(..) => true,
    };
    let old = match previous {
        PollState::Present(old) => Some(old),
        PollState::Missing(_, old) => old,
        PollState::Initial => None,
    };
    let notification = change.then(|| Change {
        watcher: active.watcher,
        bigint: active.bigint,
        current: Some(metadata.clone()),
        previous: old,
    });
    (PollState::Present(metadata), notification)
}

/// The state of a missing file (its errno), and the change from the last poll's state to it.
fn missing_transition(
    active: &Active,
    previous: PollState,
    error: std::io::Error,
) -> (PollState, Option<Change>) {
    let errno = error.raw_os_error().unwrap_or(libc::EIO);
    let change = !matches!(&previous, PollState::Missing(old, _) if *old == errno)
        && !(matches!(&previous, PollState::Initial) && errno == libc::EPERM);
    let old = match previous {
        PollState::Present(old) => Some(old),
        PollState::Missing(_, old) => old,
        PollState::Initial => None,
    };
    let notification = change.then(|| Change {
        watcher: active.watcher,
        bigint: active.bigint,
        current: None,
        previous: old.clone(),
    });
    (PollState::Missing(errno, old), notification)
}

/// `watcher.emit('change', current, previous)`, with the watcher rooted while it runs.
fn emit_change(context: &mut NativeContext<'_>, change: Change) -> Result<RootId, RootedError> {
    let watcher = context.retain(change.watcher)?;
    let result = (|| {
        let current = stat_object(context, change.current.as_ref(), change.bigint)?;
        let previous = stat_object(context, change.previous.as_ref(), change.bigint)?;
        let emit = get(context, watcher, "emit")?;
        let event = context.string_rooted("change");
        context.call_rooted(emit, watcher, &[event, current, previous])
    })();
    context.release_root(watcher);
    result
}

/// The `fs.Stats` object for a stat, or the empty one a missing file reports.
fn stat_object(
    context: &mut NativeContext<'_>,
    stat: Option<&std::fs::Metadata>,
    bigint: bool,
) -> Result<RootId, RootedError> {
    crate::modules::fs_shared_vm::stats::stats(
        context,
        &crate::modules::fs_shared_vm::stats::StatRecord::of(stat),
        bigint,
    )
}

#[cfg(unix)]
fn same_stat(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    same_times(a, b) && same_identity(a, b)
}
#[cfg(unix)]
fn same_times(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.created().ok() == b.created().ok()
}
#[cfg(unix)]
fn same_identity(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.len() == b.len()
        && a.mode() == b.mode()
        && a.uid() == b.uid()
        && a.gid() == b.gid()
        && a.ino() == b.ino()
        && a.dev() == b.dev()
}
#[cfg(not(unix))]
fn same_stat(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.modified().ok() == b.modified().ok()
        && a.created().ok() == b.created().ok()
        && a.len() == b.len()
        && a.permissions() == b.permissions()
}
