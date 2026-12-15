//! `Readable` as the host builds it: the constructor linked to `Stream`, its statics, and the
//! prototype methods, listener aliases and accessors, defined in Node's order.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, FunctionName, Key as MemberKey, Member, Method, MethodData,
};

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
    let members = [Member::Data(
        MemberKey::Name("ReadableState"),
        DataValue::Capture(0),
    )];
    install_members(c, constructor, &members, Attrs::ENUMERABLE, &[state_class])?;
    define_statics(c, constructor)?;
    Ok((constructor, prototype))
}

fn define_statics(c: &mut Context<'_>, constructor: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("_fromList"),
                crate::host::shared_vm::marked_operation!("streamReadableFromList"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Exact("fromList")),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("from"),
                crate::host::shared_vm::marked_operation!("streamReadableFrom"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("wrap"),
                crate::host::shared_vm::marked_operation!("streamReadableWrapStatic"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, constructor, &members, Attrs::ENUMERABLE, &[])
}

/// Destruction, the writes (`push`, `unshift`) and the pause query.
fn define_stream_core(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("destroy"),
            crate::host::shared_vm::marked_operation!("streamDestroy"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("destroy")),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    crate::modules::stream_shared_vm::destroy::define_default_destroy_methods(c, prototype)?;
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("push"),
                crate::host::shared_vm::marked_operation!("streamReadablePush"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("unshift"),
                crate::host::shared_vm::marked_operation!("streamReadableUnshift"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("isPaused"),
                crate::host::shared_vm::marked_operation!("streamReadableIsPaused"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

/// The consumer side: encodings, `read`, `pipe` and `on`.
fn define_consumer_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("setEncoding"),
                crate::host::shared_vm::marked_operation!("streamReadableSetEncoding"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("read"),
                crate::host::shared_vm::marked_operation!("streamReadableRead"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("_read"),
                crate::host::shared_vm::marked_operation!("streamReadableDefaultRead"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("pipe"),
                crate::host::shared_vm::marked_operation!("streamReadablePipe"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("unpipe"),
                crate::host::shared_vm::marked_operation!("streamReadableUnpipe"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("on"),
                crate::host::shared_vm::marked_operation!("streamReadableOn"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

/// `addListener` and `off` alias `on` and `removeListener`.
fn define_listener_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let on = get(c, prototype, "on")?;
    let members = [Member::Data(
        MemberKey::Name("addListener"),
        DataValue::Capture(0),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[on])?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("removeListener"),
            crate::host::shared_vm::marked_operation!("streamReadableRemoveListener"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    let remove = get(c, prototype, "removeListener")?;
    let members = [Member::Data(MemberKey::Name("off"), DataValue::Capture(0))];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[remove])?;
    Ok(())
}

/// The flow controls (`resume`, `pause`, `wrap`, `iterator`) and the readable accessors.
fn define_flow_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Name("removeAllListeners"),
                crate::host::shared_vm::marked_operation!("streamReadableRemoveAllListeners"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("resume"),
                crate::host::shared_vm::marked_operation!("streamReadableResume"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("pause"),
                crate::host::shared_vm::marked_operation!("streamReadablePause"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("wrap"),
                crate::host::shared_vm::marked_operation!("streamReadableWrap"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Name("iterator"),
                crate::host::shared_vm::marked_operation!("streamReadableIterator"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    super::super::utils::define_stream_accessors(
        c,
        prototype,
        super::super::utils::READABLE_ACCESSORS,
    )
}

/// The well-known symbol methods: rejection capture, `asyncDispose` and `asyncIterator`.
fn define_symbol_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members = [
        Member::Method(
            Method::keyed(
                MemberKey::Rooted(intrinsic(c, |i| i.slot(Slot::Rejection))?),
                crate::host::shared_vm::marked_operation!("streamCaptureRejection"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Rooted(intrinsic(c, |i| i.slot(Slot::AsyncDispose))?),
                crate::host::shared_vm::marked_operation!("streamReadableAsyncDispose"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
        Member::Method(
            Method::keyed(
                MemberKey::Rooted(intrinsic(c, |i| i.slot(Slot::AsyncIterator))?),
                crate::host::shared_vm::marked_operation!("streamReadableAsyncIterator"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}
