//! The classes of ReadableStream, its reader and its controller, installed on the module table.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, Key, Member as TableMember,
};
use crate::modules::webstreams_shared_vm::{member_class, publish_class};

const STREAM_MEMBERS: [ClassMember<Member>; 7] = [
    ClassMember::Getter("locked", Member::Locked),
    ClassMember::Method("cancel", Member::Cancel, 0),
    ClassMember::Method("getReader", Member::GetReader, 0),
    ClassMember::Method("pipeThrough", Member::PipeThrough, 1),
    ClassMember::Method("pipeTo", Member::PipeTo, 1),
    ClassMember::Method("tee", Member::Tee, 0),
    ClassMember::Method("values", Member::Values, 0),
];

const READER_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("closed", Member::ReaderClosed),
    ClassMember::Method("read", Member::ReaderRead, 0),
    ClassMember::Method("releaseLock", Member::ReaderReleaseLock, 0),
    ClassMember::Method("cancel", Member::ReaderCancel, 0),
];

const CONTROLLER_MEMBERS: [ClassMember<Member>; 4] = [
    ClassMember::Getter("desiredSize", Member::ControllerDesiredSize),
    ClassMember::Method("close", Member::ControllerClose, 0),
    ClassMember::Method("enqueue", Member::ControllerEnqueue, 0),
    ClassMember::Method("error", Member::ControllerError, 0),
];
pub(crate) fn build(c: &mut Context<'_>, table: RootId) -> Done {
    build_stream_class(c, table)?;
    publish_class(
        c,
        table,
        Brand::DefaultReader,
        (Member::ReaderConstruct, 1, Member::ReaderInspect),
        &READER_MEMBERS,
    )?;
    publish_class(
        c,
        table,
        Brand::DefaultController,
        (Member::ControllerConstruct, 0, Member::ControllerInspect),
        &CONTROLLER_MEMBERS,
    )
}
fn build_stream_class(c: &mut Context<'_>, table: RootId) -> Done {
    let (stream, prototype) = member_class(
        c,
        Brand::ReadableStream,
        (Member::Construct, 0, Member::Inspect),
        &STREAM_MEMBERS,
    )?;
    let values = get(c, prototype, "values")?;
    let key = intrinsic(c, key::ASYNC_ITERATOR_KEY)?;
    install_members(
        c,
        prototype,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[values],
    )?;
    install_stream_symbols(c, prototype)?;
    let from = method_function(c, Member::From, "from", 1)?;
    let key = c.string_rooted("from");
    install_members(
        c,
        stream,
        &[TableMember::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[from],
    )?;
    put(c, table, Brand::ReadableStream.name(), stream)
}

/// The `nodejs.stream` symbol getters of the stream prototype.
fn install_stream_symbols(c: &mut Context<'_>, prototype: RootId) -> Done {
    for (symbol, member, name) in [
        (
            key::IS_DISTURBED,
            Member::IsDisturbed,
            "get [nodejs.stream.disturbed]",
        ),
        (
            key::IS_ERRORED,
            Member::IsErrored,
            "get [nodejs.stream.errored]",
        ),
        (
            key::IS_READABLE,
            Member::IsReadable,
            "get [nodejs.stream.readable]",
        ),
    ] {
        install_symbol_getter(c, prototype, symbol, member, name)?;
    }
    Ok(())
}
