//! The class half of the DOM classes: members installed on prototypes, the `Event`,
//! `CustomEvent` and `EventTarget` constructors (`install`), and the custom inspection they share.
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::host_members;

mod events;
mod inspect;
mod model;
pub(crate) use events::install;
pub(in crate::modules) use inspect::{Shallow, custom_inspect};
pub(crate) use model::{Attrs, Key, WellKnown};
pub(in crate::modules) use model::{
    Accessor, AccessorName, Attr, AttrUpdate, DataValue, DescriptorSlots, FunctionName, Member,
    Method, MethodData, plain_method, plain_method_keyed,
};

/// The argument position of a custom inspection's `inspect` function.
const INSPECT_FN_ARG: usize = 2;

/// Defines `members` on `holder` with `attrs` for each member, as Node's classes define them
/// (`Attrs` gives writability, enumerability and configurability). `captures` are the values
/// the members' `Capture`, `Members`, `Runtime`, `Copy`, `AccessorValues` and `Descriptor`
/// slots refer to.
pub(in crate::modules) fn install_members(
    c: &mut Context<'_>,
    holder: RootId,
    members: &[Member],
    attrs: Attrs,
    captures: &[RootId],
) -> Result<(), RootedError> {
    let mut functions: Vec<Option<RootId>> = Vec::with_capacity(members.len());
    for &member in members {
        let function = install_member(c, holder, &functions, member, attrs, captures)?;
        functions.push(function);
    }
    Ok(())
}

/// Defines one member, returning the function it defines when it is a method.
fn install_member(
    c: &mut Context<'_>,
    holder: RootId,
    functions: &[Option<RootId>],
    member: Member,
    attrs: Attrs,
    captures: &[RootId],
) -> Result<Option<RootId>, RootedError> {
    match member {
        Member::Method(method) => install_method(c, holder, method, attrs, captures).map(Some),
        Member::Accessor(accessor) => {
            install_accessor(c, holder, accessor, attrs, captures).map(|()| None)
        }
        Member::Alias(key, of, alias_attrs) => {
            install_alias(c, holder, functions, key, of, alias_attrs).map(|()| None)
        }
        Member::Copy { from, key } => install_copy(c, holder, captures, from, key).map(|()| None),
        Member::AccessorValues { key, get, set } => {
            install_accessor_values(c, holder, captures, key, get, set, attrs).map(|()| None)
        }
        Member::Descriptor { key, fields } => {
            install_descriptor(c, holder, captures, key, fields).map(|()| None)
        }
        Member::Data(key, value) => {
            install_data(c, holder, captures, key, value, attrs).map(|()| None)
        }
    }
}

/// Defines an accessor pair from the captured functions named by `get` and `set`.
fn install_accessor_values(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    key: Key,
    get: Option<usize>,
    set: Option<usize>,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let get = accessor_side(c, captures, get)?;
    let set = accessor_side(c, captures, set)?;
    define_accessor(c, holder, key, get, set, attrs)
}

/// Defines a data member whose value is built, a constant, or a capture.
fn install_data(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    key: Key,
    value: DataValue,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let value = data_value(c, captures, value)?;
    define_member(c, holder, key, value, attrs)
}

/// Defines an alias of the function at position `of` of the same table under `key`.
fn install_alias(
    c: &mut Context<'_>,
    holder: RootId,
    functions: &[Option<RootId>],
    key: Key,
    of: usize,
    alias_attrs: Attrs,
) -> Result<(), RootedError> {
    let function = functions
        .get(of)
        .copied()
        .flatten()
        .ok_or_else(|| RootedError::host("alias target is not a method"))?;
    define_member(c, holder, key, function, alias_attrs)
}

/// Copies the own property of the object at capture `from` under `key`, with its whole descriptor.
fn install_copy(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    from: usize,
    key: Key,
) -> Result<(), RootedError> {
    let source = *captures
        .get(from)
        .ok_or_else(|| RootedError::host("missing captured copy source"))?;
    let key = key_value(c, key)?;
    let fields = c
        .own_property_fields_rooted(source, key)?
        .ok_or_else(|| RootedError::host("a copied member is not an own property"))?;
    check_defined(c.define_property_fields_rooted(holder, key, fields)?)
}

/// Defines `key` from a descriptor whose fields are read from the captures.
fn install_descriptor(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    key: Key,
    fields: DescriptorSlots,
) -> Result<(), RootedError> {
    let key = key_value(c, key)?;
    let fields = fields.to_fields(captures)?;
    check_defined(c.define_property_fields_rooted(holder, key, fields)?)
}

