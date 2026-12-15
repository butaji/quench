//! `util.debuglog` (lib/internal/util/debuglog.js): loggers a `NODE_DEBUG` pattern enables.
use crate::modules::host_members::{define_data, define_value};
use super::util_module_shared_vm::{process, type_of};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::js::{ENUMERABLE_CONFIGURABLE, Context, accessor, arg, get};
use crate::modules::util_inspect_shared_vm as inspect;
use quench_runtime::{RootId, RootedError, ValueType};
use crate::host::shared_vm::operation;

/// `util.debuglog(set, cb)`: a logger enabled by `NODE_DEBUG`.
pub(crate) fn debuglog(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let set = arg(c, args, 0);
    let callback = arg(c, args, 1);
    let state = c.null_object_rooted()?;
    define_data(c, state, &[(Key::Name("set"), set)], Attrs::ENUMERABLE)?;
    define_data(c, state, &[(Key::Name("callback"), callback)], Attrs::ENUMERABLE)?;
    let logger = c.host_function_named_with_data(
        operation!("utilDebugLogger"),
        "logger",
        state,
    )?;
    let getter = c.host_function_named_with_data(
        operation!("utilDebugEnabled"),
        "get",
        state,
    )?;
    accessor(c, logger, Key::Name("enabled"), getter, None, ENUMERABLE_CONFIGURABLE)?;
    Ok(logger)
}

/// Whether `NODE_DEBUG` (a comma list of case-insensitive `*` patterns) names `set`.
fn debug_enabled(set: &str) -> bool {
    let Ok(patterns) = std::env::var("NODE_DEBUG") else {
        return false;
    };
    patterns
        .split(',')
        .any(|pattern| wildcard_match(&pattern.to_uppercase(), set))
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, tail)) => {
            text.starts_with(head)
                && (head.len()..=text.len()).any(|start| {
                    text.is_char_boundary(start) && wildcard_match(tail, &text[start..])
                })
        }
    }
}

fn debug_set(c: &mut Context<'_>, state: RootId) -> Result<String, RootedError> {
    let set = get(c, state, "set")?;
    Ok(c.to_string(set)?.to_uppercase())
}

pub(crate) fn debug_enabled_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let set = debug_set(c, state)?;
    Ok(c.boolean(debug_enabled(&set)))
}

/// The logger: on its first call it resolves the set's implementation and hands it to the
/// callback; an enabled set writes `SET pid: message` to stderr.
pub(crate) fn debug_logger(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let state = c.host_function_data()?;
    let set = debug_set(c, state)?;
    let implementations = inspect::primordial(c, "debugImpls")?;
    let mut implementation = get(c, implementations, &set)?;
    if type_of(c, implementation) == ValueType::Undefined {
        let set_root = c.string_rooted(&set);
        implementation = if debug_enabled(&set) {
            c.host_function_named_with_data(
                operation!("utilDebugWrite"),
                "debug",
                set_root,
            )?
        } else {
            c.host_function_named(operation!("utilNoop"), "noop")?
        };
        define_value(c, implementations, &set, implementation, Attrs::ENUMERABLE)?;
    }
    announce_initialized(c, state, implementation)?;
    let undefined = c.undefined();
    c.call_rooted(implementation, undefined, args)
}

/// Creates the set's implementation, a writer when the set is enabled and a no-op otherwise,
/// and records it in `implementations`.
fn install_implementation(
    c: &mut Context<'_>,
    implementations: RootId,
    set: &str,
) -> Result<RootId, RootedError> {
    let implementation = if debug_enabled(set) {
        let set_root = c.string_rooted(set);
        c.host_function_named_with_data(
            crate::host::shared_vm::operation!("utilDebugWrite"),
            "debug",
            set_root,
        )?
    } else {
        c.host_function_named(crate::host::shared_vm::operation!("utilNoop"), "noop")?
    };
    let install_key = c.string_rooted(set);
    define_data(
        c,
        implementations,
        &[(Key::Rooted(install_key), implementation)],
        Attrs::ENUMERABLE,
    )?;
    Ok(implementation)
}

/// On the first call, marks the logger initialized and passes `implementation` to its
/// `callback`, if one is callable.
fn announce_initialized(
    c: &mut Context<'_>,
    state: RootId,
    implementation: RootId,
) -> Result<(), RootedError> {
    let initialized = get(c, state, "initialized")?;
    if !c.truthy_rooted(initialized)? {
        let yes = c.boolean(true);
        define_data(c, state, &[(Key::Name("initialized"), yes)], Attrs::ENUMERABLE)?;
        let callback = get(c, state, "callback")?;
        if c.is_callable_rooted(callback)? {
            let undefined = c.undefined();
            c.call_rooted(callback, undefined, &[implementation])?;
        }
    }
    Ok(())
}

pub(crate) fn noop(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Result<RootId, RootedError> {
    Ok(c.undefined())
}

/// An enabled set's `debug(...args)`.
pub(crate) fn debug_write(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let set = c.host_function_data()?;
    let set = c.to_string(set)?;
    let process = process(c)?;
    let stderr = get(c, process, "stderr")?;
    let colors = super::util_style_shared_vm::should_colorize(c, stderr)?;
    let options = c.object_rooted()?;
    let colors_root = c.boolean(colors);
    define_data(c, options, &[(Key::Name("colors"), colors_root)], Attrs::ENUMERABLE)?;
    let message = inspect::format_with_options(c, Some(options), args)?;
    let pid = get(c, process, "pid")?;
    let pid = inspect::format_with_options(c, Some(options), &[pid])?;
    let mut line = format!("{set} ").encode_utf16().collect::<Vec<_>>();
    line.extend(pid);
    line.extend(": ".encode_utf16());
    line.extend(message);
    line.push(u16::from(b'\n'));
    let line = c.string_units_rooted(&line);
    let write = get(c, stderr, "write")?;
    c.call_rooted(write, stderr, &[line])?;
    Ok(c.undefined())
}
