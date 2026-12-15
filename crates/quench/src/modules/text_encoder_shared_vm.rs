//! WHATWG TextEncoder over the runtime's UTF-16 strings and byte views.

use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, DataValue, Key, Member, Method, MethodData, WellKnown,
    install_members,
};
use crate::modules::js::Context;
use quench_runtime::{BuiltinBrand, RootId, RootedError, ValueType};

/// The constructor and its methods carry the same unforgeable instance key.
pub(crate) fn constructor(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0encoding:TextEncoder", |c| {
        c.with_startup_intrinsics(|c| {
            let brand = c.private_symbol_rooted(Some("TextEncoder"));
            let constructor = c.host_constructor_named_with_data(
                crate::host::shared_vm::operation!("textEncoderConstruct"),
                "TextEncoder",
                brand,
            )?;
            let prototype = c.get_named_property_rooted(constructor, "prototype")?;
            install_members(
                c,
                constructor,
                &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
                Attrs::of(&[]),
                &[prototype],
            )?;
            install_members(c, prototype, &ENCODING_MEMBERS, Attrs::ENUMERABLE, &[brand])?;
            install_members(c, prototype, &INSPECT_MEMBERS, Attrs::HIDDEN, &[brand])?;
            install_members(c, prototype, &TAG_MEMBERS, Attrs::CONFIGURABLE, &[])?;
            Ok(constructor)
        })
    })
}

/// The `encoding` getter and the encode methods, which carry the instance brand.
const ENCODING_MEMBERS: [Member; 3] = [
    Member::Accessor(Accessor {
        key: Key::Name("encoding"),
        getter: crate::host::shared_vm::marked_operation!("textEncoderEncoding"),
        setter: None,
        getter_data: MethodData::Capture(0),
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    }),
    Member::Method(Method::named(
        "encode",
        crate::host::shared_vm::marked_operation!("textEncoderEncode"),
        MethodData::Capture(0),
    )),
    Member::Method(Method::named(
        "encodeInto",
        crate::host::shared_vm::marked_operation!("textEncoderEncodeInto"),
        MethodData::Capture(0),
    )),
];

/// The custom inspection, under Node's registry symbol.
const INSPECT_MEMBERS: [Member; 1] = [Member::Method(Method::keyed(
    Key::Symbol(WellKnown::InspectCustom),
    crate::host::shared_vm::marked_operation!("textEncoderInspect"),
    MethodData::Capture(0),
))];

/// `Symbol.toStringTag`, configurable only.
const TAG_MEMBERS: [Member; 1] = [Member::Data(
    Key::Symbol(WellKnown::ToStringTag),
    DataValue::Text("TextEncoder"),
)];

