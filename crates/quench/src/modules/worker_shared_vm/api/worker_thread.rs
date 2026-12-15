//! `Worker` construction: its entry, launch request, output streams and resource, and the
//! worker record's getters.

use super::channels::*;
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

pub(super) fn worker_record(c: &mut Context<'_>, receiver: RootId) -> Result<RootId, RootedError> {
    let class = member(c, member::WORKER)?;
    let record = slot(c, receiver)?;
    match record {
        Some(record) if c.instance_of_rooted(receiver, class)? => Ok(record),
        _ => {
            let error = c.type_error_rooted("Illegal invocation")?;
            Err(c.throw(error))
        }
    }
}

pub(crate) fn worker_getter(
    c: &mut Context<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let index = c.host_function_data()?;
    let index = c.to_number(index)? as usize;
    let record = worker_record(c, receiver)?;
    match WORKER_GETTERS.get(index).copied() {
        Some("threadId") => get(c, record, worker::THREAD_ID),
        Some("threadName") => Ok(c.string_rooted(WORKER_THREAD_NAME)),
        Some("stdout") => get(c, record, worker::STDOUT),
        Some("stderr") => get(c, record, worker::STDERR),
        Some("resourceLimits") => c.object_rooted(),
        _ => Ok(c.null()),
    }
}

/// A Worker method Quench answers as Node does for a worker no longer running.
pub(crate) fn worker_not_running(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let error = throw_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::WORKER_NOT_RUNNING,
        "Worker instance not running",
    );
    let promise = c.pending_promise_rooted()?;
    if let Some(reason) = error.exception {
        c.reject_promise_rooted(promise, reason)?;
        return Ok(promise);
    }
    Err(error)
}

/// The worker entry `new Worker(filename, options)` names: an eval source, or an absolute path.
pub(super) fn worker_entry(
    c: &mut Context<'_>,
    filename: RootId,
    is_eval: bool,
) -> Result<String, RootedError> {
    let url = crate::host::shared_vm::commonjs::url_module(c)?;
    let url_class = get(c, url, "URL")?;
    if c.is_object_rooted(filename)? && c.instance_of_rooted(filename, url_class)? {
        return file_url_entry(c, url, filename);
    }
    let Some(text) = c.string_text(filename)? else {
        return Err(argument_type_error_with_expected(
            c,
            filename,
            "filename",
            "of type string or an instance of URL",
        )?);
    };
    if is_eval {
        return Ok(text);
    }
    path_entry(c, &text)
}

/// The path of a `file:` URL worker entry.
pub(super) fn file_url_entry(
    c: &mut Context<'_>,
    url: RootId,
    filename: RootId,
) -> Result<String, RootedError> {
    let protocol = get(c, filename, "protocol")?;
    if c.string_text(protocol)?.as_deref() != Some(crate::host::shared_vm::FILE_SCHEME) {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::WORKER_UNSUPPORTED_OPERATION,
            "Unsupported Worker URL protocol",
        ));
    }
    let to_path = get(c, url, "fileURLToPath")?;
    let path = c.call_rooted(to_path, url, &[filename])?;
    c.to_string(path)
}

/// A path worker entry: absolute, or relative with a `./` or `../` prefix, resolved.
pub(super) fn path_entry(c: &mut Context<'_>, text: &str) -> Result<String, RootedError> {
    let path = crate::host::shared_vm::commonjs::path_module(c)?;
    let absolute = std::path::Path::new(text).is_absolute();
    if !absolute
        && !RELATIVE_PREFIXES
            .iter()
            .any(|prefix| text.starts_with(prefix))
    {
        let message = format!(
            "The worker script or module filename must be an absolute path or a relative path starting with './' or '../'. Received \"{text}\""
        );
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::WORKER_PATH,
            &message,
        ));
    }
    let text_root = c.string_rooted(text);
    let resolved = call_method(c, path, "resolve", &[text_root])?;
    c.to_string(resolved)
}

pub(super) fn string_list(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
) -> Result<Option<Vec<String>>, RootedError> {
    let list = get(c, options, name)?;
    if is_undefined(c, list) {
        return Ok(None);
    }
    if !c.is_array_rooted(list)? {
        return Err(argument_type_error(
            c,
            list,
            &format!("options.{name}"),
            "Array",
        )?);
    }
    let mut strings = Vec::new();
    for value in c.array_like_values_rooted(list)? {
        strings.push(c.to_string(value)?);
    }
    Ok(Some(strings))
}

pub(super) fn share_env(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let key = c.string_rooted(SHARE_ENV_KEY);
    call_method(c, symbol, "for", &[key])
}

/// The worker's environment: `options.env`, or its parent's for `SHARE_ENV` and nullish.
pub(super) fn worker_env(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<Vec<(String, String)>, RootedError> {
    let env = get(c, options, "env")?;
    let shared = share_env(c)?;
    let source = if is_nullish(c, env) || c.strict_equal_rooted(env, shared)? {
        let process = node_state(c)
            .borrow()
            .process
            .module
            .ok_or_else(|| RootedError::host("process is not initialized"))?;
        get(c, process, "env")?
    } else if c.is_object_rooted(env)? {
        env
    } else {
        let received = crate::modules::util_shared_vm::argument_type_description(c, env)?;
        let message = format!(
            "The \"options.env\" property must be of type object or one of undefined, null, or worker_threads.SHARE_ENV. Received {received}"
        );
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            &message,
        ));
    };
    let mut pairs = Vec::new();
    for key in c.enumerable_own_keys_rooted(source, false, true)? {
        let value = c.get_property_rooted(source, key)?;
        pairs.push((c.to_string(key)?, c.to_string(value)?));
    }
    Ok(pairs)
}

