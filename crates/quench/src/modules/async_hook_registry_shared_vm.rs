//! Native async-hook subscriptions and snapshots across nested hook emission.

use crate::modules::host_members::define_value;
use crate::modules::event_target_shared_vm::Attrs;
use crate::host::NodeHost;
use crate::modules::js::{get, node_state};
use crate::host::shared_vm::operation;

use quench_runtime::{BuiltinData, NativeContext, RootId, RootedError};

#[path = "async_hook_registry_shared_vm/hook_setup.rs"]
mod hook_setup;
pub(crate) use hook_setup::initialize_hook;

#[derive(Clone, Copy)]
pub(super) enum HookKind {
    Init,
    Before,
    After,
    Destroy,
    PromiseResolve,
}
impl HookKind {
    pub(super) const ALL: [Self; 5] = [
        Self::Init,
        Self::Before,
        Self::After,
        Self::Destroy,
        Self::PromiseResolve,
    ];
    pub(super) fn index(self) -> usize {
        self as usize
    }
    fn name(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Before => "before",
            Self::After => "after",
            Self::Destroy => "destroy",
            Self::PromiseResolve => "promiseResolve",
        }
    }
}

pub(super) struct Registry {
    pub(super) api: Option<RootId>,
    counts: [u32; HookKind::ALL.len()],
    depth: usize,
    snapshot: Option<(RootId, [u32; HookKind::ALL.len()])>,
    /// Node's promise hook: installed when the callback total leaves zero through a
    /// hook that tracks promises, removed when the total returns to zero.
    promise_hook: bool,
}
impl Registry {
    pub(super) fn new() -> Self {
        Self {
            api: None,
            counts: [0; HookKind::ALL.len()],
            depth: 0,
            snapshot: None,
            promise_hook: false,
        }
    }
    pub(super) fn tracks_promises(&self) -> bool {
        self.promise_hook
    }
    fn total(&self) -> u32 {
        self.counts.iter().sum()
    }
    fn visible_counts(&self) -> [u32; HookKind::ALL.len()] {
        // A hook set is stable for the current emission, but mutations made
        // by a callback take effect for recursively emitted async resources.
        // Node's async_hooks implementation switches to its updated hook
        // array for those nested emissions.
        if self.depth > 0 {
            self.counts
        } else {
            self.snapshot.map_or(self.counts, |(_, counts)| counts)
        }
    }

    pub(super) fn tracks_promise_lifecycle_resources(&self) -> bool {
        let counts = self.visible_counts();
        counts[HookKind::Init.index()] != 0 || counts[HookKind::Destroy.index()] != 0
    }
}

pub(crate) fn initialize(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(api) = node_state(context).borrow().async_hooks.registry.api {
        return Ok(api);
    }
    let api = context.null_object_rooted()?;
    install_host_functions(context, api)?;
    install_hook_set(context, api)?;
    install_hook_metadata(context, api)?;
    let retained = context.retain(api)?;
    node_state(context).borrow_mut().async_hooks.registry.api = Some(retained);
    Ok(api)
}

fn install_host_functions(context: &mut NativeContext<'_>, api: RootId) -> Result<(), RootedError> {
    let fatal_error = context.host_function_named(
        operation!("asyncHookFatalError"),
        "asyncHookFatalError",
    )?;
    define_value(context, api, "fatalError", fatal_error, Attrs::HIDDEN)?;
    let operations = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("async hook assignment API missing"))?;
    let assign = get(context, operations, "assign")?;
    define_value(context, api, "assign", assign, Attrs::HIDDEN)?;
    let global = context.global_root()?;
    let constructor = get(context, global, "Set")?;
    let prototype = get(context, constructor, "prototype")?;
    let hooks = context.construct_rooted(constructor, constructor, &[])?;
    context.assign_named_property_rooted(api, "hooks", hooks)?;
    for name in ["add", "delete", "has"] {
        let method = get(context, prototype, name)?;
        context.assign_named_property_rooted(api, name, method)?;
    }
    Ok(())
}

