//! The `stream` export object: its predicates, classes, stream functions, the `promises`
//! object and the `promisify` forms of its callbacks.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::marked_operation;
use crate::modules::js::{call_method, get, Context, Outcome};

use super::utils;
use crate::modules::event_target_shared_vm::{
    install_members, Accessor, AccessorName, Attr, Attrs, DataValue, FunctionName,
    Key as MemberKey, Member, Method, MethodData,
};

/// Fills the `stream` export object, in Node's order of definition.
pub(super) fn exports(
    c: &mut Context<'_>,
    stream: RootId,
    readable: RootId,
    writable: RootId,
    duplex: RootId,
    transform: RootId,
    pass_through: RootId,
) -> Result<(), RootedError> {
    utils::define_predicates(c, stream, utils::PUBLIC_PREDICATES)?;
    let classes = [
        Member::Data(MemberKey::Name("Readable"), DataValue::Capture(0)),
        Member::Data(MemberKey::Name("Writable"), DataValue::Capture(1)),
        Member::Data(MemberKey::Name("Duplex"), DataValue::Capture(2)),
        Member::Data(MemberKey::Name("Transform"), DataValue::Capture(3)),
        Member::Data(MemberKey::Name("PassThrough"), DataValue::Capture(4)),
    ];
    install_members(
        c,
        stream,
        &classes,
        Attrs::ENUMERABLE,
        &[readable, writable, duplex, transform, pass_through],
    )?;
    define_pipe_methods(c, stream)?;
    define_limit_methods(c, stream)?;
    define_promises(c, stream)?;
    let members = [Member::Data(
        MemberKey::Name("Stream"),
        DataValue::Capture(0),
    )];
    install_members(c, stream, &members, Attrs::ENUMERABLE, &[stream])?;
    define_helper_methods(c, stream)
}

/// The stream functions that pipe and end streams.
fn define_pipe_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("duplexPair"),
                marked_operation!("streamDuplexPair"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("duplexPair")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("pipeline"),
                marked_operation!("streamPipeline"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("pipeline")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("addAbortSignal"),
                marked_operation!("streamAddAbortSignal"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("addAbortSignal")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("finished"),
                marked_operation!("streamFinished"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("eos")),
        ),
    ];
    install_members(c, stream, &members, Attrs::ENUMERABLE, &[])
}

/// The stream functions that destroy streams and set the high-water marks.
fn define_limit_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("destroy"),
                marked_operation!("streamDestroyer"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("destroyer")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("setDefaultHighWaterMark"),
                marked_operation!("streamSetDefaultHighWaterMark"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("setDefaultHighWaterMark")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("getDefaultHighWaterMark"),
                marked_operation!("streamGetDefaultHighWaterMark"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("getDefaultHighWaterMark")),
        ),
    ];
    install_members(c, stream, &members, Attrs::ENUMERABLE, &[])
}

/// `stream.promises`, and `util.promisify.custom` on `pipeline` and `finished`.
fn define_promises(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let promises = promises_module(c)?;
    let getter = [Member::Accessor(constant_getter(MemberKey::Name(
        "promises",
    )))];
    install_members(c, stream, &getter, Attrs::ENUMERABLE, &[promises])?;
    for (name, member) in [("pipeline", "pipeline"), ("finished", "finished")] {
        let target = get(c, stream, name)?;
        let value = get(c, promises, member)?;
        custom_promisify(c, target, value)?;
    }
    Ok(())
}

/// The helpers `stream` carries for other Node modules.
fn define_helper_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("_isArrayBufferView"),
                marked_operation!("streamIsArrayBufferView"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("isView")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_isUint8Array"),
                marked_operation!("streamIsUint8Array"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("isUint8Array")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_uint8ArrayToBuffer"),
                marked_operation!("streamUint8ArrayToBuffer"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("_uint8ArrayToBuffer")),
        ),
    ];
    install_members(c, stream, &members, Attrs::ENUMERABLE, &[])
}

/// `util.promisify.custom` on `target`: an enumerable getter of its promise form.
fn custom_promisify(c: &mut Context<'_>, target: RootId, value: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let description = c.string_rooted("nodejs.util.promisify.custom");
    let key = call_method(c, symbol, "for", &[description])?;
    let getter = [Member::Accessor(constant_getter(MemberKey::Rooted(key)))];
    install_members(c, target, &getter, Attrs::of(&[Attr::Enumerable]), &[value])
}

/// A getter named `get` that returns its captured value, with no setter.
const fn constant_getter(key: MemberKey) -> Accessor {
    Accessor {
        key,
        getter: marked_operation!("streamConstant"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Exact("get"),
    }
}

/// `stream/promises`: `finished` and `pipeline` returning promises.
fn promises_module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("finished"),
                marked_operation!("streamPromisesFinished"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("finished")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("pipeline"),
                marked_operation!("streamPromisesPipeline"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("pipeline")),
        ),
    ];
    install_members(c, module, &members, Attrs::ENUMERABLE, &[])?;
    Ok(module)
}