pub(crate) fn initialize(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let constructor = constructor(c)?;
    let global = c.global_root()?;
    install_members(
        c,
        global,
        &[Member::Data(Key::Name("TextEncoder"), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[constructor],
    )?;
    Ok(c.undefined())
}

pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    crate::modules::util_shared_vm::require_new(c, "TextEncoder", None)?;
    let brand = c.host_function_data()?;
    let yes = c.boolean(true);
    install_members(
        c,
        this,
        &[Member::Data(Key::Rooted(brand), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[yes],
    )?;
    Ok(this)
}

/// Host-private symbols read own slots only and never forward through proxies.
fn validate(c: &mut Context<'_>, this: RootId, getter: bool) -> Result<(), RootedError> {
    if c.is_object_rooted(this)? {
        let brand = c.host_function_data()?;
        let marked = c.get_property_rooted(this, brand)?;
        if c.truthy_rooted(marked)? {
            return Ok(());
        }
    }
    let message = if c
        .rooted_value(this)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        let name = if c.rooted_value(this).is_some_and(|value| value.is_null()) {
            "null"
        } else {
            "undefined"
        };
        let property = if getter { "#encoding" } else { "TextEncoder" };
        format!("Cannot read properties of {name} (reading '{property}')")
    } else if getter {
        quench_runtime::private_refusals::undeclared_private_read_message("#encoding")
    } else {
        quench_runtime::private_refusals::receiver_instance_message("TextEncoder")
    };
    let error = c.type_error_rooted(&message)?;
    Err(c.throw(error))
}

pub(crate) fn encoding(
    c: &mut Context<'_>,
    this: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    validate(c, this, true)?;
    Ok(c.string_rooted("utf-8"))
}

pub(crate) fn encode(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    validate(c, this, false)?;
    // The input's ToString text is already UTF-8 once lone surrogates become U+FFFD.
    let text = match args.first().copied() {
        Some(input)
            if !c
                .rooted_value(input)
                .is_some_and(|value| value.is_undefined()) =>
        {
            c.to_string(input)?
        }
        _ => String::new(),
    };
    c.uint8_array_from_rooted(text.into_bytes())
}

pub(crate) fn encode_into(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = c.undefined();
    let source = args.first().copied().unwrap_or(undefined);
    if c.value_type_rooted(source) != Some(ValueType::String) {
        let error = super::util_shared_vm::argument_type_error(c, source, "src", "string")?;
        if let Some(exception) = error.exception {
            super::node_errors_shared_vm::hide_type_error(
                c,
                exception,
                crate::modules::codes::INVALID_ARG_TYPE,
            )?;
        }
        return Err(error);
    }
    let destination = args.get(1).copied().unwrap_or(undefined);
    if !c.has_builtin_brand_rooted(destination, BuiltinBrand::Uint8Array)? {
        return Err(super::util_shared_vm::argument_type_error(
            c,
            destination,
            "dest",
            "Uint8Array",
        )?);
    }
    // Node validates both arguments before looking up the private method on this.
    validate(c, this, false)?;
    let units = c.to_string_code_units(source)?;
    let (read, written) = c
        .with_buffer_bytes_mut_rooted(destination, |bytes| {
            super::buffer_codec::encode_utf8_into(&units, bytes)
        })
        .unwrap_or_default();
    let read = c.number(read as f64);
    let written = c.number(written as f64);
    c.record_rooted(false, &["read", "written"], &[read, written])
}

pub(crate) fn inspect(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if args
        .first()
        .and_then(|depth| c.rooted_value(*depth))
        .and_then(|value| value.as_number())
        .is_some_and(|depth| depth < 0.0)
    {
        return Ok(this);
    }
    validate(c, this, true)?;
    let constructor = inspected_constructor(c, this)?;
    let prototype = c.record_rooted(false, &["constructor"], &[constructor])?;
    let encoding = c.string_rooted("utf-8");
    let object = c.record_rooted(false, &["encoding"], &[encoding])?;
    c.set_prototype_rooted(object, prototype)?;
    let inspect = super::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let options = args.get(1).copied().unwrap_or(undefined);
    c.call_rooted(inspect, undefined, &[object, options])
}

/// The first named constructor an own `constructor` data property along `object`'s
/// prototype chain holds, as Node's inspection names a class; TextEncoder past the chain.
fn inspected_constructor(c: &mut Context<'_>, object: RootId) -> Result<RootId, RootedError> {
    let mut prototype = object;
    while !c
        .rooted_value(prototype)
        .is_some_and(|value| value.is_null())
    {
        if let Some(constructor) = own_named_constructor(c, prototype)? {
            return Ok(constructor);
        }
        prototype = c.prototype_rooted(prototype)?;
    }
    constructor(c)
}

fn own_named_constructor(
    c: &mut Context<'_>,
    object: RootId,
) -> Result<Option<RootId>, RootedError> {
    let key = c.string_rooted("constructor");
    let Some(value) = c
        .own_property_fields_rooted(object, key)?
        .and_then(|fields| fields.value)
    else {
        return Ok(None);
    };
    if !c.is_callable_rooted(value)? {
        return Ok(None);
    }
    let name = c.get_named_property_rooted(value, "name")?;
    Ok((c.string_text(name)?.as_deref() != Some("")).then_some(value))
}
