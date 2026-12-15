//! Data for `process`'s lazily defined surface.

/// The `process` members defined on first access (`processSurfaceInitialize`).
pub(crate) const LAZY_MEMBERS: &[&str] = &[
    "getActiveResourcesInfo",
    "_getActiveRequests",
    "availableMemory",
    "constrainedMemory",
    "setSourceMapsEnabled",
    "abort",
    "sourceMapsEnabled",
    "debugPort",
    "allowedNodeEnvironmentFlags",
    "getBuiltinModule",
    "finalization",
    "permission",
    "resourceUsage",
    "memoryUsage",
    "cpuUsage",
    "threadCpuUsage",
    // Node's own wrapper over the native system call (`process_metrics_shared_vm`).
    "execve",
    "ref",
    "unref",
];

#[path = "process_surface/node_flags.rs"]
mod node_flags;
pub(crate) use node_flags::NODE_FLAGS;

use crate::modules::js::{get, node_state, Context};
use crate::modules::node_errors_shared_vm::codes::Code;
use crate::modules::node_errors_shared_vm::{throw_plain_coded, throw_plain_text_coded, Plain};
use quench_runtime::{RootId, RootedError};

/// The variable through which Node's start-up requests V8 coverage.
const V8_COVERAGE_ENV: &str = "NODE_V8_COVERAGE";

fn nullish(c: &mut Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .is_none_or(|value| value.is_undefined() || value.is_null())
}

/// The message and code of `--disable-proto=throw`'s accessor.
const PROTO_ACCESS_MESSAGE: &str = "Accessing Object.prototype.__proto__ is disabled";
const PROTO_ACCESS_CODE: Code = crate::modules::codes::PROTO_ACCESS;

/// What `--disable-proto[=]mode` asks of `Object.prototype.__proto__`.
fn disable_proto_mode(exec_argv: &[String]) -> Option<&str> {
    exec_argv.iter().enumerate().find_map(|(index, argument)| {
        match argument.strip_prefix("--disable-proto") {
            Some(rest) if rest.starts_with('=') => Some(&rest[1..]),
            Some("") => exec_argv.get(index + 1).map(String::as_str),
            _ => None,
        }
    })
}

/// Completes `process` after bootstrap: `--disable-proto`, its prototype chain through
/// `EventEmitter.prototype`, `Symbol.toStringTag`, and the defaults Node supplies.
/// Completes `process` after bootstrap: `--disable-proto`, its prototype chain through
/// `EventEmitter.prototype`, `Symbol.toStringTag`, and the defaults Node supplies.
pub(crate) fn initialize(c: &mut Context<'_>) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    if nullish(c, process) {
        return Ok(());
    }
    apply_disable_proto(c, global)?;
    default_tag(c, global, process)?;
    inherit_event_emitter(c, global, process)?;
    default_kill(c, process)?;
    // `execArgv` and `argv0` are the process identity's (`process_shared_vm::install_identity`).
    let features = ensure_features(c, process)?;
    warn_coverage_without_inspector(c, process, features)?;
    default_title(c, global, process)?;
    default_load_env_file(c, process)
}

/// `--disable-proto`: `Object.prototype.__proto__` is deleted, or throws when accessed.
fn apply_disable_proto(c: &mut Context<'_>, global: RootId) -> Result<(), RootedError> {
    let exec_argv = node_state(c).borrow().exec_argv.clone();
    let object = get(c, global, "Object")?;
    let object_prototype = get(c, object, "prototype")?;
    let proto_key = c.string_rooted("__proto__");
    match disable_proto_mode(&exec_argv) {
        Some("delete") => {
            c.delete_property_rooted(object_prototype, proto_key)?;
        }
        Some("throw") => define_proto_throw(c, object_prototype, proto_key)?,
        _ => {}
    }
    Ok(())
}

/// `--disable-proto=throw`: a non-enumerable, configurable `__proto__` accessor that throws.
fn define_proto_throw(
    c: &mut Context<'_>,
    object_prototype: RootId,
    proto_key: RootId,
) -> Result<(), RootedError> {
    let accessor = c.host_function(crate::host::shared_vm::operation!("processProtoAccess"))?;
    let descriptor = c.null_object_rooted()?;
    for name in ["get", "set"] {
        c.assign_named_property_rooted(descriptor, name, accessor)?;
    }
    let yes = c.boolean(true);
    let no = c.boolean(false);
    c.assign_named_property_rooted(descriptor, "configurable", yes)?;
    c.assign_named_property_rooted(descriptor, "enumerable", no)?;
    c.define_property_descriptor_rooted(object_prototype, proto_key, descriptor)?;
    Ok(())
}