/// The value of a data member: a constant, a value built at install time, or a capture.
fn data_value(
    c: &mut Context<'_>,
    captures: &[RootId],
    value: DataValue,
) -> Result<RootId, RootedError> {
    Ok(match value {
        DataValue::Number(number) => c.number(number),
        DataValue::Text(text) => c.string_rooted(text),
        DataValue::Boolean(boolean) => c.boolean(boolean),
        DataValue::Computed(build) => build(c)?,
        DataValue::Capture(slot) => *captures
            .get(slot)
            .ok_or_else(|| RootedError::host("missing captured data value"))?,
    })
}

/// Defines an alias of the function at position `of` of the same table under `key`.
fn install_alias(
    c: &mut Context<'_>,
    holder: RootId,
    functions: &[Option<RootId>],
    key: Key,
    of: usize,
    alias_attrs: Attrs,
) -> Result<(), RootedError> {
    let function = functions
        .get(of)
        .copied()
        .flatten()
        .ok_or_else(|| RootedError::host("alias target is not a method"))?;
    define_member(c, holder, key, function, alias_attrs)
}

/// Copies the own property of the object at capture `from` under `key`, with its whole descriptor.
fn install_copy(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    from: usize,
    key: Key,
) -> Result<(), RootedError> {
    let source = *captures
        .get(from)
        .ok_or_else(|| RootedError::host("missing captured copy source"))?;
    let key = key_value(c, key)?;
    let fields = c
        .own_property_fields_rooted(source, key)?
        .ok_or_else(|| RootedError::host("a copied member is not an own property"))?;
    check_defined(c.define_property_fields_rooted(holder, key, fields)?)
}

/// Defines `key` from a descriptor whose fields are read from the captures.
fn install_descriptor(
    c: &mut Context<'_>,
    holder: RootId,
    captures: &[RootId],
    key: Key,
    fields: DescriptorSlots,
) -> Result<(), RootedError> {
    let key = key_value(c, key)?;
    let fields = fields.to_fields(captures)?;
    check_defined(c.define_property_fields_rooted(holder, key, fields)?)
}

/// The value of a data member: a constant, a value built at install time, or a capture.
fn data_value(c: &mut Context<'_>, captures: &[RootId], value: DataValue) -> Result<RootId, RootedError> {
    Ok(match value {
        DataValue::Number(number) => c.number(number),
        DataValue::Text(text) => c.string_rooted(text),
        DataValue::Boolean(boolean) => c.boolean(boolean),
        DataValue::Computed(build) => build(c)?,
        DataValue::Capture(slot) => *captures
            .get(slot)
            .ok_or_else(|| RootedError::host("missing captured data value"))?,
    })
}

/// One side of an accessor: the capture at `slot`, or `undefined` when there is none.
fn accessor_side(
    c: &mut Context<'_>,
    captures: &[RootId],
    slot: Option<usize>,
) -> Result<RootId, RootedError> {
    match slot {
        Some(slot) => capture(captures, slot),
        None => Ok(c.undefined()),
    }
}

/// Defines `value` under `key` on `holder` with the data attributes of `attrs`.
fn define_member(
    c: &mut Context<'_>,
    holder: RootId,
    key: Key,
    value: RootId,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let key = key_value(c, key)?;
    let defined = c.define_data_property_rooted(
        holder,
        key,
        value,
        attrs.has(Attr::Writable),
        attrs.has(Attr::Enumerable),
        attrs.has(Attr::Configurable),
    )?;
    check_defined(defined)
}

/// `Ok` when the define succeeded; a refused define is a host error, as the hand installs report.
fn check_defined(defined: bool) -> Result<(), RootedError> {
    if defined {
        Ok(())
    } else {
        Err(RootedError::host("cannot install a class member"))
    }
}

/// The property key a `Key` denotes.
fn key_value(c: &mut Context<'_>, key: Key) -> Result<RootId, RootedError> {
    match key {
        Key::Name(name) => Ok(c.string_rooted(name)),
        Key::Symbol(symbol) => well_known(c, symbol),
        Key::Rooted(key) => Ok(key),
    }
}

/// The realm's well-known symbol, or `Symbol.for` of Node's inspection name.
fn well_known(c: &mut Context<'_>, symbol: WellKnown) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let constructor = get(c, global, "Symbol")?;
    match symbol.property() {
        Some(property) => get(c, constructor, property),
        None => {
            let registry = get(c, constructor, "for")?;
            let description = c.string_rooted("nodejs.util.inspect.custom");
            c.call_rooted(registry, constructor, &[description])
        }
    }
}

