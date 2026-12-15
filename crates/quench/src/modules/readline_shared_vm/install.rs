//! Installing the `Interface` class: its prototype members over the internal methods.

use super::slot::Slot;
use super::slot;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, FunctionName, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{Context, Outcome, node_state};
use crate::modules::stream_shared_vm::{Class, inherit};
use quench_runtime::{RootId, RootedError};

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

/// A method keyed by a symbol the interface holds at run time, named `name` exactly.
fn keyed_method(key: RootId, name: &'static str, op: MarkedOperation) -> Member {
    Member::Method(
        Method::keyed(Key::Rooted(key), op, MethodData::Plain)
            .with_function_name(FunctionName::Exact(name)),
    )
}

/// The internal methods `methods` name: each keyed by its slot's symbol and named
/// `[description]`.
fn slot_members(
    c: &mut Context<'_>,
    methods: &[(Slot, MarkedOperation)],
) -> Result<Vec<Member>, RootedError> {
    methods
        .iter()
        .map(|&(which, op)| -> Result<Member, RootedError> {
            let key = slot(c, which)?;
            Ok(keyed_method(key, which.bracketed(), op))
        })
        .collect()
}

/// `columns`: a hidden getter.
const COLUMNS: [Member; 1] = [Member::Accessor(Accessor {
    key: Key::Name("columns"),
    getter: marked_operation!("readlineColumns"),
    setter: None,
    getter_data: MethodData::Plain,
    setter_data: MethodData::Plain,
    naming: AccessorName::Keyed,
})];

/// The prompt methods, which come before the internal methods in Node's class order.
const PROMPT_METHODS: [Member; 3] = [
    Member::method(
        "setPrompt",
        marked_operation!("readlineSetPrompt"),
        MethodData::Plain,
    ),
    Member::method(
        "getPrompt",
        marked_operation!("readlineGetPrompt"),
        MethodData::Plain,
    ),
    Member::method("prompt", marked_operation!("readlinePrompt"), MethodData::Plain),
];

/// The methods after the internal ones and before the late internal methods.
const STREAM_METHODS: [Member; 6] = [
    Member::method("close", marked_operation!("readlineClose"), MethodData::Plain),
    Member::method("pause", marked_operation!("readlinePause"), MethodData::Plain),
    Member::method("resume", marked_operation!("readlineResume"), MethodData::Plain),
    Member::method("write", marked_operation!("readlineWrite"), MethodData::Plain),
    Member::method(
        "clearLine",
        marked_operation!("readlineClearCurrentLine"),
        MethodData::Plain,
    ),
    Member::method(
        "getCursorPos",
        marked_operation!("readlineGetCursorPos"),
        MethodData::Plain,
    ),
];

/// The `Interface` members: `columns`, then the methods in Node's class order. All are hidden.
fn install_interface_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    install_members(c, prototype, &COLUMNS, Attrs::HIDDEN, &[])?;
    install_members(c, prototype, &PROMPT_METHODS, Attrs::HIDDEN, &[])?;
    let methods = slot_members(c, &METHODS)?;
    install_members(c, prototype, &methods, Attrs::HIDDEN, &[])?;
    install_members(c, prototype, &STREAM_METHODS, Attrs::HIDDEN, &[])?;
    let late = slot_members(c, &LATE_METHODS)?;
    install_members(c, prototype, &late, Attrs::HIDDEN, &[])
}

/// The symbol-keyed members: `Symbol.asyncIterator` (hidden) and `Symbol.dispose`.
fn install_symbol_members(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let iterator = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.slot(crate::modules::stream_shared_vm::Slot::AsyncIterator)
    })?;
    let members = [keyed_method(
        iterator,
        "[Symbol.asyncIterator]",
        marked_operation!("readlineAsyncIterator"),
    )];
    install_members(c, prototype, &members, Attrs::HIDDEN, &[])?;
    let dispose = crate::modules::stream_shared_vm::intrinsic(c, |i| {
        i.slot(crate::modules::stream_shared_vm::Slot::Dispose)
    })?;
    let members = [keyed_method(
        dispose,
        "[Symbol.dispose]",
        marked_operation!("readlineDispose"),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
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
    install_interface_members(c, prototype)?;
    install_symbol_members(c, prototype)?;
    let retained = c.retain(class)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(cache.to_owned(), retained);
    Ok(class)
}
