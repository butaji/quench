//! Installing the `Interface` class: its prototype members over the internal methods.

use super::slot::Slot;
use super::{slot, text};
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, Outcome, node_state};
use crate::modules::stream_shared_vm::{Class, inherit};
use quench_runtime::{DescriptorFields, RootId, RootedError};

/// The internal methods: their slot, operation and arity, in Node's class order.
pub(super) const METHODS: [(Slot, MarkedOperation); 17] = [
    (Slot::SetRawMode, marked_operation!("readlineSetRawMode")),
    (
        Slot::Question,
        marked_operation!("readlineQuestionInternal"),
    ),
    (Slot::OnLine, marked_operation!("readlineOnLine")),
    (
        Slot::QuestionCancel,
        marked_operation!("readlineQuestionCancel"),
    ),
    (
        Slot::WriteToOutput,
        marked_operation!("readlineWriteToOutput"),
    ),
    (Slot::AddHistory, marked_operation!("readlineAddHistory")),
    (Slot::RefreshLine, marked_operation!("readlineRefreshLine")),
    (Slot::NormalWrite, marked_operation!("readlineNormalWrite")),
    (
        Slot::InsertString,
        marked_operation!("readlineInsertString"),
    ),
    (Slot::DeleteLeft, marked_operation!("readlineDeleteLeft")),
    (Slot::DeleteRight, marked_operation!("readlineDeleteRight")),
    (
        Slot::DeleteLineLeft,
        marked_operation!("readlineDeleteLineLeft"),
    ),
    (
        Slot::DeleteLineRight,
        marked_operation!("readlineDeleteLineRight"),
    ),
    (Slot::Line, marked_operation!("readlineLine")),
    (Slot::HistoryNext, marked_operation!("readlineHistoryNext")),
    (Slot::HistoryPrev, marked_operation!("readlineHistoryPrev")),
    (
        Slot::GetDisplayPos,
        marked_operation!("readlineGetDisplayPos"),
    ),
];

/// The internal methods after `getCursorPos`, in Node's class order.
pub(super) const LATE_METHODS: [(Slot, MarkedOperation); 2] = [
    (Slot::MoveCursor, marked_operation!("readlineMoveCursor")),
    (Slot::TtyWrite, marked_operation!("readlineTtyWrite")),
];

pub(super) fn method(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    operation: quench_runtime::HostFunctionId,
    name: &str,
    enumerable: bool,
) -> Result<(), RootedError> {
    let function = c.host_function_named(operation, name)?;
    c.define_data_property_rooted(target, key, function, true, enumerable, true)?;
    Ok(())
}

pub(super) fn named_method(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
    enumerable: bool,
) -> Result<(), RootedError> {
    let key = text(c, name);
    method(c, target, key, operation, name, enumerable)
}

fn slot_method(
    c: &mut Context<'_>,
    target: RootId,
    which: Slot,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let key = slot(c, which)?;
    let name = format!("[{}]", which.description());
    method(c, target, key, operation, &name, false)
}

pub(super) fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(setter.unwrap_or(undefined)),
        enumerable: Some(false),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

/// The prompt methods, which come before the internal methods in Node's class order.
fn prompt_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "setPrompt",
            crate::host::shared_vm::operation!("readlineSetPrompt"),
        ),
        (
            "getPrompt",
            crate::host::shared_vm::operation!("readlineGetPrompt"),
        ),
        (
            "prompt",
            crate::host::shared_vm::operation!("readlinePrompt"),
        ),
    ] {
        named_method(c, prototype, name, operation, false)?;
    }
    Ok(())
}

/// The methods after the internal ones and before the late internal methods.
fn stream_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        ("close", crate::host::shared_vm::operation!("readlineClose")),
        ("pause", crate::host::shared_vm::operation!("readlinePause")),
        (
            "resume",
            crate::host::shared_vm::operation!("readlineResume"),
        ),
        ("write", crate::host::shared_vm::operation!("readlineWrite")),
        (
            "clearLine",
            crate::host::shared_vm::operation!("readlineClearCurrentLine"),
        ),
        (
            "getCursorPos",
            crate::host::shared_vm::operation!("readlineGetCursorPos"),
        ),
    ] {
        named_method(c, prototype, name, operation, false)?;
    }
    Ok(())
}

/// The `Interface` members: `columns` and the methods, in Node's class order.
fn install_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let getter = c.host_function_named(
        crate::host::shared_vm::operation!("readlineColumns"),
        "get columns",
    )?;
    let key = text(c, "columns");
    accessor(c, prototype, key, getter, None)?;
    prompt_methods(c, prototype)?;
    for (which, operation) in METHODS {
        slot_method(c, prototype, which, operation.id())?;
    }
    stream_methods(c, prototype)?;
    for (which, operation) in LATE_METHODS {
        slot_method(c, prototype, which, operation.id())?;
    }
    Ok(())
}

/// The symbol-keyed members: `Symbol.asyncIterator` and `Symbol.dispose`.
fn install_symbol_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let iterator = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.slot(crate::modules::stream_shared_vm::Slot::AsyncIterator)
    })?;
    method(
        c,
        prototype,
        iterator,
        crate::host::shared_vm::operation!("readlineAsyncIterator"),
        "[Symbol.asyncIterator]",
        false,
    )?;
    let dispose = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.slot(crate::modules::stream_shared_vm::Slot::Dispose)
    })?;
    method(
        c,
        prototype,
        dispose,
        crate::host::shared_vm::operation!("readlineDispose"),
        "[Symbol.dispose]",
        true,
    )
}

/// `internal/readline/interface`'s `Interface`, over `InterfaceConstructor`.
pub(super) fn base_interface(c: &mut Context<'_>) -> Outcome {
    let cache = "\0readline:Interface";
    let shared = node_state(c);
    if let Some(class) = shared.borrow().apis.builtin_cache.get(cache).copied() {
        return Ok(class);
    }
    crate::modules::stream_shared_vm::module(c)?;
    let emitter = crate::modules::stream_shared_vm::intrinsic(c, |i| i.class(Class::Emitter))?;
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("readlineInterfaceConstructor"),
        "InterfaceConstructor",
    )?;
    inherit(c, constructor, emitter)?;
    let class = c.host_constructor_named(
        crate::host::shared_vm::operation!("readlineInterfaceConstructor"),
        "Interface",
    )?;
    let prototype = inherit(c, class, constructor)?;
    install_members(c, prototype)?;
    install_symbol_members(c, prototype)?;
    let retained = c.retain(class)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(cache.to_owned(), retained);
    Ok(class)
}
