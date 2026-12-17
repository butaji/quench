//! The `stream` export object: its predicates, classes, stream functions, the `promises`
//! object and the `promisify` forms of its callbacks.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::marked_operation;
use crate::modules::js::{call_method, get, Context, Outcome};

use super::utils;
use crate::modules::event_target_shared_vm::{
    install_members, plain_method, Accessor, AccessorName, Attr, Attrs, DataValue, FunctionName,
    Key as MemberKey, Member, MethodData,
};

/// The names of the stream classes, in the order their captured constructors are passed.
const CLASS_NAMES: [&str; 5] = ["Readable", "Writable", "Duplex", "Transform", "PassThrough"];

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
    let classes: Vec<Member> = CLASS_NAMES
        .iter()
        .enumerate()
        .map(|(slot, &name)| Member::Data(MemberKey::Name(name), DataValue::Capture(slot)))
        .collect();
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
        plain_method(
            "duplexPair",
            marked_operation!("streamDuplexPair"),
            FunctionName::Exact("duplexPair"),
        ),
        plain_method(
            "pipeline",
            marked_operation!("streamPipeline"),
            FunctionName::Exact("pipeline"),
        ),
        plain_method(
            "addAbortSignal",
            marked_operation!("streamAddAbortSignal"),
            FunctionName::Exact("addAbortSignal"),
        ),
        plain_method(
            "finished",
            marked_operation!("streamFinished"),
            FunctionName::Exact("eos"),
        ),
    ];
    install_members(c, stream, &members, Attrs::ENUMERABLE, &[])
}

/// The stream functions that destroy streams and set the high-water marks.
fn define_limit_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let members = [
        plain_method(
            "destroy",
            marked_operation!("streamDestroyer"),
            FunctionName::Exact("destroyer"),
        ),
        plain_method(
            "setDefaultHighWaterMark",
            marked_operation!("streamSetDefaultHighWaterMark"),
            FunctionName::Exact("setDefaultHighWaterMark"),
        ),
        plain_method(
            "getDefaultHighWaterMark",
            marked_operation!("streamGetDefaultHighWaterMark"),
            FunctionName::Exact("getDefaultHighWaterMark"),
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
        plain_method(
            "_isArrayBufferView",
            marked_operation!("streamIsArrayBufferView"),
            FunctionName::Exact("isView"),
        ),
        plain_method(
            "_isUint8Array",
            marked_operation!("streamIsUint8Array"),
            FunctionName::Exact("isUint8Array"),
        ),
        plain_method(
            "_uint8ArrayToBuffer",
            marked_operation!("streamUint8ArrayToBuffer"),
            FunctionName::Exact("_uint8ArrayToBuffer"),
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
        plain_method(
            "finished",
            marked_operation!("streamPromisesFinished"),
            FunctionName::Exact("finished"),
        ),
        plain_method(
            "pipeline",
            marked_operation!("streamPromisesPipeline"),
            FunctionName::Exact("pipeline"),
        ),
    ];
    install_members(c, module, &members, Attrs::ENUMERABLE, &[])?;
    Ok(module)
}
