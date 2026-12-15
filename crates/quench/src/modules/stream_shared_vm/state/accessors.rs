//! The state accessors: the getter and setter a `ReadableState` or `WritableState` property
//! runs through its table row, and the prototype builders that install them.

use super::*;
use crate::modules::event_target_shared_vm::{
    install_members, Accessor as AccessorMember, AccessorName, Attrs, FunctionName,
    Key as MemberKey, Member, Method, MethodData,
};

fn field_index(c: &mut Context<'_>) -> Result<usize, RootedError> {
    let data = c.host_function_data()?;
    Ok(c.to_number(data)? as usize)
}

fn absent_value(c: &mut Context<'_>, absent: Absent) -> Outcome {
    match absent {
        Absent::Null => Ok(c.null()),
        Absent::Undefined => Ok(c.undefined()),
        Absent::Nop => Ok(intrinsic(c, |i| i.nop)?),
        Absent::EmptyArray => c.array_rooted(&[]),
    }
}

/// A state accessor's getter.
pub(crate) fn field_get(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let field = field(field_index(c)?);
    let bits = bits(c, this)?;
    match field {
        Field::Flag(bit) => Ok(c.boolean(bits & bit != 0)),
        Field::Held {
            bit, slot, absent, ..
        } => held_read(c, this, bits & bit != 0, slot, absent),
        Field::DefaultEncoding(bit) => default_encoding_read(c, this, bits & bit != 0),
        Field::Tristate { has, on, absent } => tristate_read(c, bits, has, on, absent),
        Field::Paused => Ok(c.boolean(bits & readable::PAUSED != 0)),
        Field::PipesCount => pipes_count(c, this),
        Field::BufferedRequestCount => buffered_request_count(c, this, bits),
    }
}

/// A held value while its bit is set, the absent value otherwise.
fn held_read(c: &mut Context<'_>, this: RootId, set: bool, slot: Slot, absent: Absent) -> Outcome {
    if set {
        get_slot(c, this, slot)
    } else {
        absent_value(c, absent)
    }
}

/// `'utf8'` while its bit is set, otherwise the held encoding.
fn default_encoding_read(c: &mut Context<'_>, this: RootId, set: bool) -> Outcome {
    if set {
        Ok(c.string_rooted("utf8"))
    } else {
        get_slot(c, this, Slot::DefaultEncodingValue)
    }
}

/// `null`/`undefined` while `has` is clear, otherwise whether `on` is set.
fn tristate_read(c: &mut Context<'_>, bits: u32, has: u32, on: u32, absent: Absent) -> Outcome {
    if bits & has != 0 {
        Ok(c.boolean(bits & on != 0))
    } else {
        absent_value(c, absent)
    }
}

/// `this.pipes.length`.
fn pipes_count(c: &mut Context<'_>, this: RootId) -> Outcome {
    let pipes = get(c, this, "pipes")?;
    get(c, pipes, "length")
}

/// The writes still buffered: the buffer's length less its read index.
fn buffered_request_count(c: &mut Context<'_>, this: RootId, bits: u32) -> Outcome {
    if bits & writable::BUFFERED == 0 {
        return Ok(c.number(0.0));
    }
    let buffered = get_slot(c, this, Slot::BufferedValue)?;
    let length = super::super::number(c, buffered, "length")?;
    let index = super::super::number(c, this, "bufferedIndex")?;
    Ok(c.number(length - index))
}

/// A state accessor's setter.
pub(crate) fn field_set(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let field = field(field_index(c)?);
    let value = arg(c, args, 0);
    let truthy = c.truthy_rooted(value)?;
    match field {
        Field::Flag(bit) => set_flag(c, this, bit, truthy)?,
        Field::Held {
            bit, slot, always, ..
        } => set_held(c, this, bit, slot, always, value, truthy)?,
        Field::DefaultEncoding(bit) => set_default_encoding(c, this, bit, value)?,
        Field::Tristate { has, on, .. } => set_tristate(c, this, has, on, value, truthy)?,
        Field::Paused => set_paused(c, this, truthy)?,
        Field::PipesCount | Field::BufferedRequestCount => {}
    }
    Ok(c.undefined())
}

/// `bit` set when `truthy`, cleared otherwise.
fn set_flag(c: &mut Context<'_>, this: RootId, bit: u32, truthy: bool) -> Result<(), RootedError> {
    if truthy {
        change(c, this, bit, 0)?;
    } else {
        change(c, this, 0, bit)?;
    }
    Ok(())
}