/// Installs the `hooks` set and its `add`, `delete` and `has` methods on the registry API.
fn install_hook_set(context: &mut NativeContext<'_>, api: RootId) -> Result<(), RootedError> {
    let global = context.global_root()?;
    let constructor = get(context, global, "Set")?;
    let prototype = get(context, constructor, "prototype")?;
    let hooks = context.construct_rooted(constructor, constructor, &[])?;
    context.assign_named_property_rooted(api, "hooks", hooks)?;
    for name in ["add", "delete", "has"] {
        let method = get(context, prototype, name)?;
        context.assign_named_property_rooted(api, name, method)?;
    }
    Ok(())
}

fn install_hook_metadata(context: &mut NativeContext<'_>, api: RootId) -> Result<(), RootedError> {
    let keys = HookKind::ALL
        .iter()
        .map(|kind| context.symbol_rooted(Some(kind.name())))
        .collect::<Vec<_>>();
    let keys = context.array_rooted(&keys)?;
    context.assign_named_property_rooted(api, "keys", keys)?;
    let no_promise = context.symbol_rooted(Some("kNoPromiseHook"));
    context.assign_named_property_rooted(api, "noPromiseKey", no_promise)?;
    let resource = context.object_rooted()?;
    context.assign_named_property_rooted(api, "defaultResource", resource)
}

fn key(
    context: &mut NativeContext<'_>,
    api: RootId,
    kind: HookKind,
) -> Result<RootId, RootedError> {
    let keys = get(context, api, "keys")?;
    get(context, keys, &kind.index().to_string())
}

pub(crate) fn enable(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    transition(context, args, true)
}
pub(crate) fn disable(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    transition(context, args, false)
}
/// Which kinds the hook object enables, and whether it tracks promises.
fn read_hook_flags(
    context: &mut NativeContext<'_>,
    api: RootId,
    hook: RootId,
) -> Result<([u32; HookKind::ALL.len()], bool), RootedError> {
    let mut changes = [0; HookKind::ALL.len()];
    for kind in HookKind::ALL {
        let key = key(context, api, kind)?;
        let value = context.get_property_rooted(hook, key)?;
        changes[kind.index()] = u32::from(context.truthy_rooted(value)?);
    }
    let no_promise_key = get(context, api, "noPromiseKey")?;
    let no_promise = context.get_property_rooted(hook, no_promise_key)?;
    Ok((changes, !context.truthy_rooted(no_promise)?))
}

fn transition(
    context: &mut NativeContext<'_>,
    args: &[RootId],
    enable: bool,
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let hook = args.first().copied().unwrap_or(undefined);
    let api = context.host_function_data()?;
    let hooks = get(context, api, "hooks")?;
    let has = get(context, api, "has")?;
    let present = context.call_rooted(has, hooks, &[hook])?;
    if context.truthy_rooted(present)? == enable {
        return Ok(hook);
    }
    let (changes, tracks_promises) = read_hook_flags(context, api, hook)?;
    let method = get(context, api, if enable { "add" } else { "delete" })?;
    context.call_rooted(method, hooks, &[hook])?;
    let state = node_state(context);
    let mut state = state.borrow_mut();
    let registry = &mut state.async_hooks.registry;
    let previous_total = registry.total();
    for (count, change) in registry.counts.iter_mut().zip(changes) {
        *count = if enable {
            count.wrapping_add(change)
        } else {
            count.wrapping_sub(change)
        };
    }
    match (previous_total, registry.total()) {
        (0, total) if total != 0 && tracks_promises => registry.promise_hook = true,
        (previous, 0) if previous != 0 => registry.promise_hook = false,
        _ => {}
    }
    Ok(hook)
}

pub(super) fn runtime_has_hooks(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    kind: HookKind,
) -> bool {
    runtime
        .host_mut()
        .shared_state()
        .borrow()
        .async_hooks
        .registry
        .visible_counts()[kind.index()]
        != 0
}

