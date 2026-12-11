//! The `readline` and `readline/promises` module objects.

use super::install::{base_interface, named_method};
use super::legacy::legacy_interface;
use super::{MODULE_CACHE, PROMISES_CACHE, text};
use crate::modules::js::{Context, Outcome, get, node_state};
use crate::modules::stream_shared_vm::inherit;
use quench_runtime::{RootId, RootedError};

fn define_function(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    data: Option<RootId>,
) -> Result<(), RootedError> {
    let function = match data {
        Some(data) => c.host_function_named_with_data(operation, name, data)?,
        None => c.host_function_named(operation, name)?,
    };
    let key = text(c, name);
    c.define_data_property_rooted(target, key, function, true, true, true)?;
    Ok(())
}

/// The functions `readline` exports: the line helpers, then the cursor and keypress commands.
/// `createInterface` closes over the `Interface` class.
fn define_module_functions(
    c: &mut Context<'_>,
    module: RootId,
    interface: RootId,
) -> Result<(), RootedError> {
    for (name, operation, data) in [
        (
            "clearLine",
            crate::host::shared_vm::operation!("readlineClearLine"),
            None,
        ),
        (
            "clearScreenDown",
            crate::host::shared_vm::operation!("readlineClearScreenDown"),
            None,
        ),
        (
            "createInterface",
            crate::host::shared_vm::operation!("readlineCreateInterface"),
            Some(interface),
        ),
    ] {
        define_function(c, module, name, operation, data)?;
    }
    define_module_commands(c, module)
}

/// The cursor and keypress commands `readline` exports.
fn define_module_commands(c: &mut Context<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "cursorTo",
            crate::host::shared_vm::operation!("readlineCursorTo"),
        ),
        (
            "emitKeypressEvents",
            crate::host::shared_vm::operation!("readlineEmitKeypressEvents"),
        ),
        (
            "moveCursor",
            crate::host::shared_vm::operation!("readlineMoveCursorCommand"),
        ),
    ] {
        define_function(c, module, name, operation, None)?;
    }
    Ok(())
}

/// `readline`.
pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let shared = node_state(c);
    if let Some(module) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(MODULE_CACHE)
        .copied()
    {
        return Ok(module);
    }
    let base = base_interface(c)?;
    let interface = legacy_interface(c, base)?;
    let module = c.object_rooted()?;
    let key = text(c, "Interface");
    c.define_data_property_rooted(module, key, interface, true, true, true)?;
    define_module_functions(c, module, interface)?;
    let promises = promises_module(c)?;
    let key = text(c, "promises");
    c.define_data_property_rooted(module, key, promises, true, true, true)?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(MODULE_CACHE.to_owned(), retained);
    Ok(module)
}

/// The `Readline` class of `readline/promises`, with the cursor commands on its prototype.
fn promises_readline_class(c: &mut Context<'_>) -> Outcome {
    let readline = c.host_constructor_named(
        crate::host::shared_vm::operation!("readlineReadline"),
        "Readline",
    )?;
    let readline_prototype = get(c, readline, "prototype")?;
    for (name, operation) in [
        (
            "cursorTo",
            crate::host::shared_vm::operation!("readlineReadlineCursorTo"),
        ),
        (
            "moveCursor",
            crate::host::shared_vm::operation!("readlineReadlineMoveCursor"),
        ),
        (
            "clearLine",
            crate::host::shared_vm::operation!("readlineReadlineClearLine"),
        ),
        (
            "clearScreenDown",
            crate::host::shared_vm::operation!("readlineReadlineClearScreenDown"),
        ),
        (
            "commit",
            crate::host::shared_vm::operation!("readlineReadlineCommit"),
        ),
        (
            "rollback",
            crate::host::shared_vm::operation!("readlineReadlineRollback"),
        ),
    ] {
        named_method(c, readline_prototype, name, operation, false)?;
    }
    Ok(readline)
}

/// The `readline/promises` `Interface` constructor: a readline interface whose `question` returns a promise.
fn promises_interface(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let base = base_interface(c)?;
    let interface = c.host_constructor_named(
        crate::host::shared_vm::operation!("readlinePromisesConstructor"),
        "Interface",
    )?;
    let prototype = inherit(c, interface, base)?;
    named_method(
        c,
        prototype,
        "question",
        crate::host::shared_vm::operation!("readlineQuestionPromise"),
        false,
    )?;
    Ok(interface)
}

/// `readline/promises`.
pub(crate) fn promises_module(c: &mut Context<'_>) -> Outcome {
    let shared = node_state(c);
    if let Some(module) = shared
        .borrow()
        .apis
        .builtin_cache
        .get(PROMISES_CACHE)
        .copied()
    {
        return Ok(module);
    }
    let interface = promises_interface(c)?;
    let readline = promises_readline_class(c)?;
    let module = c.object_rooted()?;
    let key = text(c, "Interface");
    c.define_data_property_rooted(module, key, interface, true, true, true)?;
    let key = text(c, "Readline");
    c.define_data_property_rooted(module, key, readline, true, true, true)?;
    define_function(
        c,
        module,
        "createInterface",
        crate::host::shared_vm::operation!("readlineCreateInterface"),
        Some(interface),
    )?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(PROMISES_CACHE.to_owned(), retained);
    Ok(module)
}