/// A Readable the worker's output is pushed to.
pub(super) fn output_stream(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let stream = crate::host::shared_vm::commonjs::stream_module(c)?;
    let readable = get(c, stream, "Readable")?;
    let options = c.object_rooted()?;
    let read = c.host_function_named(crate::host::shared_vm::operation!("streamNop"), "read")?;
    put(c, options, "read", read)?;
    c.construct_rooted(readable, readable, &[options])
}

/// `new Worker(filename, options)`.
pub(crate) fn worker_constructor(
    c: &mut Context<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, member::WORKER, None)?;
    let emitter = crate::host::shared_vm::commonjs::events_module(c)?;
    c.call_rooted(emitter, receiver, &[])?;
    // Node reads the options' members without validating the options themselves.
    let options = arg(c, args, 1);
    let options = if c.is_object_rooted(options)? {
        options
    } else {
        c.object_rooted()?
    };
    let is_eval = get(c, options, "eval")?;
    let is_eval = c.truthy_rooted(is_eval)?;
    let filename = arg(c, args, 0);
    let entry = worker_entry(c, filename, is_eval)?;
    let launch = worker_launch(c, options, entry, is_eval)?;
    let (thread_id, port) = super::super::start_worker(c, receiver, launch)?;
    let record = worker_record_of(c, thread_id, port)?;
    let process = node_state(c)
        .borrow()
        .process
        .module
        .ok_or_else(|| RootedError::host("process is not initialized"))?;
    attach_output(c, record, options, process)?;
    set_slot(c, receiver, record)?;
    link_resource(c, receiver, record, port)?;
    Ok(receiver)
}

/// The launch request `new Worker` makes: the entry, its arguments, environment and transfers.
pub(super) fn worker_launch(
    c: &mut Context<'_>,
    options: RootId,
    entry: String,
    is_eval: bool,
) -> Result<super::super::workers::WorkerStart, RootedError> {
    let argv = string_list(c, options, "argv")?.unwrap_or_default();
    let exec_argv = string_list(c, options, "execArgv")?;
    let env = worker_env(c, options)?;
    let list = get(c, options, "transferList")?;
    let items = transfer_list(c, list, false)?;
    let transfers = split_transfers(c, items)?;
    let data = get(c, options, "workerData")?;
    let environment = member(c, member::ENVIRONMENT)?;
    Ok(super::super::workers::WorkerStart {
        entry,
        is_eval,
        argv,
        exec_argv,
        env,
        data,
        transfers,
        environment,
    })
}

/// The record a started worker's object keeps: its thread id, parent-side port and ref state.
pub(super) fn worker_record_of(
    c: &mut Context<'_>,
    thread_id: u64,
    port: RootId,
) -> Result<RootId, RootedError> {
    let record = c.null_object_rooted()?;
    let thread_id = c.number(thread_id as f64);
    put(c, record, worker::THREAD_ID, thread_id)?;
    put(c, record, worker::PORT, port)?;
    let yes = c.boolean(true);
    put(c, record, worker::REFERENCED, yes)?;
    Ok(record)
}

/// Attaches stdout and stderr: readables the worker pushes to, piped to the parent's own
/// stream unless the options capture them.
pub(super) fn attach_output(
    c: &mut Context<'_>,
    record: RootId,
    options: RootId,
    process: RootId,
) -> Result<(), RootedError> {
    for (name, option) in [(worker::STDOUT, "stdout"), (worker::STDERR, "stderr")] {
        let stream = output_stream(c)?;
        put(c, record, name, stream)?;
        let captured = get(c, options, option)?;
        if !c.truthy_rooted(captured)? {
            let destination = get(c, process, option)?;
            let write = get(c, destination, "write")?;
            let bound = call_method(c, write, "bind", &[destination])?;
            crate::modules::stream_shared_vm::on(c, stream, "data", bound)?;
        }
    }
    Ok(())
}

/// The worker's resource for async hooks, and the forwarding of its port's events.
pub(super) fn link_resource(
    c: &mut Context<'_>,
    receiver: RootId,
    record: RootId,
    port: RootId,
) -> Result<(), RootedError> {
    let resource = c.object_rooted()?;
    let has_ref = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("workerResourceHasRef"),
        "hasRef",
        record,
    )?;
    put(c, resource, "hasRef", has_ref)?;
    emit_init(c, resource, WORKER_RESOURCE)?;
    for event in ["message", "messageerror"] {
        let event_name = c.string_rooted(event);
        let data = c.array_rooted(&[receiver, event_name])?;
        let forward = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("workerForward"),
            "",
            data,
        )?;
        crate::modules::stream_shared_vm::on(c, port, event, forward)?;
    }
    port_unref(c, port, &[])?;
    Ok(())
}