pub(super) fn emit_runtime(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    kind: HookKind,
    id: u64,
) -> Result<(), RootedError> {
    if !runtime_has_hooks(runtime, kind) {
        return Ok(());
    }
    let function =
        runtime.host_function(operation!("asyncHookDispatch"))?;
    let kind = runtime.root(quench_runtime::Value::number(kind.index() as f64));
    let id = runtime.root(quench_runtime::Value::number(id as f64));
    let result = runtime.call_rooted(function, function, &[kind, id]);
    for root in [function, kind, id] {
        runtime.release_root(root);
    }
    result.map(|root| {
        runtime.release_root(root);
    })
}

pub(crate) fn dispatch(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let index = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(|v| v.as_number())
        .ok_or_else(|| RootedError::host("missing async hook kind"))? as usize;
    let kind = HookKind::ALL
        .get(index)
        .copied()
        .ok_or_else(|| RootedError::host("invalid async hook kind"))?;
    emit(context, kind, &args[1..])?;
    Ok(context.undefined())
}

pub(super) fn has_hooks(context: &mut NativeContext<'_>, kind: HookKind) -> bool {
    node_state(context)
        .borrow()
        .async_hooks
        .registry
        .visible_counts()[kind.index()]
        != 0
}

/// Node's `enabledHooksExist()`: whether any async hook is enabled.
pub(crate) fn hooks_exist(context: &mut NativeContext<'_>) -> Result<bool, RootedError> {
    let (api, snapshot) = {
        let state = node_state(context);
        let state = state.borrow();
        let registry = &state.async_hooks.registry;
        (registry.api, registry.snapshot)
    };
    let count = if let Some((snapshot, _)) = snapshot {
        let length = get(context, snapshot, "length")?;
        context
            .rooted_value(length)
            .and_then(|v| v.as_number())
            .unwrap_or_default() as u32
    } else {
        let api = api.ok_or_else(|| RootedError::host("async hook registry missing"))?;
        let hooks = get(context, api, "hooks")?;
        let Some(BuiltinData::Set(hooks)) = context.builtin_data_rooted(hooks)? else {
            return Err(RootedError::host("async hook subscriptions are not a Set"));
        };
        hooks.len() as u32
    };
    Ok(count != 0)
}

pub(crate) fn enabled(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let exist = hooks_exist(context)?;
    Ok(context.boolean(exist))
}

pub(super) fn emit(
    context: &mut NativeContext<'_>,
    kind: HookKind,
    args: &[RootId],
) -> Result<(), RootedError> {
    if !has_hooks(context, kind) {
        return Ok(());
    }
    let state = node_state(context);
    let (api, snapshot, nested) = {
        let state = state.borrow();
        let registry = &state.async_hooks.registry;
        (registry.api, registry.snapshot, registry.depth > 0)
    };
    let api = api.ok_or_else(|| RootedError::host("async hook registry missing"))?;
    let snapshot = emission_snapshot(context, api, snapshot, nested, &state)?;
    state.borrow_mut().async_hooks.registry.depth += 1;
    let result = dispatch_to_hooks(context, api, snapshot, kind, args);
    let release = {
        let mut state = state.borrow_mut();
        let registry = &mut state.async_hooks.registry;
        registry.depth -= 1;
        if nested {
            Some(snapshot)
        } else if registry.depth == 0 {
            registry.snapshot.take().map(|(root, _)| root)
        } else {
            None
        }
    };
    if let Some(root) = release {
        context.release_root(root);
    }
    result
}

/// A fresh copy of the subscription Set as an array.
fn copy_hook_set(context: &mut NativeContext<'_>, api: RootId) -> Result<RootId, RootedError> {
    let hooks = get(context, api, "hooks")?;
    let Some(BuiltinData::Set(hooks)) = context.builtin_data_rooted(hooks)? else {
        return Err(RootedError::host("async hook subscriptions are not a Set"));
    };
    let snapshot = context.array_rooted(&hooks)?;
    context.retain(snapshot)
}

