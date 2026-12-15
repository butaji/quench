//! Shared-VM async context needed by Node host APIs.
//!
//! Async identity counters are shared by both adapters; shared roots and the
//! exported classes live on the shared-VM side of the host boundary.

use super::async_hooks_state::{JobContext, StoreContext};
use super::host_members::leading;
use crate::host::NodeHost;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::{
    modules::js::node_state,
    modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded},
};
use quench_runtime::{NativeContext, RootId, RootedError, Runtime};
use std::{cell::RefCell, rc::Rc};

#[path = "async_hooks_shared_vm/promises.rs"]
mod promises;
pub(crate) use promises::*;

#[path = "async_hooks_shared_vm/jobs.rs"]
mod jobs;
pub(crate) use jobs::*;

#[path = "async_hooks_shared_vm/resource_init.rs"]
mod resource_init;
pub(crate) use resource_init::*;

#[path = "async_hooks_shared_vm/scopes.rs"]
mod scopes;
pub(crate) use scopes::*;

#[path = "async_hooks_shared_vm/public.rs"]
mod public;
pub(crate) use public::*;

pub(super) const ASYNC_ID: &str = "\0quench:async_hooks:id";
pub(super) const MANUAL_DESTROY: &str = "\0quench:async_hooks:manualDestroy";
pub(super) const TRIGGER_ID: &str = "\0quench:async_hooks:trigger";
const RESOURCE_TYPE: &str = "\0quench:async_hooks:type";
pub(super) const LOCAL_ID: &str = "\0quench:async_hooks:local:id";

/// Restore the default constructor trigger on normal, thrown, and reentrant
/// callback exits. This does not allocate an async resource or alter ALS.
pub(crate) struct DefaultTriggerScope {
    shared: Rc<RefCell<crate::host::SharedNodeState>>,
    previous: Option<f64>,
}
impl Drop for DefaultTriggerScope {
    fn drop(&mut self) {
        self.shared
            .borrow_mut()
            .async_hooks
            .default_trigger_async_id = self.previous;
    }
}
pub(crate) fn enter_default_trigger(
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    trigger: f64,
) -> DefaultTriggerScope {
    let previous = shared
        .borrow_mut()
        .async_hooks
        .default_trigger_async_id
        .replace(trigger);
    DefaultTriggerScope {
        shared: shared.clone(),
        previous,
    }
}

pub(crate) fn default_trigger_scope(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ([trigger, block], block_args) = leading(context, args);
    let scope = if context
        .rooted_value(trigger)
        .is_some_and(|value| value.is_undefined())
    {
        None
    } else {
        // Node stores through Float64Array; use its ordinary ToNumber coercion.
        let trigger = context.to_number(trigger)?;
        let shared = node_state(context);
        Some(enter_default_trigger(&shared, trigger))
    };
    let receiver = context.null();
    let result = context.call_rooted(block, receiver, block_args);
    drop(scope);
    result
}
pub(crate) fn get_default_trigger(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let trigger = node_state(context)
        .borrow()
        .async_hooks
        .default_trigger_async_id();
    Ok(context.number(trigger))
}

/// Allocate an async identity for a host-created request context.
///
/// HTTP enters this identity around request delivery and response diagnostics;
/// AsyncLocalStorage is keyed by the shared identity owner used by AsyncResource.
pub(crate) fn create_context(shared_state: &Rc<RefCell<crate::host::SharedNodeState>>) -> u64 {
    let identity = shared_state.borrow().async_hooks.identity.clone();
    let parent = identity.store_context();
    let id = identity.allocate_async_id();
    let mut shared = shared_state.borrow_mut();
    let trigger = shared.async_hooks.default_trigger_async_id();
    shared
        .async_hooks
        .context_triggers
        .insert(id, trigger as i64);
    inherit_stores(&mut shared.async_hooks, parent, id);
    id
}

fn visible_async_id(state: &super::async_hooks_state::SharedAsyncHooksState) -> u64 {
    state.identity.current_async_id()
}

/// Enter a named async identity and restore the previous identity on every
/// return path, including a thrown guest callback.
pub(crate) struct ResourceScope {
    _identity: ContextScope,
    shared: Rc<RefCell<crate::host::SharedNodeState>>,
    previous: Option<(u64, RootId)>,
}
impl Drop for ResourceScope {
    fn drop(&mut self) {
        self.shared.borrow_mut().async_hooks.scoped_resource = self.previous;
    }
}
pub(crate) fn enter_resource_context(
    shared: &Rc<RefCell<crate::host::SharedNodeState>>,
    id: u64,
    resource: RootId,
) -> ResourceScope {
    let identity = enter_context(shared, id);
    let previous = shared
        .borrow_mut()
        .async_hooks
        .scoped_resource
        .replace((id, resource));
    ResourceScope {
        _identity: identity,
        shared: shared.clone(),
        previous,
    }
}

pub(crate) fn complete_callback_context(
    context: &mut NativeContext<'_>,
    id: u64,
) -> Result<(), RootedError> {
    for root in retire_context(&node_state(context), id) {
        context.release_root(root);
    }
    queue_destroy(context, id)
}

pub(crate) fn complete_runtime_context(runtime: &mut Runtime<NodeHost>, id: u64) {
    let shared = runtime.host_mut().shared_state();
    clear_context(runtime, &shared, id);
    if !super::async_hook_registry_shared_vm::runtime_has_hooks(
        runtime,
        super::async_hook_registry_shared_vm::HookKind::Destroy,
    ) {
        return;
    }
    let callback = runtime
        .host_function(crate::host::shared_vm::operation!("asyncDestroyDispatch"))
        .expect("registered async destruction callback");
    let receiver = runtime.root(quench_runtime::Value::UNDEFINED);
    let id = runtime.root(quench_runtime::Value::number(id as f64));
    let mut state = shared.borrow_mut();
    let queue_id = state
        .scheduler
        .reserve_shared_immediate_id()
        .expect("async destruction identifier space");
    state.scheduler.queue_shared_immediate(
        queue_id,
        super::shared_event_loop::SharedImmediateOwner::Host,
        super::shared_event_loop::SharedCallback {
            execution: None,
            callback,
            receiver,
            args: vec![id],
        },
    );
}