/// A held value: stored when `always` or truthy, and its bit follows the truthiness.
fn set_held(
    c: &mut Context<'_>,
    this: RootId,
    bit: u32,
    slot: Slot,
    always: bool,
    value: RootId,
    truthy: bool,
) -> Result<(), RootedError> {
    if always || truthy {
        put_slot(c, this, slot, value)?;
    }
    set_flag(c, this, bit, truthy)
}

/// The default encoding: its bit while it is `utf8`/`utf-8`, the held name otherwise.
fn set_default_encoding(
    c: &mut Context<'_>,
    this: RootId,
    bit: u32,
    value: RootId,
) -> Result<(), RootedError> {
    let utf8 = c
        .string_text(value)?
        .is_some_and(|name| name == "utf8" || name == "utf-8");
    if utf8 {
        change(c, this, bit, 0)?;
    } else {
        change(c, this, 0, bit)?;
        put_slot(c, this, Slot::DefaultEncodingValue, value)?;
    }
    Ok(())
}

/// A tristate: cleared for nullish values, else `has` with `on` following the truthiness.
fn set_tristate(
    c: &mut Context<'_>,
    this: RootId,
    has: u32,
    on: u32,
    value: RootId,
    truthy: bool,
) -> Result<(), RootedError> {
    if is_nullish(c, value) {
        change(c, this, 0, has | on)?;
    } else if truthy {
        change(c, this, has | on, 0)?;
    } else {
        change(c, this, has, on)?;
    }
    Ok(())
}

/// `paused`: the `HAS_PAUSED` record, then the `PAUSED` bit.
fn set_paused(c: &mut Context<'_>, this: RootId, truthy: bool) -> Result<(), RootedError> {
    change(c, this, readable::HAS_PAUSED, 0)?;
    set_flag(c, this, readable::PAUSED, truthy)
}

fn define_fields(
    c: &mut Context<'_>,
    prototype: RootId,
    fields: &[(&str, Field)],
    first: usize,
) -> Result<(), RootedError> {
    for (offset, (name, field)) in fields.iter().enumerate() {
        define_field(c, prototype, name, first + offset, read_only(*field))?;
    }
    Ok(())
}

fn define_field(
    c: &mut Context<'_>,
    prototype: RootId,
    name: &str,
    index: usize,
    read_only: bool,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    let members = [Member::Accessor(AccessorMember {
        key: MemberKey::Rooted(key),
        getter: crate::host::shared_vm::marked_operation!("streamStateFieldGet"),
        setter: (!read_only)
            .then(|| crate::host::shared_vm::marked_operation!("streamStateFieldSet")),
        getter_data: MethodData::Index(index as f64),
        setter_data: MethodData::Index(index as f64),
        naming: AccessorName::Bare,
    })];
    install_members(c, prototype, &members, Attrs::of(&[]), &[])
}

pub(crate) fn build_readable_state(c: &mut Context<'_>) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamReadableState"),
        "ReadableState",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    define_fields(c, prototype, READABLE_FIELDS, 0)?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Rooted(intrinsic(c, |i| i.slot(Slot::OnConstructed))?),
            crate::host::shared_vm::marked_operation!("streamReadableOnConstructed"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("onConstructed")),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    Ok(constructor)
}

pub(crate) fn build_writable_state(c: &mut Context<'_>) -> Outcome {
    let constructor = c.host_constructor_named(
        crate::host::shared_vm::operation!("streamWritableState"),
        "WritableState",
    )?;
    let prototype = get(c, constructor, "prototype")?;
    define_fields(c, prototype, WRITABLE_FIELDS, READABLE_FIELDS.len())?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Name("getBuffer"),
            crate::host::shared_vm::marked_operation!("streamWritableGetBuffer"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("getBuffer")),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    define_field(
        c,
        prototype,
        "bufferedRequestCount",
        READABLE_FIELDS.len() + WRITABLE_FIELDS.len(),
        true,
    )?;
    let members = [Member::Method(
        Method::keyed(
            MemberKey::Rooted(intrinsic(c, |i| i.slot(Slot::OnConstructed))?),
            crate::host::shared_vm::marked_operation!("streamWritableOnConstructed"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("onConstructed")),
    )];
    install_members(c, prototype, &members, Attrs::ENUMERABLE, &[])?;
    Ok(constructor)
}