/// The hook list one emission walks. Nested emissions get their own list so the
/// outer one stays immutable; a top-level emission stores its list in the registry.
fn emission_snapshot(
    context: &mut NativeContext<'_>,
    api: RootId,
    snapshot: Option<(RootId, [u32; HookKind::ALL.len()])>,
    nested: bool,
    state: &std::cell::RefCell<crate::host::SharedNodeState>,
) -> Result<RootId, RootedError> {
    if nested {
        // Keep the outer callback list immutable while allowing a hook enabled
        // by that callback to observe a resource created recursively inside
        // it. Each nested emission therefore gets its own short-lived list.
        return copy_hook_set(context, api);
    }
    if let Some((snapshot, _)) = snapshot {
        return Ok(snapshot);
    }
    let snapshot = copy_hook_set(context, api)?;
    let mut state = state.borrow_mut();
    let registry = &mut state.async_hooks.registry;
    registry.snapshot = Some((snapshot, registry.counts));
    Ok(snapshot)
}

fn dispatch_to_hooks(
    context: &mut NativeContext<'_>,
    api: RootId,
    snapshot: RootId,
    kind: HookKind,
    args: &[RootId],
) -> Result<(), RootedError> {
    let callback_key = key(context, api, kind)?;
    for hook in context.array_like_values_rooted(snapshot)? {
        let callback = context.get_property_rooted(hook, callback_key)?;
        if context.is_callable_rooted(callback)? {
            let callback = context.get_property_rooted(hook, callback_key)?;
            if let Err(error) = context.call_rooted(callback, hook, args) {
                return hook_callback_failure(context, api, error);
            }
        }
    }
    Ok(())
}

/// An exception thrown by a hook callback goes to `fatalError`, which ends the
/// process; any other error propagates.
fn hook_callback_failure(
    context: &mut NativeContext<'_>,
    api: RootId,
    error: RootedError,
) -> Result<(), RootedError> {
    let Some(exception) = error.exception else {
        return Err(error);
    };
    let Some(value) = context.scope_root(exception) else {
        return Err(error);
    };
    let fatal_error = get(context, api, "fatalError")?;
    let undefined = context.undefined();
    let result = context.call_rooted(fatal_error, undefined, &[value]);
    context.release_root(exception);
    result?;
    Ok(())
}

impl Registry {
    /// The hooks API a bootstrap built, with no hook installed.
    pub(super) fn write_snapshot(
        &self,
        writer: &mut quench_runtime::snapshot::Writer<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        use crate::host::startup_snapshot::require_quiescent;
        use quench_runtime::snapshot::Snap;
        let Self {
            api,
            counts,
            depth,
            snapshot,
            promise_hook,
        } = self;
        require_quiescent(
            counts.iter().all(|count| *count == 0)
                && *depth == 0
                && snapshot.is_none()
                && !promise_hook,
            "an async hook",
        )?;
        api.snap(writer)
    }
    pub(super) fn read_snapshot(
        &mut self,
        reader: &mut quench_runtime::snapshot::Reader<'_>,
    ) -> quench_runtime::snapshot::SnapshotResult<()> {
        self.api = quench_runtime::snapshot::Snap::unsnap(reader)?;
        Ok(())
    }
}

/// A hook callback's error ends the process: its stack (or `Error: <value>`) goes to stderr
/// through `process._rawDebug`, then `process.exit(1)`.
pub(crate) fn fatal_error(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let error = match args.first() {
        Some(error) => *error,
        None => context.undefined(),
    };
    let stack = if context.is_object_rooted(error)? {
        let key = context.string_rooted("stack");
        let stack = context.get_property_rooted(error, key)?;
        context.string_text(stack)?
    } else {
        None
    };
    let message = match stack {
        Some(stack) => stack,
        None => format!("Error: {}", context.to_string(error)?),
    };
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let raw_debug = get(context, process, "_rawDebug")?;
    let message = context.string_rooted(&message);
    context.call_rooted(raw_debug, process, &[message])?;
    let exit = get(context, process, "exit")?;
    let code = context.number(1.0);
    context.call_rooted(exit, process, &[code])
}
