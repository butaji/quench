//! Stat polling owns its resource lifetime separately from the public path cache.
use crate::host::NodeHost;
use crate::modules::js::weak_position;
use quench_runtime::{HostWeakRoot, NativeContext, RootId, RootedError, Runtime, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

const DEFAULT_POLL_INTERVAL_MS: u32 = 5007; // Node retains libev's historical interval.
const MIN_POLL_INTERVAL_MS: u32 = 1; // uv_fs_poll_start normalizes zero to one.

enum PollState {
    Initial,
    Present(std::fs::Metadata),
    Missing(i32, Option<std::fs::Metadata>),
}
struct Active {
    watcher: RootId,
    path: PathBuf,
    interval: Duration,
    due: Instant,
    previous: PollState,
    bigint: bool,
}
struct Watcher {
    identity: HostWeakRoot,
    references: usize,
    max_references: usize,
    active: Option<Active>,
}
#[derive(Default)]
pub(crate) struct State {
    api: Option<RootId>,
    dispatch: Option<RootId>,
    cache: HashMap<PathBuf, RootId>,
    watchers: Vec<Watcher>,
}

use crate::modules::js::{define, get, node_state};

#[path = "fs_stat_watch_shared_vm/change.rs"]
mod change;
#[path = "fs_stat_watch_shared_vm/watch.rs"]
mod watch;
pub(crate) use change::dispatch;
use change::due_watcher;
pub(crate) use watch::{reference, stop, stop_event, unwatch, watch};

/// `fs.watchFile` or `fs.unwatchFile` (`name`), over the stat-watcher API built on first use.
pub(crate) fn function(context: &mut NativeContext<'_>, name: &str) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    let existing = shared.borrow().modules.fs_stat_watch.api;
    let api = match existing {
        Some(api) => api,
        None => {
            let api = super::fs_watch_shared_vm::facade::stat_watch_api(context)?;
            let api = context.retain(api)?;
            let dispatcher =
                context.host_function(crate::host::shared_vm::operation!("fsStatWatchDispatch"))?;
            let dispatcher = context.retain(dispatcher)?;
            let mut state = shared.borrow_mut();
            state.modules.fs_stat_watch.api = Some(api);
            state.modules.fs_stat_watch.dispatch = Some(dispatcher);
            api
        }
    };
    get(context, api, name)
}

fn resolved_path(
    context: &mut NativeContext<'_>,
    filename: RootId,
) -> Result<PathBuf, RootedError> {
    let (path, _) = super::fs_watch_shared_vm::path_argument(context, filename, "path")?;
    // path.resolve is lexical: nonexistent files are valid polling targets.
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if result.file_name().is_some() {
                    result.pop();
                }
            }
            component => result.push(component.as_os_str()),
        }
    }
    Ok(result)
}
fn find(context: &mut NativeContext<'_>, watcher: RootId) -> Result<Option<usize>, RootedError> {
    let shared = node_state(context);
    let identities = shared
        .borrow()
        .modules
        .fs_stat_watch
        .watchers
        .iter()
        .map(|entry| entry.identity)
        .collect::<Vec<_>>();
    weak_position(context, identities, watcher)
}
fn interval(context: &mut NativeContext<'_>, value: RootId) -> Result<u32, RootedError> {
    let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        let error =
            super::util_shared_vm::argument_type_error(context, value, "interval", "number")?;
        return Err(super::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    };
    if number.fract() != 0.0 || !number.is_finite() || number < 0.0 || number > f64::from(u32::MAX)
    {
        let detail = super::util_shared_vm::range_error_received(context, value)?;
        let requirement = if number.fract() != 0.0 || !number.is_finite() {
            "an integer".to_owned()
        } else {
            format!(">= 0 && <= {}", u32::MAX)
        };
        let error = context.range_error_rooted(&format!(
            "The value of \"interval\" is out of range. It must be {requirement}. Received {detail}"
        ))?;
        super::node_errors_shared_vm::decorate_range_error(
            context,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        super::node_errors_shared_vm::hide_range_error(
            context,
            error,
            crate::modules::codes::OUT_OF_RANGE,
        )?;
        return Err(context.throw(error));
    }
    Ok((number as u32).max(MIN_POLL_INTERVAL_MS))
}
/// Removes one listener, releasing a reference when the listener count dropped.
fn remove_counted_listener(
    context: &mut NativeContext<'_>,
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    (watcher, index): (RootId, usize),
    count: RootId,
    change: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    let before = context.call_rooted(count, watcher, &[change])?;
    let before = context
        .rooted_value(before)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0);
    let remove = get(context, watcher, "removeListener")?;
    context.call_rooted(remove, watcher, &[change, listener])?;
    let after = context.call_rooted(count, watcher, &[change])?;
    let after = context
        .rooted_value(after)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0);
    if after < before {
        let mut state = shared.borrow_mut();
        let entry = &mut state.modules.fs_stat_watch.watchers[index];
        entry.max_references -= 1;
        if entry.active.is_some() && entry.references != 0 {
            entry.references -= 1;
        }
    }
    Ok(())
}

