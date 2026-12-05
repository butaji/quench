//! The classes of ReadableStream, its reader and its controller, installed on the module table.

use super::*;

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
    build_reader_class(c, table)?;
    build_controller_class(c, table)
}

fn build_stream_class(c: &mut Context<'_>, table: RootId) -> Done {
    let stream = class(
        c,
        Brand::ReadableStream,
        Member::Construct,
        0,
        Member::Inspect,
    )?;
    let prototype = get(c, stream, "prototype")?;
    install(c, prototype, &STREAM_MEMBERS)?;
    let values = get(c, prototype, "values")?;
    let key = intrinsic(c, key::ASYNC_ITERATOR_KEY)?;
    c.define_data_property_rooted(prototype, key, values, true, false, true)?;
    install_stream_symbols(c, prototype)?;
    let from = method_function(c, Member::From, "from", 1)?;
    let key = c.string_rooted("from");
    c.define_data_property_rooted(stream, key, from, true, true, true)?;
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

fn build_reader_class(c: &mut Context<'_>, table: RootId) -> Done {
    let reader = class(
        c,
        Brand::DefaultReader,
        Member::ReaderConstruct,
        1,
        Member::ReaderInspect,
    )?;
    let prototype = get(c, reader, "prototype")?;
    install(c, prototype, &READER_MEMBERS)?;
    put(c, table, Brand::DefaultReader.name(), reader)
}

fn build_controller_class(c: &mut Context<'_>, table: RootId) -> Done {
    let controller = class(
        c,
        Brand::DefaultController,
        Member::ControllerConstruct,
        0,
        Member::ControllerInspect,
    )?;
    let prototype = get(c, controller, "prototype")?;
    install(c, prototype, &CONTROLLER_MEMBERS)?;
    put(c, table, Brand::DefaultController.name(), controller)
}
