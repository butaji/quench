//! The `stream` export object: its predicates, classes, stream functions, the `promises`
//! object and the `promisify` forms of its callbacks.

use quench_runtime::{DescriptorFields, RootId, RootedError};

use crate::host::shared_vm::marked_operation;
use crate::modules::js::{Context, Outcome, call_method, get};

use super::{Key, define_methods, utils};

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
    for (name, value) in [
        ("Readable", readable),
        ("Writable", writable),
        ("Duplex", duplex),
        ("Transform", transform),
        ("PassThrough", pass_through),
    ] {
        let key = c.string_rooted(name);
        c.define_data_property_rooted(stream, key, value, true, true, true)?;
    }
    define_pipe_methods(c, stream)?;
    define_limit_methods(c, stream)?;
    define_promises(c, stream)?;
    let key = c.string_rooted("Stream");
    c.define_data_property_rooted(stream, key, stream, true, true, true)?;
    define_helper_methods(c, stream)
}

/// The stream functions that pipe and end streams.
fn define_pipe_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        stream,
        &[
            (
                Key::Name("duplexPair"),
                marked_operation!("streamDuplexPair"),
                "duplexPair",
            ),
            (
                Key::Name("pipeline"),
                marked_operation!("streamPipeline"),
                "pipeline",
            ),
            (
                Key::Name("addAbortSignal"),
                marked_operation!("streamAddAbortSignal"),
                "addAbortSignal",
            ),
            (
                Key::Name("finished"),
                marked_operation!("streamFinished"),
                "eos",
            ),
        ],
    )
}

/// The stream functions that destroy streams and set the high-water marks.
fn define_limit_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        stream,
        &[
            (
                Key::Name("destroy"),
                marked_operation!("streamDestroyer"),
                "destroyer",
            ),
            (
                Key::Name("setDefaultHighWaterMark"),
                marked_operation!("streamSetDefaultHighWaterMark"),
                "setDefaultHighWaterMark",
            ),
            (
                Key::Name("getDefaultHighWaterMark"),
                marked_operation!("streamGetDefaultHighWaterMark"),
                "getDefaultHighWaterMark",
            ),
        ],
    )
}

/// `stream.promises`, and `util.promisify.custom` on `pipeline` and `finished`.
fn define_promises(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    let promises = promises_module(c)?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("streamConstant"),
        "get",
        promises,
    )?;
    let key = c.string_rooted("promises");
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(true),
        configurable: Some(true),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(stream, key, fields)?;
    for (name, member) in [("pipeline", "pipeline"), ("finished", "finished")] {
        let target = get(c, stream, name)?;
        let value = get(c, promises, member)?;
        custom_promisify(c, target, value)?;
    }
    Ok(())
}

/// The helpers `stream` carries for other Node modules.
fn define_helper_methods(c: &mut Context<'_>, stream: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        stream,
        &[
            (
                Key::Name("_isArrayBufferView"),
                marked_operation!("streamIsArrayBufferView"),
                "isView",
            ),
            (
                Key::Name("_isUint8Array"),
                marked_operation!("streamIsUint8Array"),
                "isUint8Array",
            ),
            (
                Key::Name("_uint8ArrayToBuffer"),
                marked_operation!("streamUint8ArrayToBuffer"),
                "_uint8ArrayToBuffer",
            ),
        ],
    )
}

/// `util.promisify.custom` on `target`: an enumerable getter of its promise form.
fn custom_promisify(c: &mut Context<'_>, target: RootId, value: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let description = c.string_rooted("nodejs.util.promisify.custom");
    let key = call_method(c, symbol, "for", &[description])?;
    let getter = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("streamConstant"),
        "get",
        value,
    )?;
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(true),
        configurable: Some(false),
        ..DescriptorFields::default()
    };
    c.define_property_fields_rooted(target, key, fields)?;
    Ok(())
}

/// `stream/promises`: `finished` and `pipeline` returning promises.
fn promises_module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    define_methods(
        c,
        module,
        &[
            (
                Key::Name("finished"),
                marked_operation!("streamPromisesFinished"),
                "finished",
            ),
            (
                Key::Name("pipeline"),
                marked_operation!("streamPromisesPipeline"),
                "pipeline",
            ),
        ],
    )?;
    Ok(module)
}