fn reset_references(shared: &Rc<RefCell<crate::host::SharedNodeState>>, index: usize) {
    let mut state = shared.borrow_mut();
    let entry = &mut state.modules.fs_stat_watch.watchers[index];
    entry.references = 0;
    entry.max_references = 0;
}

/// Stops a watcher that has no listeners left and releases its cache entry.
fn stop_watcher(
    context: &mut NativeContext<'_>,
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    watcher: RootId,
    path: &std::path::Path,
) -> Result<(), RootedError> {
    let stop = get(context, watcher, "stop")?;
    context.call_rooted(stop, watcher, &[])?;
    let retained = shared.borrow_mut().modules.fs_stat_watch.cache.remove(path);
    if let Some(retained) = retained {
        context.release_root(retained);
    }
    Ok(())
}

pub(crate) fn has_work(state: &State) -> bool {
    state.watchers.iter().any(|entry| {
        entry.active.as_ref().is_some_and(|active| {
            entry.references != 0 || matches!(active.previous, PollState::Initial)
        })
    })
}
pub(crate) fn poll(
    runtime: &mut Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
) -> Result<bool, String> {
    let shared = runtime.host_mut().shared_state();
    let due = due_watcher(&shared.borrow().modules.fs_stat_watch, Instant::now()).is_some();
    if !due {
        return Ok(false);
    }
    let function = shared
        .borrow()
        .modules
        .fs_stat_watch
        .dispatch
        .ok_or("stat watch dispatcher missing")?;
    let undefined = runtime.root(Value::UNDEFINED);
    let result = runtime.call_rooted(function, undefined, &[]);
    runtime.release_root(undefined);
    match result {
        Ok(root) => {
            runtime.release_root(root);
            Ok(true)
        }
        Err(error) => {
            super::process_shared_vm::route_callback_failure(runtime, program, error)?;
            Ok(true)
        }
    }
}

pub(crate) fn cleanup(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let watchers = std::mem::take(&mut shared.borrow_mut().modules.fs_stat_watch.watchers);
    let cache = std::mem::take(&mut shared.borrow_mut().modules.fs_stat_watch.cache);
    for entry in watchers {
        if let Some(active) = entry.active {
            runtime.release_root(active.watcher);
        }
        runtime.release_host_weak_root(entry.identity);
    }
    for root in cache.into_values() {
        runtime.release_root(root);
    }
}

pub(crate) fn prune(runtime: &mut Runtime<NodeHost>) {
    let shared = runtime.host_mut().shared_state();
    let dead = shared
        .borrow()
        .modules
        .fs_stat_watch
        .watchers
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            (!runtime.host_weak_root_is_live(entry.identity)).then_some(index)
        })
        .collect::<Vec<_>>();
    for index in dead.into_iter().rev() {
        let entry = shared
            .borrow_mut()
            .modules
            .fs_stat_watch
            .watchers
            .remove(index);
        debug_assert!(
            entry.active.is_none(),
            "active stat watch retains its watcher"
        );
        runtime.release_host_weak_root(entry.identity);
    }
}

impl State {
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::SnapshotWriter<'_>,
    ) -> Result<(), String> {
        use crate::host::startup_snapshot::{HostSnap, require_quiescent};
        let Self {
            api,
            dispatch,
            cache,
            watchers,
        } = self;
        require_quiescent(watchers.is_empty(), "a stat watcher")?;
        api.write(writer)?;
        dispatch.write(writer)?;
        cache.write(writer)
    }
    pub(crate) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::SnapshotReader<'_, '_>,
    ) -> Result<(), String> {
        use crate::host::startup_snapshot::HostSnap;
        self.api = HostSnap::read(reader)?;
        self.dispatch = HostSnap::read(reader)?;
        self.cache = HostSnap::read(reader)?;
        Ok(())
    }
}
