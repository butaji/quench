//! The guest hooks an output event reaches: each event is one `__quenchDispatch` call on the
//! child, with its payloads rooted for that call.
use super::*;

/// The payload an output event carries to its hook.
pub(super) enum Payload {
    None,
    Bytes(Vec<u8>),
    Index(usize),
}

fn payload_root(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    payload: Payload,
) -> Result<RootId, String> {
    Ok(match payload {
        Payload::None => runtime.root(quench_runtime::Value::NULL),
        Payload::Bytes(bytes) => runtime
            .uint8_array_from_rooted(bytes)
            .map_err(|error| error.to_string())?,
        Payload::Index(index) => runtime.root(quench_runtime::Value::number(index as f64)),
    })
}

/// Dispatches a byte, index or empty payload pair under `event`.
pub(super) fn dispatch(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    child: RootId,
    event: &str,
    value: Payload,
    value2: Payload,
) -> Result<(), String> {
    let event = runtime.string_rooted(event);
    let value = payload_root(runtime, value)?;
    let value2 = payload_root(runtime, value2)?;
    invoke_dispatch(runtime, program, child, &[event, value, value2])
}

/// Dispatches an exit's `event` with its code and signal, each `null` when absent.
pub(super) fn dispatch_exit(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    child: RootId,
    event: &str,
    code: Option<i32>,
    signal: Option<&str>,
) -> Result<(), String> {
    let event = runtime.string_rooted(event);
    let code = match code {
        Some(code) => runtime.root(quench_runtime::Value::number(code as f64)),
        None => runtime.root(quench_runtime::Value::NULL),
    };
    let signal = match signal {
        Some(signal) => runtime.string_rooted(signal),
        None => runtime.root(quench_runtime::Value::NULL),
    };
    invoke_dispatch(runtime, program, child, &[event, code, signal])
}

/// Calls the child's `__quenchDispatch` hook with `args`, then releases the hook and the args.
fn invoke_dispatch(
    runtime: &mut quench_runtime::Runtime<NodeHost>,
    program: &quench_runtime::ResidualProgram,
    child: RootId,
    args: &[RootId],
) -> Result<(), String> {
    let key = runtime.string_rooted("__quenchDispatch");
    let dispatch = runtime
        .get_property_rooted(child, key)
        .map_err(|error| runtime.format_error(program, &error.error))?;
    runtime.release_root(key);
    let result = runtime.call_rooted(dispatch, child, args);
    runtime.release_root(dispatch);
    for root in args {
        runtime.release_root(*root);
    }
    match result {
        Ok(result) => {
            runtime.release_root(result);
            Ok(())
        }
        Err(error) => {
            let message = runtime.format_error(program, &error.error);
            if let Some(exception) = error.exception {
                runtime.release_root(exception);
            }
            Err(message)
        }
    }
}