/// A method member: a function named by its `name`, with its `data` and `length`, defined
/// with `attrs`. Returns the function.
fn install_method(
    c: &mut Context<'_>,
    holder: RootId,
    method: Method,
    attrs: Attrs,
    captures: &[RootId],
) -> Result<RootId, RootedError> {
    let name = match method.name {
        FunctionName::Key => method.key.function_name(c)?,
        FunctionName::Empty => String::new(),
        FunctionName::Exact(name) => name.to_owned(),
        FunctionName::Runtime(slot) => {
            let value = *captures
                .get(slot)
                .ok_or_else(|| RootedError::host("missing captured function name"))?;
            c.string_text(value)?
                .ok_or_else(|| RootedError::host("a function name is not a string"))?
        }
    };
    let function = function_with_data(c, method.op, &name, method.data, captures)?;
    if let Some(length) = method.length {
        let length = Member::Data(Key::Name("length"), DataValue::Number(f64::from(length)));
        install_members(c, function, &[length], Attrs::CONFIGURABLE, &[])?;
    }
    define_member(c, holder, method.key, function, attrs)?;
    Ok(function)
}

/// A host function named `name` that runs `op` with `data`.
fn function_with_data(
    c: &mut Context<'_>,
    op: MarkedOperation,
    name: &str,
    data: MethodData,
    captures: &[RootId],
) -> Result<RootId, RootedError> {
    let op = op.id();
    match data {
        MethodData::Plain => c.host_function_named(op, name),
        MethodData::Index(index) => {
            let data = c.number(index);
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Text(text) => {
            let data = c.string_rooted(text);
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Capture(slot) => {
            let data = *captures
                .get(slot)
                .ok_or_else(|| RootedError::host("missing captured method data"))?;
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Members(index) => {
            let data = host_members::data_array(c, index, captures)?;
            c.host_function_named_with_data(op, name, data)
        }
    }
}

/// An accessor member: `get name` and, when given, `set name`, both with the accessor's data.
fn install_accessor(
    c: &mut Context<'_>,
    holder: RootId,
    accessor: Accessor,
    attrs: Attrs,
    captures: &[RootId],
) -> Result<(), RootedError> {
    let (get_name, set_name) = match accessor.naming {
        AccessorName::Keyed => {
            let name = accessor.key.function_name(c)?;
            (format!("get {name}"), format!("set {name}"))
        }
        AccessorName::Bare => ("get".to_owned(), "set".to_owned()),
        AccessorName::Exact(name) => (name.to_owned(), name.to_owned()),
        AccessorName::Split { get, set } => (get.to_owned(), set.to_owned()),
    };
    let get_fn = function_with_data(
        c,
        accessor.getter,
        &get_name,
        accessor.getter_data,
        captures,
    )?;
    let set_fn = match accessor.setter {
        Some(setter) => function_with_data(c, setter, &set_name, accessor.setter_data, captures)?,
        None => c.undefined(),
    };
    define_accessor(c, holder, accessor.key, get_fn, set_fn, attrs)
}

/// Defines `key` on `holder` as an accessor with the getter and setter `get` and `set`, with
/// the enumerability and configurability of `attrs`.
fn define_accessor(
    c: &mut Context<'_>,
    holder: RootId,
    key: Key,
    get: RootId,
    set: RootId,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let key = key_value(c, key)?;
    let defined = c.define_property_fields_rooted(
        holder,
        key,
        DescriptorFields {
            get: Some(get),
            set: Some(set),
            enumerable: Some(attrs.has(Attr::Enumerable)),
            configurable: Some(attrs.has(Attr::Configurable)),
            ..Default::default()
        },
    )?;
    check_defined(defined)
}

/// Defines `prototype[Symbol.for('nodejs.util.inspect.custom')]` as the `operation` method.
fn install_inspect_custom(
    c: &mut Context<'_>,
    prototype: RootId,
    symbol: RootId,
    operation: MarkedOperation,
) -> Result<(), RootedError> {
    let registry = get(c, symbol, "for")?;
    let description = c.string_rooted("nodejs.util.inspect.custom");
    let key = c.call_rooted(registry, symbol, &[description])?;
    let inspect = plain_method_keyed(
        Key::Rooted(key),
        operation,
        FunctionName::Exact("[nodejs.util.inspect.custom]"),
    );
    install_members(c, prototype, &[inspect], Attrs::HIDDEN, &[])
}

/// `Symbol.toStringTag` and `util.inspect.custom` on a class prototype, whose constructor's
/// `prototype` then becomes read-only, as a class declaration's is.
pub(in crate::modules) fn install_tag_and_inspect(
    c: &mut Context<'_>,
    prototype: RootId,
    tag: &str,
    inspect_operation: Option<MarkedOperation>,
) -> Result<(), RootedError> {
    let constructor = get(c, prototype, "constructor")?;
    install_members(
        c,
        constructor,
        &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    if let Some(operation) = inspect_operation {
        install_inspect_custom(c, prototype, symbol, operation)?;
    }
    let key = get(c, symbol, "toStringTag")?;
    let value = c.string_rooted(tag);
    let to_string_tag = Member::Data(Key::Rooted(key), DataValue::Capture(0));
    install_members(
        c,
        prototype,
        &[to_string_tag],
        Attrs::CONFIGURABLE,
        &[value],
    )?;
    Ok(())
}