/// `process[Symbol.toStringTag]` is `"process"` unless something set it.
fn default_tag(c: &mut Context<'_>, global: RootId, process: RootId) -> Result<(), RootedError> {
    let symbol = get(c, global, "Symbol")?;
    let tag_key = get(c, symbol, "toStringTag")?;
    let tag = c.get_property_rooted(process, tag_key)?;
    if !c.truthy_rooted(tag)? {
        let name = c.string_rooted("process");
        c.set_property_rooted(process, tag_key, name, process)?;
    }
    Ok(())
}

fn inherit_event_emitter(
    c: &mut Context<'_>,
    global: RootId,
    process: RootId,
) -> Result<(), RootedError> {
    let emitter = get(c, global, "__nodeEventEmitter")?;
    if c.is_object_rooted(emitter)? {
        let emitter_prototype = get(c, emitter, "prototype")?;
        super::process_prototype::inherit_emitter(c, process, emitter_prototype)?;
    }
    Ok(())
}

/// `process.kill` where the host did not define one.
fn default_kill(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let kill = get(c, process, "kill")?;
    if !c.truthy_rooted(kill)? {
        let kill = c.host_function_named(
            crate::host::shared_vm::operation!("processKillPortable"),
            "kill",
        )?;
        c.assign_named_property_rooted(process, "kill", kill)?;
    }
    Ok(())
}

/// `process.features`, created when absent, with `inspector` defaulting to `false`.
fn ensure_features(c: &mut Context<'_>, process: RootId) -> Result<RootId, RootedError> {
    let mut features = get(c, process, "features")?;
    if !c.truthy_rooted(features)? {
        features = c.object_rooted()?;
        c.assign_named_property_rooted(process, "features", features)?;
    }
    let inspector = get(c, features, "inspector")?;
    if nullish(c, inspector) {
        let no = c.boolean(false);
        c.assign_named_property_rooted(features, "inspector", no)?;
    }
    Ok(features)
}

/// Node's start-up coverage hook warns when NODE_V8_COVERAGE is requested without the
/// inspector profiler, then clears it so further children do not repeat the request.
/// The host answers whether it is requested, so a run without it never reads `process.env`,
/// whose first read copies the whole environment.
fn warn_coverage_without_inspector(
    c: &mut Context<'_>,
    process: RootId,
    features: RootId,
) -> Result<(), RootedError> {
    if !super::process_shared_vm::environment_names(c, V8_COVERAGE_ENV) {
        return Ok(());
    }
    let env = get(c, process, "env")?;
    let inspector = get(c, features, "inspector")?;
    if c.is_object_rooted(env)? && !c.truthy_rooted(inspector)? {
        emit_coverage_warning(c, process, env)?;
    }
    Ok(())
}

/// Warns that coverage could not be collected, then clears `NODE_V8_COVERAGE` from `env`.
fn emit_coverage_warning(
    c: &mut Context<'_>,
    process: RootId,
    env: RootId,
) -> Result<(), RootedError> {
    let emit = get(c, process, "emitWarning")?;
    let message = c.string_rooted("The inspector is disabled, coverage could not be collected");
    let kind = c.string_rooted("Warning");
    c.call_rooted(emit, process, &[message, kind])?;
    let empty = c.string_rooted("");
    c.assign_named_property_rooted(env, V8_COVERAGE_ENV, empty)?;
    Ok(())
}

/// `process.title`: the CLI's title, else the current title, else `node`.
fn default_title(c: &mut Context<'_>, global: RootId, process: RootId) -> Result<(), RootedError> {
    let cli_title_key = c.string_rooted("__quench_cli_title");
    let cli_title = c.get_property_rooted(global, cli_title_key)?;
    let title = if c.truthy_rooted(cli_title)? {
        cli_title
    } else {
        let current = get(c, process, "title")?;
        if c.truthy_rooted(current)? {
            current
        } else {
            c.string_rooted("node")
        }
    };
    c.assign_named_property_rooted(process, "title", title)?;
    c.delete_property_rooted(global, cli_title_key)?;
    Ok(())
}

