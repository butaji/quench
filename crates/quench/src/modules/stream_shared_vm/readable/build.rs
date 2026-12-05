//! `Readable` as the host builds it: the constructor linked to `Stream`, its statics, and the
//! prototype methods, listener aliases and accessors, defined in Node's order.

use super::*;

pub(crate) fn build(c: &mut Context<'_>, stream: RootId, state_class: RootId) -> Outcome {
    let (constructor, prototype) = build_constructor(c, stream, state_class)?;
    define_stream_core(c, prototype)?;
    define_consumer_methods(c, prototype)?;
    define_listener_methods(c, prototype)?;
    define_flow_methods(c, prototype)?;
    define_symbol_methods(c, prototype)?;
    Ok(constructor)
}

/// The constructor and its prototype, linked to `Stream`, carrying `ReadableState` and the
/// statics.
fn build_constructor(
    c: &mut Context<'_>,
    stream: RootId,
    state_class: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamReadable"),
        "Readable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    let stream_prototype = get(c, stream, "prototype")?;
    c.set_prototype_rooted(prototype, stream_prototype)?;
    c.set_prototype_rooted(constructor, stream)?;
    let key = c.string_rooted("ReadableState");
    c.define_data_property_rooted(constructor, key, state_class, true, true, true)?;
    define_statics(c, constructor)?;
    Ok((constructor, prototype))
}

fn define_statics(c: &mut Context<'_>, constructor: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        constructor,
        &[
            (
                Key::Name("_fromList"),
                crate::host::shared_vm::marked_operation!("streamReadableFromList"),
                "fromList",
            ),
            (
                Key::Name("from"),
                crate::host::shared_vm::marked_operation!("streamReadableFrom"),
                "",
            ),
            (
                Key::Name("wrap"),
                crate::host::shared_vm::marked_operation!("streamReadableWrapStatic"),
                "",
            ),
        ],
    )
}

/// Destruction, the writes (`push`, `unshift`) and the pause query.
fn define_stream_core(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                Key::Name("destroy"),
                crate::host::shared_vm::marked_operation!("streamDestroy"),
                "destroy",
            ),
            (
                Key::Name("_undestroy"),
                crate::host::shared_vm::marked_operation!("streamUndestroy"),
                "undestroy",
            ),
            (
                Key::Name("_destroy"),
                crate::host::shared_vm::marked_operation!("streamDefaultDestroy"),
                "",
            ),
            (
                Key::Name("push"),
                crate::host::shared_vm::marked_operation!("streamReadablePush"),
                "",
            ),
            (
                Key::Name("unshift"),
                crate::host::shared_vm::marked_operation!("streamReadableUnshift"),
                "",
            ),
            (
                Key::Name("isPaused"),
                crate::host::shared_vm::marked_operation!("streamReadableIsPaused"),
                "",
            ),
        ],
    )
}

/// The consumer side: encodings, `read`, `pipe` and `on`.
fn define_consumer_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                Key::Name("setEncoding"),
                crate::host::shared_vm::marked_operation!("streamReadableSetEncoding"),
                "",
            ),
            (
                Key::Name("read"),
                crate::host::shared_vm::marked_operation!("streamReadableRead"),
                "",
            ),
            (
                Key::Name("_read"),
                crate::host::shared_vm::marked_operation!("streamReadableDefaultRead"),
                "",
            ),
            (
                Key::Name("pipe"),
                crate::host::shared_vm::marked_operation!("streamReadablePipe"),
                "",
            ),
            (
                Key::Name("unpipe"),
                crate::host::shared_vm::marked_operation!("streamReadableUnpipe"),
                "",
            ),
            (
                Key::Name("on"),
                crate::host::shared_vm::marked_operation!("streamReadableOn"),
                "",
            ),
        ],
    )
}

/// `addListener` and `off` alias `on` and `removeListener`.
fn define_listener_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let on = get(c, prototype, "on")?;
    let key = c.string_rooted("addListener");
    c.define_data_property_rooted(prototype, key, on, true, true, true)?;
    define_methods(
        c,
        prototype,
        &[(
            Key::Name("removeListener"),
            crate::host::shared_vm::marked_operation!("streamReadableRemoveListener"),
            "",
        )],
    )?;
    let remove = get(c, prototype, "removeListener")?;
    let key = c.string_rooted("off");
    c.define_data_property_rooted(prototype, key, remove, true, true, true)?;
    Ok(())
}

/// The flow controls (`resume`, `pause`, `wrap`, `iterator`) and the readable accessors.
fn define_flow_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                Key::Name("removeAllListeners"),
                crate::host::shared_vm::marked_operation!("streamReadableRemoveAllListeners"),
                "",
            ),
            (
                Key::Name("resume"),
                crate::host::shared_vm::marked_operation!("streamReadableResume"),
                "",
            ),
            (
                Key::Name("pause"),
                crate::host::shared_vm::marked_operation!("streamReadablePause"),
                "",
            ),
            (
                Key::Name("wrap"),
                crate::host::shared_vm::marked_operation!("streamReadableWrap"),
                "",
            ),
            (
                Key::Name("iterator"),
                crate::host::shared_vm::marked_operation!("streamReadableIterator"),
                "",
            ),
        ],
    )?;
    super::super::utils::define_stream_accessors(
        c,
        prototype,
        super::super::utils::READABLE_ACCESSORS,
    )
}

/// The well-known symbol methods: rejection capture, `asyncDispose` and `asyncIterator`.
fn define_symbol_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                Key::Symbol(Slot::Rejection),
                crate::host::shared_vm::marked_operation!("streamCaptureRejection"),
                "",
            ),
            (
                Key::Symbol(Slot::AsyncDispose),
                crate::host::shared_vm::marked_operation!("streamReadableAsyncDispose"),
                "",
            ),
            (
                Key::Symbol(Slot::AsyncIterator),
                crate::host::shared_vm::marked_operation!("streamReadableAsyncIterator"),
                "",
            ),
        ],
    )
}
