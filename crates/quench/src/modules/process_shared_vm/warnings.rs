//! Process events and warnings: emitting process events, the warning policy and rejection warnings.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attr, Attrs, DataValue, Key, Member,
};
use crate::modules::js::node_state;

fn call_process_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    event_name: &str,
    args: &[RootId],
) -> Result<Option<RootId>, String> {
    let Some(process) = shared_process_root(runtime) else {
        return Ok(None);
    };
    let event = runtime.string_rooted(event_name);
    let emit = get_rooted_property(runtime, program, process, "emit");
    let emit = match emit {
        Ok(emit) => emit,
        Err(error) => {
            runtime.release_root(event);
            return Err(error);
        }
    };
    let mut event_args = Vec::with_capacity(args.len() + 1);
    event_args.push(event);
    event_args.extend_from_slice(args);
    let emitted = runtime.call_rooted(emit, process, &event_args);
    runtime.release_root(emit);
    runtime.release_root(event);
    let emitted = emitted.map_err(|error| rooted_error_message(runtime, program, error))?;
    Ok(Some(emitted))
}

pub(super) fn emit_process_event(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    event_name: &str,
    args: &[RootId],
) -> Result<bool, String> {
    let Some(emitted) = call_process_event(runtime, program, event_name, args)? else {
        return Ok(false);
    };
    let handled = runtime
        .truthy_rooted(emitted)
        .map_err(|error| runtime.format_error(program, &error));
    runtime.release_root(emitted);
    handled
}

pub(super) fn schedule_unhandled_rejection_warnings(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    id: u64,
    reason: RootId,
) -> Result<(), String> {
    let stack = own_stack_string(runtime, program, reason).unwrap_or_default();
    let message = match &stack {
        Some(stack) => stack.clone(),
        None => detail_string_rooted(runtime, program, reason)?,
    };
    schedule_unhandled_rejection_warnings_with_message(
        runtime,
        program,
        id,
        &message,
        stack.as_deref(),
    )
}

fn schedule_unhandled_rejection_warnings_with_message(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    id: u64,
    message: &str,
    stack: Option<&str>,
) -> Result<(), String> {
    schedule_rejection_warning(
        runtime,
        program,
        "UnhandledPromiseRejectionWarning",
        message,
        WarningPayload::Message,
    )?;
    schedule_unhandled_rejection_note(runtime, program, id, stack)
}

fn schedule_unhandled_rejection_note(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    id: u64,
    stack: Option<&str>,
) -> Result<(), String> {
    let message = format!(
        "Unhandled promise rejection. This error originated either by throwing inside of an async function without a catch block, or by rejecting a promise which was not handled with .catch(). {UNHANDLED_REJECTION_CLI_GUIDANCE} (rejection id: {id})"
    );
    schedule_rejection_warning(
        runtime,
        program,
        "UnhandledPromiseRejectionWarning",
        &message,
        WarningPayload::Error { stack, id: None },
    )
}

pub(super) enum WarningPayload<'a> {
    Message,
    Error {
        stack: Option<&'a str>,
        id: Option<u64>,
    },
}

pub(super) fn schedule_rejection_warning(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    message: &str,
    payload_kind: WarningPayload<'_>,
) -> Result<(), String> {
    let Some(process) = shared_process_root(runtime) else {
        return Ok(());
    };
    let emit_warning = get_rooted_property(runtime, program, process, "emitWarning")?;
    let mut roots = vec![emit_warning];
    let result = (|| {
        let object_warning = matches!(payload_kind, WarningPayload::Error { .. });
        let payload = warning_payload(runtime, program, name, message, payload_kind, &mut roots)?;
        let args = if object_warning {
            vec![payload]
        } else {
            let name = runtime.string_rooted(name);
            roots.push(name);
            vec![payload, name]
        };
        let result = runtime
            .call_rooted(emit_warning, process, &args)
            .map_err(|error| rooted_error_message(runtime, program, error))?;
        runtime.release_root(result);
        Ok(())
    })();
    for root in roots {
        runtime.release_root(root);
    }
    result
}

fn warning_payload(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    message: &str,
    payload_kind: WarningPayload<'_>,
    roots: &mut Vec<RootId>,
) -> Result<RootId, String> {
    let WarningPayload::Error { stack, id } = payload_kind else {
        let message = runtime.string_rooted(message);
        roots.push(message);
        return Ok(message);
    };
    let warning = runtime
        .error_rooted(message)
        .map_err(|error| rooted_error_message(runtime, program, error))?;
    roots.push(warning);
    set_rooted_text_property(runtime, program, warning, "name", name)?;
    if let Some(stack) = stack {
        set_rooted_text_property(runtime, program, warning, "stack", stack)?;
    }
    if let Some(id) = id {
        set_shared_property(runtime, program, warning, "id", Value::number(id as f64))?;
    }
    Ok(warning)
}

/// Native startup state and the configured SDK own the warning listener together.
pub(crate) fn initialize_warning_policy(
    context: &mut NativeContext<'_>,
) -> Result<(), RootedError> {
    let state = node_state(context);
    let (process, options) = {
        let state = state.borrow();
        (
            state
                .process
                .module
                .ok_or_else(|| RootedError::host("process is not initialized"))?,
            state.config.cli.clone(),
        )
    };
    apply_warning_flag_defaults(context, process, &options)?;
    // `process.emitWarning` is made on its first read.
    let initializer = context.host_function(crate::host::shared_vm::operation!(
        "processEmitWarningInitialize",
    ))?;
    context.define_lazy_data_properties_rooted(process, &["emitWarning"], true, initializer)?;
    // The bootstrap reads the environment before any script can change `process.env`.
    let disabled = environment_is(context, "NODE_NO_WARNINGS", |value| value == "1");
    if options.enabled("--warnings") && !disabled {
        install_warning_listener(context, process)?;
    }
    if options.enabled("--permission") || options.enabled("--permission-audit") {
        emit_permission_warnings(context, process, &options)?;
    }
    if options.enabled("--pending-deprecation") {
        deprecate_process_binding(context, process)?;
    }
    Ok(())
}

