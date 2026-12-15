//! The REPL's context: `createContext()` (the global object, or a vm context holding the
//! globals, a console, `require` and the built-in modules), the lazily required built-ins,
//! and the `_` and `_error` accessors.
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{call_method, get, set, Context};
use quench_runtime::{RootId, RootedError};

const UNDERSCORE_DISABLED: &str = "Expression assignment to _ now disabled.\n";
const UNDERSCORE_ERROR_DISABLED: &str = "Expression assignment to _error now disabled.\n";

fn has_own(c: &mut Context<'_>, object: RootId, key: RootId) -> Result<bool, RootedError> {
    let descriptor = c.own_property_descriptor_rooted(object, key)?;
    Ok(!c
        .rooted_value(descriptor)
        .is_some_and(|value| value.is_undefined()))
}

/// `createContext()`: the global object, or a fresh vm context with the globals, a
/// console on the output, `require` and the built-in modules.
pub(crate) fn create_context(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let use_global = get(c, this, "useGlobal")?;
    let context = if c.truthy_rooted(use_global)? {
        global
    } else {
        new_vm_context(c, this, global)?
    };
    builtin_accessors(c, context)?;
    underscore_accessors(c, this, context)?;
    Ok(context)
}

/// A fresh vm context: the globals of `global` it lacks, its own `global`, a console on the
/// REPL's output, and `require`.
fn new_vm_context(
    c: &mut Context<'_>,
    this: RootId,
    global: RootId,
) -> Result<RootId, RootedError> {
    let vm = crate::host::shared_vm::commonjs::vm_module(c)?;
    let context = call_method(c, vm, "createContext", &[])?;
    copy_globals(c, context, global)?;
    install_members(
        c,
        context,
        &[Member::Data(Key::Name("global"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[context],
    )?;
    let console = crate::host::shared_vm::commonjs::console_module(c)?;
    let console_class = get(c, console, "Console")?;
    let output = get(c, this, "output")?;
    let console = c.construct_rooted(console_class, console_class, &[output])?;
    install_members(
        c,
        context,
        &[Member::Data(Key::Name("console"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[console],
    )?;
    let require = repl_require(c)?;
    install_members(
        c,
        context,
        &[Member::Data(Key::Name("require"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[require],
    )?;
    Ok(context)
}

/// Copies the globals of `global` the context lacks, except `console` and `global`. A lazy
/// global materializes when read, and one whose installer fails is absent from the context
/// as it would be from a script reading it.
fn copy_globals(c: &mut Context<'_>, context: RootId, global: RootId) -> Result<(), RootedError> {
    let names = c.own_keys_rooted(global)?;
    for name in names {
        if c.string_text(name)?
            .is_some_and(|name| name == "console" || name == "global")
        {
            continue;
        }
        if has_own(c, context, name)? {
            continue;
        }
        let Ok(descriptor) = c.own_property_descriptor_rooted(global, name) else {
            continue;
        };
        if c.is_object_rooted(descriptor)? {
            c.define_property_descriptor_rooted(context, name, descriptor)?;
        }
    }
    Ok(())
}

/// The `_` and `_error` accessors of `context`: configurable getters and setters that read
/// and write the REPL server `this`.
fn underscore_accessors(
    c: &mut Context<'_>,
    this: RootId,
    context: RootId,
) -> Result<(), RootedError> {
    for (name, getter, setter) in [
        (
            "_",
            marked_operation!("replUnderscoreGet"),
            marked_operation!("replUnderscoreSet"),
        ),
        (
            "_error",
            marked_operation!("replUnderscoreErrorGet"),
            marked_operation!("replUnderscoreErrorSet"),
        ),
    ] {
        let get_function = function(c, getter.id(), &format!("get {name}"), this)?;
        let set_function = function(c, setter.id(), &format!("set {name}"), this)?;
        let key = c.string_rooted(name);
        install_members(
            c,
            context,
            &[Member::AccessorValues {
                key: Key::Rooted(key),
                get: Some(0),
                set: Some(1),
            }],
            Attrs::CONFIGURABLE,
            &[get_function, set_function],
        )?;
    }
    Ok(())
}

/// Node's `addBuiltinLibsToObject`: each public built-in, required on first read.
fn builtin_accessors(c: &mut Context<'_>, context: RootId) -> Result<(), RootedError> {
    for name in crate::modules::module_shared_vm::BUILTIN_MODULES {
        if name.starts_with('_') || name.contains('/') || name.starts_with("node:") {
            continue;
        }
        let key = c.string_rooted(name);
        // An existing global (even one whose lazy installer fails) keeps its own value.
        if !matches!(has_own(c, context, key), Ok(false)) {
            continue;
        }
        let data = c.array_rooted(&[context, key])?;
        let getter = function(
            c,
            crate::host::shared_vm::operation!("replBuiltinGet"),
            "get",
            data,
        )?;
        let setter = function(
            c,
            crate::host::shared_vm::operation!("replBuiltinSet"),
            "set",
            data,
        )?;
        install_members(
            c,
            context,
            &[Member::AccessorValues {
                key: Key::Rooted(key),
                get: Some(0),
                set: Some(1),
            }],
            Attrs::CONFIGURABLE,
            &[getter, setter],
        )?;
    }
    Ok(())
}

fn replace_with_value(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let context = get(c, data, "0")?;
    let key = get(c, data, "1")?;
    install_members(
        c,
        context,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[value],
    )?;
    Ok(value)
}

pub(crate) fn builtin_get(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let key = get(c, data, "1")?;
    let require = repl_require(c)?;
    let undefined = c.undefined();
    let module = c.call_rooted(require, undefined, &[key])?;
    replace_with_value(c, module)
}

/// The REPL's `require`: Node's, relative to a `<repl>` module in the working directory.
fn repl_require(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let module = crate::host::shared_vm::commonjs::module_module(c)?;
    let path = std::env::current_dir()
        .unwrap_or_default()
        .join(REPL_MODULE);
    let path = c.string_rooted(&path.to_string_lossy());
    call_method(c, module, "createRequire", &[path])
}

pub(crate) fn builtin_set(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    replace_with_value(c, value)?;
    Ok(c.undefined())
}

fn underscore_get(c: &mut Context<'_>, field: &str) -> Result<RootId, RootedError> {
    let server = c.host_function_data()?;
    get(c, server, field)
}

fn underscore_set(
    c: &mut Context<'_>,
    args: &[RootId],
    flag: &str,
    field: &str,
    warning: &str,
) -> Result<RootId, RootedError> {
    let server = c.host_function_data()?;
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    set(c, server, field, value)?;
    let assigned = get(c, server, flag)?;
    if !c.truthy_rooted(assigned)? {
        let yes = c.boolean(true);
        set(c, server, flag, yes)?;
        write(c, server, warning)?;
    }
    Ok(c.undefined())
}

pub(crate) fn underscore_get_last(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    underscore_get(c, "last")
}

pub(crate) fn underscore_set_last(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    underscore_set(c, args, "underscoreAssigned", "last", UNDERSCORE_DISABLED)
}

pub(crate) fn underscore_get_error(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    underscore_get(c, "lastError")
}

pub(crate) fn underscore_set_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    underscore_set(
        c,
        args,
        "underscoreErrAssigned",
        "lastError",
        UNDERSCORE_ERROR_DISABLED,
    )
}

/// `resetContext()`: a fresh context, `_` unassigned, and the `reset` event.
pub(crate) fn reset_context(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let context = create_context(c, this, &[])?;
    set(c, this, "context", context)?;
    let no = c.boolean(false);
    set(c, this, "underscoreAssigned", no)?;
    let lines = c.array_rooted(&[])?;
    set(c, this, "lines", lines)?;
    let event = c.string_rooted("reset");
    call_method(c, this, "emit", &[event, context])?;
    Ok(c.undefined())
}