pub(crate) fn enter_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    async_id: u64,
) -> ContextScope {
    let identity = shared_state.borrow().async_hooks.identity.clone();
    let trigger = shared_state
        .borrow()
        .async_hooks
        .context_triggers
        .get(&async_id)
        .copied()
        .unwrap_or(super::async_hooks_state::ROOT_TRIGGER_ASYNC_ID);
    let previous_store = identity.store_context();
    let previous_id = identity.replace_current_async_id(async_id);
    let previous_trigger = identity.replace_current_trigger_id(trigger);
    ContextScope {
        identity,
        previous_id,
        previous_trigger,
        previous_store,
    }
}

/// Release stores owned by a completed request context.
pub(crate) fn clear_context(
    runtime: &mut Runtime<crate::host::NodeHost>,
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    async_id: u64,
) {
    for root in retire_context(shared_state, async_id) {
        runtime.release_root(root);
    }
}

/// Forget a completed context: its trigger, which only an execution inside the context reads,
/// and its stores, returned for release. No execution enters a completed context again.
pub(crate) fn retire_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    async_id: u64,
) -> Vec<RootId> {
    shared_state
        .borrow_mut()
        .async_hooks
        .context_triggers
        .remove(&async_id);
    take_context_stores(shared_state, async_id)
}

pub(crate) fn take_context_stores(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    async_id: u64,
) -> Vec<RootId> {
    take_store_context(shared_state, StoreContext::Resource(async_id))
}

fn take_store_context(
    shared_state: &Rc<RefCell<crate::host::SharedNodeState>>,
    async_id: StoreContext,
) -> Vec<RootId> {
    let mut shared = shared_state.borrow_mut();
    if shared.async_hooks.local_stores.is_empty() {
        return Vec::new();
    }
    let frame = shared
        .async_hooks
        .local_stores
        .remove(&async_id)
        .unwrap_or_default();
    frame
        .into_values()
        .filter(|store| shared.async_hooks.release_store(*store))
        .collect()
}

fn inherit_stores(
    async_hooks: &mut crate::modules::async_hooks_state::SharedAsyncHooksState,
    source_id: impl Into<StoreContext>,
    target_id: impl Into<StoreContext>,
) {
    if async_hooks.local_stores.is_empty() {
        return;
    }
    let source_id = source_id.into();
    let target_id = target_id.into();
    let Some(inherited) = async_hooks.local_stores.get(&source_id).cloned() else {
        return;
    };
    for &store in inherited.values() {
        async_hooks.retain_store(store);
    }
    let previous = async_hooks.local_stores.insert(target_id, inherited);
    debug_assert!(previous.is_none());
}

pub(crate) struct ContextScope {
    identity: crate::modules::async_hooks_state::AsyncIdentity,
    previous_id: u64,
    previous_trigger: i64,
    previous_store: StoreContext,
}

impl Drop for ContextScope {
    fn drop(&mut self) {
        self.identity.replace_current_async_id(self.previous_id);
        self.identity
            .replace_current_trigger_id(self.previous_trigger);
        self.identity.replace_store_context(self.previous_store);
    }
}

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    if let Some(module) = node_state(context).borrow().async_hooks.module {
        return Ok(module);
    }

    let api = super::async_hook_registry_shared_vm::initialize(context)?;
    let module = context.with_startup_intrinsics(|context| public::build(context, api))?;
    let queue_destroy = context.host_function(crate::host::shared_vm::operation!(
        "asyncQueueDestroyAsyncId",
    ))?;
    let queue_destroy_key = context.string_rooted("\0quench:async_hooks:queueDestroyAsyncId");
    install_members(
        context,
        module,
        &[Member::Data(
            Key::Rooted(queue_destroy_key),
            DataValue::Capture(0),
        )],
        Attrs::of(&[]),
        &[queue_destroy],
    )?;
    let set_promise_hooks =
        context.host_function(crate::host::shared_vm::operation!("asyncSetPromiseHooks"))?;
    let set_promise_hooks_key = context.string_rooted("\0quench:async_hooks:setPromiseHooks");
    install_members(
        context,
        module,
        &[Member::Data(
            Key::Rooted(set_promise_hooks_key),
            DataValue::Capture(0),
        )],
        Attrs::of(&[]),
        &[set_promise_hooks],
    )?;
    let retained = context.retain(module)?;
    node_state(context).borrow_mut().async_hooks.module = Some(retained);
    Ok(module)
}

pub(super) fn number_property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<u64>, RootedError> {
    let key = async_field_key(context, name)?;
    let value = context.get_property_rooted(object, key)?;
    Ok(context
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|number| number.is_finite() && *number >= 0.0 && number.fract() == 0.0)
        .map(|number| number as u64))
}

pub(super) fn set_number(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
    value: u64,
) -> Result<(), RootedError> {
    let key = async_field_key(context, name)?;
    let value = context.number(value as f64);
    if context.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!(
            "cannot initialize async_hooks field {name}"
        )))
    }
}

pub(super) fn invalid_function(
    context: &mut NativeContext<'_>,
    name: &str,
) -> Result<RootId, RootedError> {
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &format!("The \"{name}\" argument must be a function"),
    ))
}
