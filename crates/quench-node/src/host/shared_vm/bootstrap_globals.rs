//! The globals the Node host installs while it bootstraps: the process's EventEmitter protocol
//! and `gc` under `--expose-gc`.

use super::*;
use crate::host::shared_vm::operation;
use crate::modules::js::node_state;
use quench_runtime::RootId;

/// The shared EventEmitter class, and the process's EventEmitter state: `process`'s own
/// `_events`, `_eventsCount` and `_maxListeners` are built on the first read of any of them
/// (`initialize_process_events`), so a program that never touches the process's events pays
/// nothing for them.
pub(super) fn install_event_emitter(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let event_data = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event listener configuration missing"))?;
    crate::modules::event_emitter_shared_vm::install_class(context, event_data)?;
    crate::modules::event_constructor_shared_vm::install(context)?;
    crate::modules::event_emitter_shared_vm::initialize(context)?;
    crate::modules::event_limits_shared_vm::initialize(context)?;
    let global = context.global_root()?;
    let key = context.string_rooted("__nodeEventEmitter");
    let emitter = context.get_property_rooted(global, key)?;
    let key = context.string_rooted("prototype");
    let prototype = context.get_property_rooted(emitter, key)?;
    let key = context.string_rooted("process");
    let process = context.get_property_rooted(global, key)?;
    crate::modules::process_prototype::inherit_emitter(context, process, prototype)?;
    let warnings = crate::modules::process_shared_vm::warning_listener_wanted(context);
    let warnings = context.boolean(warnings);
    let initializer =
        context.host_function_with_data(operation!("processEventsInitialize"), warnings)?;
    let members = ["_events", "_eventsCount", "_maxListeners"].map(|name| {
        (context.string_rooted(name), true, true)
    });
    context.define_lazy_members_rooted(process, &members, initializer)?;
    context.release_root(initializer);
    Ok(())
}

/// The first read of `process`'s EventEmitter state (`install_event_emitter`): the process
/// becomes an EventEmitter, and its `newListener` and `removeListener` events start and stop
/// listening for the signals a listener asks for, and the warning listener is added when the
/// bootstrap wanted one.
pub(super) fn initialize_process_events(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let process = args
        .first()
        .copied()
        .ok_or_else(|| RootedError::host("process events initializer has no holder"))?;
    let global = context.global_root()?;
    let key = context.string_rooted("__nodeEventEmitter");
    let emitter = context.get_property_rooted(global, key)?;
    context.call_rooted(emitter, process, &[])?;
    let key = context.string_rooted("on");
    let on = context.get_property_rooted(process, key)?;
    start_listening_on_signal_listeners(context, on, process)?;
    let warnings = context.host_function_data()?;
    if context.truthy_rooted(warnings)? {
        crate::modules::process_shared_vm::install_warning_listener(context, process)?;
    }
    Ok(context.undefined())
}

/// The process's `newListener` and `removeListener` events start and stop listening for the
/// signals a listener asks for.
fn start_listening_on_signal_listeners(
    context: &mut NativeContext<'_>,
    on: quench_runtime::RootId,
    process: quench_runtime::RootId,
) -> Result<(), RootedError> {
    for (event, operation_name, name) in [
        (
            "newListener",
            operation!("processStartListeningSignal"),
            "startListeningIfSignal",
        ),
        (
            "removeListener",
            operation!("processStopListeningSignal"),
            "stopListeningIfSignal",
        ),
    ] {
        let event = context.string_rooted(event);
        let function = context.host_constructor_named(operation_name, name)?;
        context.call_rooted(on, process, &[event, function])?;
    }
    Ok(())
}

/// `globalThis.gc` under `--expose-gc`.
pub(super) fn install_gc_global(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let shared = node_state(context);
    let shared = shared.borrow();
    let expose_gc = shared.config.cli.expose_gc;
    drop(shared);
    if expose_gc {
        // `gc()` collects at once; Node's `{ execution: 'async' }` form is not implemented.
        let gc = context.host_function(operation!("gc"))?;
        let key = context.string_rooted("gc");
        let global = context.global_root()?;
        context.define_data_property_rooted(global, key, gc, true, true, false)?;
    }
    Ok(())
}