/// `process.loadEnvFile` where the host provides none.
fn default_load_env_file(c: &mut Context<'_>, process: RootId) -> Result<(), RootedError> {
    let load_env_file = get(c, process, "loadEnvFile")?;
    if !c.truthy_rooted(load_env_file)? {
        let function = c.host_function_named(
            crate::host::shared_vm::operation!("processLoadEnvFileNone"),
            "",
        )?;
        c.assign_named_property_rooted(process, "loadEnvFile", function)?;
    }
    Ok(())
}

/// `process`'s constructor: Node's is not meant to be called; it does nothing.
pub(crate) fn constructor(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// `--disable-proto=throw`'s `__proto__` accessor.
pub(crate) fn proto_access(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Err(throw_plain_coded(
        c,
        Plain::Error,
        PROTO_ACCESS_CODE,
        PROTO_ACCESS_MESSAGE,
    ))
}

/// `process.loadEnvFile` where the host provides none.
pub(crate) fn load_env_file_none(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// The signals `process.kill` names where the host has no signal table.
const PORTABLE_SIGNALS: &[(&str, f64)] = &[
    ("SIGHUP", 1.0),
    ("SIGINT", 2.0),
    ("SIGQUIT", 3.0),
    ("SIGKILL", 9.0),
    ("SIGTERM", 15.0),
];
/// The errno names `process._kill` reports.
const KILL_ERRORS: &[(f64, &str)] = &[
    (1.0, "EPERM"),
    (2.0, "ENOENT"),
    (3.0, "ESRCH"),
    (13.0, "EACCES"),
    (22.0, "EINVAL"),
];

/// `process.kill(pid[, signal])` over `process._kill`, where the host has no signal table.
pub(crate) fn kill_portable(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let pid = args.first().copied().unwrap_or(missing);
    check_pid(c, pid)?;
    let signal = args.get(1).copied().unwrap_or(missing);
    let number = portable_signal_number(c, signal)?;
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let raw_kill = get(c, process, "_kill")?;
    let number = c.number(number);
    let result = c.call_rooted(raw_kill, process, &[pid, number])?;
    if c.truthy_rooted(result)? {
        return Err(kill_failure(c, result));
    }
    Ok(c.boolean(true))
}

/// Throws the argument error unless `pid` is a whole number within the `i32` range; a numeric
/// string counts.
fn check_pid(c: &mut Context<'_>, pid: RootId) -> Result<(), RootedError> {
    let pid_number = match c.rooted_value(pid) {
        Some(value) if value.as_number().is_some() => value.as_number(),
        _ => c
            .string_text(pid)?
            .filter(|text| !text.is_empty())
            .map(|text| text.trim().parse::<f64>().unwrap_or(f64::NAN)),
    }
    .unwrap_or(f64::NAN);
    if pid_number.fract() != 0.0
        || !(f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&pid_number)
    {
        return Err(super::util_shared_vm::argument_type_error_with_expected(
            c,
            pid,
            "pid",
            "of type number",
        )?);
    }
    Ok(())
}

/// The signal number `process.kill` sends: a whole number, or a name from `PORTABLE_SIGNALS`
/// (`SIGTERM` when absent).
fn portable_signal_number(c: &mut Context<'_>, signal: RootId) -> Result<f64, RootedError> {
    if let Some(number) = c
        .rooted_value(signal)
        .and_then(|value| value.as_number())
        .filter(|number| number.fract() == 0.0)
    {
        return Ok(number);
    }
    let name = if c.truthy_rooted(signal)? {
        c.to_string(signal)?
    } else {
        "SIGTERM".to_owned()
    };
    match PORTABLE_SIGNALS.iter().find(|(signal, _)| *signal == name) {
        Some((_, number)) => Ok(*number),
        None => Err(throw_plain_coded(
            c,
            Plain::TypeError,
            crate::modules::codes::UNKNOWN_SIGNAL,
            &format!("Unknown signal: {name}"),
        )),
    }
}

/// The error `process._kill` reports for the errno it returned.
fn kill_failure(c: &mut Context<'_>, result: RootId) -> RootedError {
    let errno = c
        .rooted_value(result)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN);
    let name = KILL_ERRORS
        .iter()
        .find(|(code, _)| *code == errno)
        .map_or("UNKNOWN", |(_, name)| *name);
    throw_plain_text_coded(c, Plain::Error, name, &format!("kill {name}"))
}
