//! The `Writable` constructor and prototype: Node's inheritance links, methods and accessors.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, FunctionName, Key as MemberKey, Member, Method, MethodData,
};

/// `Writable.prototype`'s methods before its accessors, as Node defines them.
const PROTOTYPE_METHODS: &[Member] = &[
    Member::Method(
        Method::keyed(
            MemberKey::Name("pipe"),
            crate::host::shared_vm::marked_operation!("streamWritablePipe"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    ),
    Member::Method(
        Method::keyed(
            MemberKey::Name("write"),
            crate::host::shared_vm::marked_operation!("streamWritableWrite"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    ),
    Member::Method(
        Method::keyed(
            MemberKey::Name("cork"),
            crate::host::shared_vm::marked_operation!("streamWritableCork"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    ),
    Member::Method(
        Method::keyed(
            MemberKey::Name("uncork"),
            crate::host::shared_vm::marked_operation!("streamWritableUncork"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    ),
    Member::Method(
        Method::keyed(
            MemberKey::Name("setDefaultEncoding"),
            crate::host::shared_vm::marked_operation!("streamWritableSetDefaultEncoding"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("setDefaultEncoding")),
    ),
    Member::Method(
        Method::keyed(
            MemberKey::Name("_write"),
            crate::host::shared_vm::marked_operation!("streamWritableDefaultWrite"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    ),
];

/// `_writev`, null until a stream supplies it.
const WRITEV_NULL: [Member; 1] = [Member::Data(
    MemberKey::Name("_writev"),
    DataValue::Computed(null_value),
)];

fn null_value(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    Ok(c.null())
}

/// Node's `Writable` wiring: the prototype chain, `Writable.WritableState`, and
/// `Symbol.hasInstance`.
fn link_constructor(
    c: &mut Context<'_>,
    constructor: RootId,
    prototype: RootId,
    stream: RootId,
    state_class: RootId,
) -> Result<(), RootedError> {
    let stream_prototype = get(c, stream, "prototype")?;
    c.set_prototype_rooted(prototype, stream_prototype)?;
    c.set_prototype_rooted(constructor, stream)?;
    let members = [Member::Data(
        MemberKey::Name("WritableState"),
        DataValue::Capture(0),
    )];
    install_members(c, constructor, &members, Attrs::ENUMERABLE, &[state_class])?;
    let key = intrinsic(c, |i| i.slot(Slot::HasInstance))?;
    let has_instance = [Member::Method(
        Method::keyed(
            MemberKey::Rooted(key),
            crate::host::shared_vm::marked_operation!("streamWritableHasInstance"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("value")),
    )];
    install_members(c, constructor, &has_instance, Attrs::of(&[]), &[])?;
    Ok(())
}

/// The methods `Writable.prototype` defines to destroy and recover a stream.
fn define_destroy_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("destroy"),
            crate::host::shared_vm::marked_operation!("streamWritableDestroy"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    crate::modules::stream_shared_vm::destroy::define_default_destroy_methods(c, prototype)?;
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
                crate::host::shared_vm::marked_operation!("streamWritableAsyncDispose"),
                MethodData::Plain,
            )
            .with_function_name(FunctionName::Empty),
        ),
    ];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])
}

pub(crate) fn build(c: &mut Context<'_>, stream: RootId, state_class: RootId) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamWritable"),
        "Writable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    link_constructor(c, constructor, prototype, stream, state_class)?;
    install_members(c, prototype, PROTOTYPE_METHODS, Attrs::ENUMERABLE, &[])?;
    install_members(c, prototype, &WRITEV_NULL, Attrs::ENUMERABLE, &[])?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("end"),
            crate::host::shared_vm::marked_operation!("streamWritableEnd"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Empty),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    utils::define_stream_accessors(c, prototype, utils::WRITABLE_ACCESSORS)?;
    define_destroy_methods(c, prototype)?;
    Ok(constructor)
}
