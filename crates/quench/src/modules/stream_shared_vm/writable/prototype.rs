//! The `Writable` constructor and prototype: Node's inheritance links, methods and accessors.

use super::*;

/// `Writable.prototype`'s methods before its accessors, as Node defines them.
const PROTOTYPE_METHODS: &[(Key, crate::host::shared_vm::MarkedOperation, &str)] = &[
    (
        Key::Name("pipe"),
        crate::host::shared_vm::marked_operation!("streamWritablePipe"),
        "",
    ),
    (
        Key::Name("write"),
        crate::host::shared_vm::marked_operation!("streamWritableWrite"),
        "",
    ),
    (
        Key::Name("cork"),
        crate::host::shared_vm::marked_operation!("streamWritableCork"),
        "",
    ),
    (
        Key::Name("uncork"),
        crate::host::shared_vm::marked_operation!("streamWritableUncork"),
        "",
    ),
    (
        Key::Name("setDefaultEncoding"),
        crate::host::shared_vm::marked_operation!("streamWritableSetDefaultEncoding"),
        "setDefaultEncoding",
    ),
    (
        Key::Name("_write"),
        crate::host::shared_vm::marked_operation!("streamWritableDefaultWrite"),
        "",
    ),
];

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
    let key = c.string_rooted("WritableState");
    c.define_data_property_rooted(constructor, key, state_class, true, true, true)?;
    let has_instance = c.host_function_named(
        crate::host::shared_vm::operation!("streamWritableHasInstance"),
        "value",
    )?;
    let key = intrinsic(c, |i| i.slot(Slot::HasInstance))?;
    c.define_data_property_rooted(constructor, key, has_instance, false, false, false)?;
    Ok(())
}

/// The methods `Writable.prototype` defines to destroy and recover a stream.
fn define_destroy_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_methods(
        c,
        prototype,
        &[
            (
                Key::Name("destroy"),
                crate::host::shared_vm::marked_operation!("streamWritableDestroy"),
                "",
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
                Key::Symbol(Slot::Rejection),
                crate::host::shared_vm::marked_operation!("streamCaptureRejection"),
                "",
            ),
            (
                Key::Symbol(Slot::AsyncDispose),
                crate::host::shared_vm::marked_operation!("streamWritableAsyncDispose"),
                "",
            ),
        ],
    )
}

pub(crate) fn build(c: &mut Context<'_>, stream: RootId, state_class: RootId) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamWritable"),
        "Writable",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    link_constructor(c, constructor, prototype, stream, state_class)?;
    define_methods(c, prototype, PROTOTYPE_METHODS)?;
    let null = c.null();
    let key = c.string_rooted("_writev");
    c.define_data_property_rooted(prototype, key, null, true, true, true)?;
    define_methods(
        c,
        prototype,
        &[(
            Key::Name("end"),
            crate::host::shared_vm::marked_operation!("streamWritableEnd"),
            "",
        )],
    )?;
    utils::define_stream_accessors(c, prototype, utils::WRITABLE_ACCESSORS)?;
    define_destroy_methods(c, prototype)?;
    Ok(constructor)
}
