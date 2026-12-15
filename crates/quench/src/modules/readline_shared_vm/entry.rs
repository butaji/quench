//! The `readline` and `readline/promises` module objects.

use crate::modules::event_target_shared_vm::{DataValue, Key};
use super::install::base_interface;
use super::legacy::legacy_interface;
use super::{MODULE_CACHE, PROMISES_CACHE, text};
use crate::modules::event_target_shared_vm::{Attrs, Member, Method, MethodData, install_members};
use crate::modules::js::{Context, Outcome, get, node_state};
use crate::modules::stream_shared_vm::inherit;
use quench_runtime::{RootId, RootedError};

/// The functions `readline` exports: the line helpers, then `createInterface` (its data is
/// the `Interface` class), then the cursor and keypress commands. All are enumerable.
const MODULE_FUNCTIONS: [Member; 6] = [
    Member::method(
        "clearLine",
        crate::host::shared_vm::marked_operation!("readlineClearLine"),
        MethodData::Plain,
    ),
    Member::method(
        "clearScreenDown",
        crate::host::shared_vm::marked_operation!("readlineClearScreenDown"),
        MethodData::Plain,
    ),
    Member::Method(Method::named(
        "createInterface",
        crate::host::shared_vm::marked_operation!("readlineCreateInterface"),
        MethodData::Capture(0),
    )),
    Member::method(
        "cursorTo",
        crate::host::shared_vm::marked_operation!("readlineCursorTo"),
        MethodData::Plain,
    ),
    Member::method(
        "emitKeypressEvents",
        crate::host::shared_vm::marked_operation!("readlineEmitKeypressEvents"),
        MethodData::Plain,
    ),
    Member::method(
        "moveCursor",
        crate::host::shared_vm::marked_operation!("readlineMoveCursorCommand"),
        MethodData::Plain,
    ),
];

/// `readline/promises`' `Readline` methods: the cursor commands and the commit and rollback
/// methods. All are hidden.
const PROMISES_READLINE_METHODS: [Member; 6] = [
    Member::method(
        "cursorTo",
        crate::host::shared_vm::marked_operation!("readlineReadlineCursorTo"),
        MethodData::Plain,
    ),
    Member::method(
        "moveCursor",
        crate::host::shared_vm::marked_operation!("readlineReadlineMoveCursor"),
        MethodData::Plain,
    ),
    Member::method(
        "clearLine",
        crate::host::shared_vm::marked_operation!("readlineReadlineClearLine"),
        MethodData::Plain,
    ),
    Member::method(
        "clearScreenDown",
        crate::host::shared_vm::marked_operation!("readlineReadlineClearScreenDown"),
        MethodData::Plain,
    ),
    Member::method(
        "commit",
        crate::host::shared_vm::marked_operation!("readlineReadlineCommit"),
        MethodData::Plain,
    ),
    Member::method(
        "rollback",
        crate::host::shared_vm::marked_operation!("readlineReadlineRollback"),
        MethodData::Plain,
    ),
];

/// The `readline/promises` `Interface`'s `question`, which returns a promise. Hidden.
const PROMISES_QUESTION: [Member; 1] = [Member::method(
    "question",
    crate::host::shared_vm::marked_operation!("readlineQuestionPromise"),
    MethodData::Plain,
)];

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
    install_members(
        c,
        module,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[interface],
    )?;
    install_members(c, module, &MODULE_FUNCTIONS, Attrs::ENUMERABLE, &[interface])?;
    let promises = promises_module(c)?;
    let key = text(c, "promises");
    install_members(
        c,
        module,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[promises],
    )?;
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
    install_members(
        c,
        readline_prototype,
        &PROMISES_READLINE_METHODS,
        Attrs::HIDDEN,
        &[],
    )?;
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
    install_members(c, prototype, &PROMISES_QUESTION, Attrs::HIDDEN, &[])?;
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
    install_members(
        c,
        module,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[interface],
    )?;
    let key = text(c, "Readline");
    install_members(
        c,
        module,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[readline],
    )?;
    let create = [Member::Method(Method::named(
        "createInterface",
        crate::host::shared_vm::marked_operation!("readlineCreateInterface"),
        MethodData::Capture(0),
    ))];
    install_members(c, module, &create, Attrs::ENUMERABLE, &[interface])?;
    let retained = c.retain(module)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(PROMISES_CACHE.to_owned(), retained);
    Ok(module)
}
