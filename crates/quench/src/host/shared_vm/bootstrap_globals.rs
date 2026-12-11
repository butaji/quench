//! The globals the Node host installs while it bootstraps: the process's EventEmitter protocol
//! and `gc` under `--expose-gc`.

use super::*;
use crate::modules::js::node_state;

/// The shared EventEmitter, and the process streams that take part in its protocol.
pub(super) fn install_event_emitter(context: &mut NativeContext<'_>) -> Result<(), RootedError> {
    let event_data = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("event listener configuration missing"))?;
    let shape_key = crate::modules::js::get(context, event_data, "shapeKey")?;
    let capture_key = crate::modules::js::get(context, event_data, "captureKey")?;
    let _ = (shape_key, capture_key);
    crate::modules::event_emitter_shared_vm::install_class(context, event_data)?;
    crate::modules::event_constructor_shared_vm::install(context)?;
    crate::modules::event_emitter_shared_vm::initialize(context)?;
    crate::modules::event_limits_shared_vm::initialize(context)?;
    // Native stdio writes still participate in the shared EventEmitter
    // protocol; consumers such as util.styleText validate that protocol.
    let global = context.global_root()?;
    let key = context.string_rooted("__nodeEventEmitter");
    let emitter = context.get_property_rooted(global, key)?;
    let key = context.string_rooted("prototype");
    let prototype = context.get_property_rooted(emitter, key)?;
    let key = context.string_rooted("process");
    let process = context.get_property_rooted(global, key)?;
    for name in ["stdout", "stderr"] {
        let key = context.string_rooted(name);
        let stream = context.get_property_rooted(process, key)?;
        context.set_prototype_rooted(stream, prototype)?;
    }
    crate::modules::process_prototype::inherit_emitter(context, process, prototype)?;
    context.call_rooted(emitter, process, &[])?;
    let key = context.string_rooted("on");
    let on = context.get_property_rooted(process, key)?;
    start_listening_on_signal_listeners(context, on, process)?;
    Ok(())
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
            crate::host::shared_vm::operation!("processStartListeningSignal"),
            "startListeningIfSignal",
        ),
        (
            "removeListener",
            crate::host::shared_vm::operation!("processStopListeningSignal"),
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
        let gc = context.host_function(crate::host::shared_vm::operation!("gc"))?;
        let key = context.string_rooted("gc");
        let global = context.global_root()?;
        context.define_data_property_rooted(global, key, gc, true, true, false)?;
    }
    Ok(())
}
