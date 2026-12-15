//! Shared filesystem-event lifecycle over Linux inotify and Darwin transports.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::host::NodeHost;
use crate::modules::handle_state::RefState;
use quench_runtime::{BuiltinBrand, HostWeakRoot, NativeContext, RootId, RootedError, Runtime, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;

mod events;
pub(crate) mod facade;
mod filters;
mod handles;
mod kernel;
mod matcher;
mod options;
pub(crate) mod promise;
pub(crate) mod recursive;
mod registration;
pub(crate) use events::*;
pub(crate) use filters::{ignore, ignore_pattern, ignore_regexp};
pub(crate) use handles::*;
use kernel::{EventKind, WatchDescriptor};
use matcher::ignore_matcher;
use options::{clone_options, watch_encoding};
use registration::register;

const FIRST_WATCH_ID: u64 = 1;
/// The position of `watch`'s listener argument.
pub(crate) const LISTENER_ARGUMENT: usize = 2;
const MAX_WATCH_ID: u64 = (1_u64 << f64::MANTISSA_DIGITS) - 1;

#[derive(Clone, Copy)]
enum WatchTarget {
    Watcher(RootId),
    Handle(RootId),
}
impl WatchTarget {
    fn root(self) -> RootId {
        match self {
            Self::Watcher(root) | Self::Handle(root) => root,
        }
    }
    fn with_root(self, root: RootId) -> Self {
        match self {
            Self::Watcher(_) => Self::Watcher(root),
            Self::Handle(_) => Self::Handle(root),
        }
    }
}
struct ActiveWatch {
    descriptor: WatchDescriptor,
    target: WatchTarget,
    encoding: String,
}
enum Phase {
    Unstarted,
    Watching(ActiveWatch),
    Stopped,
}
struct Handle {
    weak: HostWeakRoot,
    referenced: RefState,
    phase: Phase,
}
struct Group {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    basename: Vec<u8>,
    owners: Vec<u64>,
}
struct Delivery {
    owner: u64,
    kind: EventKind,
    name: Vec<u8>,
}
pub(crate) struct State {
    next_id: u64,
    api: Option<RootId>,
    dispatch: Option<RootId>,
    handles: HashMap<u64, Handle>,
    groups: HashMap<WatchDescriptor, Group>,
    deliveries: VecDeque<Delivery>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    kernel: kernel::Kernel,
}
impl Default for State {
    fn default() -> Self {
        Self {
            next_id: FIRST_WATCH_ID,
            api: None,
            dispatch: None,
            handles: HashMap::new(),
            groups: HashMap::new(),
            deliveries: VecDeque::new(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            kernel: kernel::Kernel::default(),
        }
    }
}

use crate::modules::js::{get, is_nullish, node_state};

/// The watch API (`facade::watch_api`), built when `fs` first needs it.
fn api(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = node_state(context).borrow().modules.fs_watch.api {
        return Ok(api);
    }
    let api = facade::watch_api(context)?;
    let global = context.global_root()?;
    let regexp = get(context, global, "RegExp")?;
    let prototype = get(context, regexp, "prototype")?;
    let exec = get(context, prototype, "exec")?;
    install_members(
        context,
        api,
        &[
            Member::Data(Key::Name("regexpExec"), DataValue::Capture(0)),
            Member::Data(Key::Name("regexpConstructor"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[exec, regexp],
    )?;
    let api = context.retain(api)?;
    let dispatch = context.host_function(crate::host::shared_vm::operation!("fsWatchDispatch"))?;
    let dispatch = context.retain(dispatch)?;
    let state = node_state(context);
    let mut state = state.borrow_mut();
    state.modules.fs_watch.api = Some(api);
    state.modules.fs_watch.dispatch = Some(dispatch);
    Ok(api)
}

/// The `name` namespace of the watch API (`promise` or `recursive`).
fn sub_api(context: &mut NativeContext<'_>, name: &str) -> Result<RootId, RootedError> {
    let api = node_state(context)
        .borrow()
        .modules
        .fs_watch
        .api
        .ok_or_else(|| RootedError::host("watch API missing"))?;
    get(context, api, name)
}

/// Calls the `function` member of the `name` namespace with `receiver` and `args`.
fn call_sub_api(
    context: &mut NativeContext<'_>,
    name: &str,
    function: &str,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let namespace = sub_api(context, name)?;
    let function = get(context, namespace, function)?;
    context.call_rooted(function, receiver, args)
}

/// Node's `validateBoolean` for the option `name`; `allow_nullish` takes `undefined` and `null`
/// as unset.
fn boolean_option(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
    allow_nullish: bool,
) -> Result<(), RootedError> {
    if (!allow_nullish || !is_nullish(context, value))
        && context
            .rooted_value(value)
            .and_then(|value| value.as_bool())
            .is_none()
    {
        let error =
            crate::modules::util_shared_vm::argument_type_error(context, value, name, "boolean")?;
        return Err(crate::modules::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    }
    Ok(())
}

/// `fs.watch`.
pub(crate) fn watch_function(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let api = api(context)?;
    get(context, api, "watch")
}

/// `fs.promises.watch`.
pub(crate) fn promise_watch_function(
    context: &mut NativeContext<'_>,
) -> Result<RootId, RootedError> {
    api(context)?;
    let watch = context.host_function_named(
        crate::host::shared_vm::operation!("fsRecursivePromiseWatch"),
        "_watch",
    )?;
    let key = context.string_rooted("length");
    let length = context.number(1.0);
    install_members(
        context,
        watch,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::CONFIGURABLE,
        &[length],
    )?;
    Ok(watch)
}

pub(crate) fn event_binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let Some(api) = shared.borrow().modules.fs_watch.api else {
        return Ok(context.undefined());
    };
    let constructor = get(context, api, "FSEvent")?;
    let binding = context.object_rooted()?;
    install_members(
        context,
        binding,
        &[
            Member::Data(Key::Name("FSEvent"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[constructor],
    )?;
    Ok(binding)
}
pub(super) fn path(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<(PathBuf, RootId), RootedError> {
    path_argument(context, value, "filename")
}
pub(super) fn path_argument(
    context: &mut NativeContext<'_>,
    value: RootId,
    name: &str,
) -> Result<(PathBuf, RootId), RootedError> {
    let value = super::fs_path::validate(context, value, name)?;
    let pathname = super::fs_path::native_path(context, value)?;
    // Watch registries use lexical absolute names, including nonexistent targets.
    // Keep that key separate from the inode-based path used for immediate I/O.
    let pathname = if pathname.is_absolute() {
        pathname
    } else {
        let cwd = node_state(context).borrow().cwd.clone();
        cwd.current_path()
            .map_err(|error| RootedError::host(error.to_string()))?
            .join(pathname)
    };
    Ok((pathname, value))
}

fn watch_error(
    context: &mut NativeContext<'_>,
    error: std::io::Error,
    filename: RootId,
) -> Result<RootedError, RootedError> {
    let errno = error.raw_os_error().map(|errno| -f64::from(errno));
    let code = errno
        .map(super::util_system_error_shared_vm::system_error_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let message = super::fs_error_codes::strerror(&code);
    let display = context.to_string(filename)?;
    let exception = context.error_rooted(&format!("{code}: {message}, watch '{display}'"))?;
    if let Some(errno) = errno {
        let errno = context.number(errno);
        install_members(
            context,
            exception,
            &[
                Member::Data(Key::Name("errno"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[errno],
        )?;
    }
    let syscall = context.string_rooted("watch");
    install_members(
        context,
        exception,
        &[
            Member::Data(Key::Name("syscall"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[syscall],
    )?;
    let code = context.string_rooted(&code);
    install_members(
        context,
        exception,
        &[
            Member::Data(Key::Name("code"), DataValue::Capture(0)),
            Member::Data(Key::Name("path"), DataValue::Capture(1)),
            Member::Data(Key::Name("filename"), DataValue::Capture(2)),
        ],
        Attrs::ENUMERABLE,
        &[code, filename, filename],
    )?;
    Ok(context.throw(exception))
}

pub(crate) fn watch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let filename = args.first().copied().unwrap_or_else(|| context.undefined());
    let raw_options = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let listener = watch_listener(context, args, raw_options)?;
    let options = clone_options(context, raw_options)?;
    let referenced = default_watch_options(context, options)?;
    let recursive = get(context, options, "recursive")?;
    if context.truthy_rooted(recursive)? {
        let (_, filename) = path(context, filename)?;
        return recursive::watch(context, filename, options, listener);
    }
    let encoding = get(context, options, "encoding")?;
    let encoding = watch_encoding(context, encoding)?;
    let signal = watch_signal(context, options)?;
    let (pathname, filename) = path(context, filename)?;
    let ignore = get(context, options, "ignore")?;
    let matcher = ignore_matcher(context, ignore)?;
    let (watcher, handle) = new_watcher(context, matcher)?;
    register(
        context,
        handle,
        pathname,
        filename,
        WatchTarget::Watcher(watcher),
        referenced,
        encoding,
        Some(options),
    )?;
    if context.truthy_rooted(listener)? {
        let add = get(context, watcher, "addListener")?;
        let change = context.string_rooted("change");
        context.call_rooted(add, watcher, &[change, listener])?;
    }
    attach_signal(context, watcher, signal)?;
    Ok(watcher)
}

/// `options.signal`, validated as an AbortSignal when given.
fn watch_signal(context: &mut NativeContext<'_>, options: RootId) -> Result<RootId, RootedError> {
    let signal = get(context, options, "signal")?;
    super::util_shared_vm::validate_abort_signal(context, signal, "options.signal")?;
    Ok(signal)
}

/// The listener is the third argument, unless the second is itself the callable.
fn watch_listener(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    raw_options: RootId,
) -> Result<RootId, RootedError> {
    if context.is_callable_rooted(raw_options)? {
        return Ok(raw_options);
    }
    Ok(args
        .get(LISTENER_ARGUMENT)
        .copied()
        .unwrap_or_else(|| context.undefined()))
}

/// Fills in the watch defaults and returns whether the watcher keeps the loop alive.
fn default_watch_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<bool, RootedError> {
    for (name, default) in [
        ("persistent", true),
        ("recursive", false),
        ("throwIfNoEntry", true),
    ] {
        let value = get(context, options, name)?;
        if context
            .rooted_value(value)
            .is_some_and(|value| value.is_undefined())
        {
            let value = context.boolean(default);
            {
                let member_key = context.string_rooted(name);
                install_members(context, options, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[value])?;
            }
        }
    }
    let persistent = get(context, options, "persistent")?;
    if context
        .rooted_value(persistent)
        .is_some_and(|value| value.is_undefined())
    {
        Ok(true)
    } else {
        context.truthy_rooted(persistent)
    }
}

/// The `FSWatcher` and its `FSEvent` handle, with the ignore matcher installed.
fn new_watcher(
    context: &mut NativeContext<'_>,
    matcher: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let state = node_state(context);
    let api = state
        .borrow()
        .modules
        .fs_watch
        .api
        .ok_or_else(|| RootedError::host("filesystem watcher API missing"))?;
    let constructor = get(context, api, "FSWatcher")?;
    let watcher = context.construct_rooted(constructor, constructor, &[])?;
    install_members(
        context,
        watcher,
        &[
            Member::Data(Key::Name("_ignoreMatcher"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[matcher],
    )?;
    let constructor = get(context, api, "FSEvent")?;
    let handle = context.construct_rooted(constructor, constructor, &[])?;
    let undefined = context.undefined();
    install_members(
        context,
        handle,
        &[
            Member::Data(Key::Name("onchange"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[undefined],
    )?;
    install_members(
        context,
        watcher,
        &[
            Member::Data(Key::Name("_handle"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[handle],
    )?;
    Ok((watcher, handle))
}

pub(super) fn raw_watch(
    context: &mut NativeContext<'_>,
    filename: RootId,
    referenced: bool,
    encoding: String,
    callback: RootId,
) -> Result<RootId, RootedError> {
    let (pathname, filename) = path_argument(context, filename, "path")?;
    let state = node_state(context);
    let api = state
        .borrow()
        .modules
        .fs_watch
        .api
        .ok_or_else(|| RootedError::host("watch API missing"))?;
    let constructor = get(context, api, "FSEvent")?;
    let handle = context.construct_rooted(constructor, constructor, &[])?;
    install_members(
        context,
        handle,
        &[
            Member::Data(Key::Name("onchange"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[callback],
    )?;
    register(
        context,
        handle,
        pathname,
        filename,
        WatchTarget::Handle(handle),
        referenced,
        encoding,
        None,
    )?;
    Ok(handle)
}

fn attach_signal(
    context: &mut NativeContext<'_>,
    watcher: RootId,
    signal: RootId,
) -> Result<(), RootedError> {
    let undefined = context.undefined();
    if !is_nullish(context, signal) && context.truthy_rooted(signal)? {
        let aborted = get(context, signal, "aborted")?;
        let abort = context
            .host_function_with_data(crate::host::shared_vm::operation!("fsWatchAbort"), watcher)?;
        if context.truthy_rooted(aborted)? {
            super::shared_event_loop::queue_next_tick(context, abort, undefined, &[])?;
        } else {
            let add = get(context, signal, "addEventListener")?;
            let event = context.string_rooted("abort");
            let state = node_state(context);
            let events = state
                .borrow()
                .apis
                .event_targets_api
                .ok_or_else(|| RootedError::host("event API missing"))?;
            let resist = get(context, events, "resistKey")?;
            let options = context.null_object_rooted()?;
            let yes = context.boolean(true);
            install_members(
                context,
                options,
                &[
                    Member::Data(Key::Rooted(resist), DataValue::Capture(0)),
                ],
                Attrs::ENUMERABLE,
                &[yes],
            )?;
            context.call_rooted(add, signal, &[event, abort, options])?;
            let data = context.object_rooted()?;
            install_members(
                context,
                data,
                &[
                    Member::Data(Key::Name("signal"), DataValue::Capture(0)),
                    Member::Data(Key::Name("listener"), DataValue::Capture(1)),
                ],
                Attrs::ENUMERABLE,
                &[signal, abort],
            )?;
            let detach = context.host_function_with_data(
                crate::host::shared_vm::operation!("fsWatchDetachAbort"),
                data,
            )?;
            let once = get(context, watcher, "once")?;
            let close = context.string_rooted("close");
            context.call_rooted(once, watcher, &[close, detach])?;
        }
    }
    Ok(())
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use quench_runtime::snapshot::Snap;
        use crate::host::startup_snapshot::require_quiescent;
        let Self {
            next_id,
            api,
            dispatch,
            handles,
            groups,
            deliveries,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            kernel,
        } = self;
        require_quiescent(
            handles.is_empty() && groups.is_empty() && deliveries.is_empty(),
            "a file watcher",
        )?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        require_quiescent(kernel.snapshot_quiescent(), "a filesystem-event transport")?;
        next_id.snap(writer)?;
        api.snap(writer)?;
        dispatch.snap(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.next_id = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        self.dispatch = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}