/// The `--no-deprecation`, `--no-warnings` and trace/throw flags, defined on `process` when set.
fn apply_warning_flag_defaults(
    context: &mut NativeContext<'_>,
    process: RootId,
    options: &crate::modules::cli_options::CliOptions,
) -> Result<(), RootedError> {
    for (name, value) in [
        ("noDeprecation", !options.enabled("--deprecation")),
        ("noProcessWarnings", !options.enabled("--warnings")),
        ("traceProcessWarnings", options.enabled("--trace-warnings")),
        ("traceDeprecation", options.enabled("--trace-deprecation")),
        ("throwDeprecation", options.enabled("--throw-deprecation")),
    ] {
        if value {
            let key = context.string_rooted(name);
            let yes = context.boolean(true);
            install_members(
                context,
                process,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::of(&[Attr::Enumerable, Attr::Configurable]),
                &[yes],
            )?;
        }
    }
    Ok(())
}

/// Node's own listener, registered as `process.on` would (`_events.warning`, one
/// more event type) but made on the first read of that entry: by an emitted
/// warning or a look at the listeners. Most runs never warn.
fn install_warning_listener(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    use crate::modules::js::get;
    let events = get(context, process, "_events")?;
    let initializer = context.host_function(crate::host::shared_vm::operation!(
        "processWarningListenerInitialize"
    ))?;
    context.define_lazy_data_properties_rooted(events, &[WARNING_EVENT], true, initializer)?;
    let count = get(context, process, "_eventsCount")?;
    let count = context.to_number(count)? + 1.0;
    let count = context.number(count);
    let key = context.string_rooted("_eventsCount");
    context.set_property_rooted(process, key, count, process)?;
    Ok(())
}

/// The `--allow-ffi` permission warning is emitted only when this build has FFI support.
fn ffi_enabled_by_build(
    context: &mut NativeContext<'_>,
    process: RootId,
    options: &crate::modules::cli_options::CliOptions,
) -> Result<bool, RootedError> {
    use crate::modules::js::get;
    if !options.enabled("--allow-ffi") {
        return Ok(false);
    }
    let config = get(context, process, "config")?;
    let variables = get(context, config, "variables")?;
    let node_use_ffi = get(context, variables, "node_use_ffi")?;
    context.truthy_rooted(node_use_ffi)
}

/// The `--permission` and `--permission-audit` startup warnings, through `process.emitWarning`.
fn emit_permission_warnings(
    context: &mut NativeContext<'_>,
    process: RootId,
    options: &crate::modules::cli_options::CliOptions,
) -> Result<(), RootedError> {
    use crate::modules::js::get;
    // Permission startup warnings must be emitted after the process
    // warning listener is installed. Emitting them during the earlier
    // post-bootstrap permission projection loses them before Node's
    // warning pipeline is ready.
    let ffi_enabled = ffi_enabled_by_build(context, process, options)?;
    let permission_warnings = [
        ("--allow-addons", "PERM0001", true),
        ("--allow-child-process", "PERM0002", true),
        ("--allow-ffi", "PERM0003", ffi_enabled),
        ("--allow-inspector", "PERM0004", true),
        ("--allow-wasi", "PERM0005", true),
        ("--allow-worker", "PERM0006", true),
        ("--allow-openssl-store", "PERM0007", true),
    ];
    let emit_warning = get(context, process, "emitWarning")?;
    let warning_type = context.string_rooted("SecurityWarning");
    for (flag, code, enabled) in permission_warnings {
        if enabled && options.enabled(flag) {
            let message = context.string_rooted(&format!(
                "The flag {flag} must be used with extreme caution. It could invalidate the permission model."
            ));
            let code = context.string_rooted(code);
            context.call_rooted(emit_warning, process, &[message, warning_type, code])?;
        }
    }
    Ok(())
}

/// `--pending-deprecation`: `process.binding` becomes the DEP0111 deprecated export.
fn deprecate_process_binding(
    context: &mut NativeContext<'_>,
    process: RootId,
) -> Result<(), RootedError> {
    use crate::modules::js::get;
    let binding = get(context, process, "binding")?;
    let binding = super::super::util_module_shared_vm::deprecated_export(
        context,
        binding,
        (
            "DEP0111",
            "process.binding() is deprecated. Please use public APIs instead.",
        ),
    )?;
    install(context, process, "binding", binding)
}

/// Defines `process.emitWarning` (`process_warning_shared_vm`).
pub(crate) fn initialize_emit_warning(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let emit_warning = crate::modules::process_warning_shared_vm::emit_warning(context)?;
    let key = context.string_rooted("emitWarning");
    install_members(
        context,
        process,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[emit_warning],
    )?;
    Ok(context.undefined())
}

/// The event the default warning listener is registered for.
const WARNING_EVENT: &str = "warning";

/// Installs the default `warning` listener, Node's `onWarning` (`process_warning_shared_vm`),
/// as the `process._events` entry `initialize_warning_policy` deferred.
pub(crate) fn initialize_warning_listener(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    use crate::modules::js::get;
    let process = node_state(context)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    let listener = crate::modules::process_warning_shared_vm::on_warning(context)?;
    let events = get(context, process, "_events")?;
    let key = context.string_rooted(WARNING_EVENT);
    install_members(
        context,
        events,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[listener],
    )?;
    Ok(context.undefined())
}
