//! Registers a watch handle: takes its id, subscribes it to the kernel and records it.
use super::*;

fn reserve_watch(
    context: &mut NativeContext<'_>,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    handle: RootId,
) -> Result<(u64, HostWeakRoot), RootedError> {
    let weak = context.host_weak_root(handle)?;
    let Some(id) = state.borrow_mut().modules.fs_watch.handles.reserve() else {
        context.release_host_weak_root(weak);
        return Err(RootedError::host("filesystem watcher id space exhausted"));
    };
    Ok((id, weak))
}

fn record_watch(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    id: u64,
    weak: HostWeakRoot,
    referenced: bool,
    phase: Phase,
) {
    let entry = Handle {
        weak,
        referenced: RefState::from(referenced),
        phase,
    };
    state
        .borrow_mut()
        .modules
        .fs_watch
        .handles
        .insert_reserved(id, entry);
}

pub(super) fn register(
    context: &mut NativeContext<'_>,
    handle: RootId,
    _pathname: PathBuf,
    filename: RootId,
    target: WatchTarget,
    referenced: bool,
    encoding: String,
    options: Option<RootId>,
) -> Result<(), RootedError> {
    let state = node_state(context);
    let (id, weak) = reserve_watch(context, &state, handle)?;
    let phase = match kernel_subscribe(&state, &_pathname) {
        Ok(descriptor) => subscribe(
            context,
            &state,
            Subscription {
                target,
                id,
                descriptor,
                encoding,
            },
            &_pathname,
        ),
        Err(error) => unsubscribed_phase(context, weak, error, options, filename),
    }
    .inspect_err(|_| {
        state
            .borrow_mut()
            .modules
            .fs_watch
            .handles
            .cancel_reserved(id)
    })?;
    record_watch(&state, id, weak, referenced, phase);
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn kernel_subscribe(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    pathname: &std::path::Path,
) -> std::io::Result<WatchDescriptor> {
    state
        .borrow_mut()
        .modules
        .fs_watch
        .kernel
        .subscribe(pathname)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn kernel_subscribe(
    _: &std::cell::RefCell<crate::host::SharedNodeState>,
    _: &std::path::Path,
) -> std::io::Result<WatchDescriptor> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "filesystem watching unsupported",
    ))
}

/// What a successful subscription records for a new handle.
struct Subscription {
    target: WatchTarget,
    id: u64,
    descriptor: WatchDescriptor,
    encoding: String,
}

/// Retains the target and records the subscription in its descriptor's group.
fn subscribe(
    context: &mut NativeContext<'_>,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
    subscription: Subscription,
    _pathname: &std::path::Path,
) -> Result<Phase, RootedError> {
    let Subscription {
        target,
        id,
        descriptor,
        encoding,
    } = subscription;
    let root = context.retain(target.root())?;
    let target = target.with_root(root);
    let mut state = state.borrow_mut();
    let group = state
        .modules
        .fs_watch
        .groups
        .entry(descriptor)
        .or_insert_with(|| Group {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            basename: _pathname
                .file_name()
                .map(|name| name.as_encoded_bytes().to_vec())
                .unwrap_or_default(),
            owners: Vec::new(),
        });
    group.owners.push(id);
    Ok(Phase::Watching(ActiveWatch {
        descriptor,
        target,
        encoding,
    }))
}

/// A failed subscription is a silent unstarted watch only for a missing entry
/// with `throwIfNoEntry: false`; anything else throws.
fn unsubscribed_phase(
    context: &mut NativeContext<'_>,
    weak: HostWeakRoot,
    error: std::io::Error,
    options: Option<RootId>,
    filename: RootId,
) -> Result<Phase, RootedError> {
    if no_entry_ignored(context, options, &error)? {
        return Ok(Phase::Unstarted);
    }
    context.release_host_weak_root(weak);
    Err(watch_error(context, error, filename)?)
}

/// Whether a missing entry starts the watch unstarted instead of failing, per `throwIfNoEntry: false`.
fn no_entry_ignored(
    context: &mut NativeContext<'_>,
    options: Option<RootId>,
    error: &std::io::Error,
) -> Result<bool, RootedError> {
    let throw = if let Some(options) = options {
        get(context, options, "throwIfNoEntry")?
    } else {
        context.boolean(true)
    };
    Ok(error.raw_os_error() == Some(libc::ENOENT)
        && context
            .rooted_value(throw)
            .and_then(|value| value.as_bool())
            == Some(false))
}
