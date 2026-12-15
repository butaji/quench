//! Registers a watch handle: takes its id, subscribes it to the kernel and records it.
use super::*;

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
    let weak = context.host_weak_root(handle)?;
    let id = reserve_watch_id(&state).inspect_err(|_| {
        context.release_host_weak_root(weak);
    })?;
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
        )?,
        Err(error) => unsubscribed_phase(context, weak, error, options, filename)?,
    };
    state.borrow_mut().modules.fs_watch.handles.insert(
        id,
        Handle {
            weak,
            referenced: RefState::from(referenced),
            phase,
        },
    );
    Ok(())
}

/// Takes the next watch id, or fails when the id space that a JS number represents is spent.
fn reserve_watch_id(
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
) -> Result<u64, RootedError> {
    let mut state = state.borrow_mut();
    let id = state.modules.fs_watch.next_id;
    if id > MAX_WATCH_ID {
        return Err(RootedError::host("filesystem watcher id space exhausted"));
    }
    state.modules.fs_watch.next_id += 1;
    Ok(id)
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
