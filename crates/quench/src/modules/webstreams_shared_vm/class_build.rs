//! Class installation: members, accessors, symbol-keyed methods and the class constructors.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// A class member: a method, or an accessor with an optional setter, by family member.
pub(crate) enum ClassMember<M> {
    Method(&'static str, M, u32),
    Getter(&'static str, M),
}

/// Installs `members` enumerable on `holder`, as `ObjectDefineProperties` with
/// `kEnumerableProperty` leaves Node's class members.
pub(crate) fn install<M: Members>(
    c: &mut Context<'_>,
    holder: RootId,
    members: &[ClassMember<M>],
) -> Done {
    for member in members {
        match *member {
            ClassMember::Method(name, member, length) => {
                let function = method_function(c, member, name, length)?;
                let key = c.string_rooted(name);
                install_members(
                    c,
                    holder,
                    &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                    Attrs::ENUMERABLE,
                    &[function],
                )?;
            }
            ClassMember::Getter(name, member) => {
                let getter = method_function(c, member, &format!("get {name}"), 0)?;
                let key = c.string_rooted(name);
                let undefined = c.undefined();
                let fields = DescriptorFields {
                    get: Some(getter),
                    set: Some(undefined),
                    enumerable: Some(true),
                    configurable: Some(true),
                    ..Default::default()
                };
                c.define_property_fields_rooted(holder, key, fields)?;
            }
        }
    }
    Ok(())
}

/// A host function of `member` named `name` whose `length` is `length`.
pub(crate) fn method_function<M: Members>(
    c: &mut Context<'_>,
    member: M,
    name: &str,
    length: u32,
) -> Outcome {
    let function = host_members::function(c, member, name, &[])?;
    set_length(c, function, length)?;
    Ok(function)
}

pub(crate) fn set_length(c: &mut Context<'_>, function: RootId, length: u32) -> Done {
    let value = c.number(f64::from(length));
    install_members(
        c,
        function,
        &[Member::Data(Key::Name("length"), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[value],
    )
}

/// A symbol-keyed non-enumerable method or getter on `holder`.
pub(crate) fn install_symbol_method<M: Members>(
    c: &mut Context<'_>,
    holder: RootId,
    symbol: &str,
    member: M,
    name: &str,
) -> Done {
    let key = intrinsic(c, symbol)?;
    let function = method_function(c, member, name, 0)?;
    install_members(
        c,
        holder,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::HIDDEN,
        &[function],
    )?;
    Ok(())
}

pub(crate) fn install_symbol_getter<M: Members>(
    c: &mut Context<'_>,
    holder: RootId,
    symbol: &str,
    member: M,
    name: &str,
) -> Done {
    let key = intrinsic(c, symbol)?;
    let getter = method_function(c, member, name, 0)?;
    let undefined = c.undefined();
    let fields = DescriptorFields {
        get: Some(getter),
        set: Some(undefined),
        enumerable: Some(false),
        configurable: Some(true),
        ..Default::default()
    };
    c.define_property_fields_rooted(holder, key, fields)?;
    Ok(())
}

/// The class of `brand`, constructed by `member` with `length` parameters: its prototype
/// gets `Symbol.toStringTag` and the custom inspection `inspect`.
pub(crate) fn class<M: Members>(
    c: &mut Context<'_>,
    brand: Brand,
    member: M,
    length: u32,
    inspect: M,
) -> Outcome {
    class_with(c, brand, member, length, inspect, true)
}

/// `class` with `members` installed on its prototype: the constructor and the prototype.
pub(crate) fn member_class<M: Members>(
    c: &mut Context<'_>,
    brand: Brand,
    (member, length, inspect): (M, u32, M),
    members: &[ClassMember<M>],
) -> Result<(RootId, RootId), RootedError> {
    let constructor = class(c, brand, member, length, inspect)?;
    let prototype = get(c, constructor, "prototype")?;
    install(c, prototype, members)?;
    Ok((constructor, prototype))
}

/// `member_class`, published in `table` under the brand's name.
pub(crate) fn publish_class<M: Members>(
    c: &mut Context<'_>,
    table: RootId,
    brand: Brand,
    construction: (M, u32, M),
    members: &[ClassMember<M>],
) -> Done {
    let (constructor, _) = member_class(c, brand, construction, members)?;
    put(c, table, brand.name(), constructor)
}

/// `class`, with `Symbol.toStringTag` only when `tagged` (Node's encoding streams lack one).
pub(crate) fn class_with<M: Members>(
    c: &mut Context<'_>,
    brand: Brand,
    member: M,
    length: u32,
    inspect: M,
    tagged: bool,
) -> Outcome {
    let constructor = host_members::constructor(c, member, brand.name())?;
    set_length(c, constructor, length)?;
    let prototype = get(c, constructor, "prototype")?;
    install_members(
        c,
        constructor,
        &[Member::Data(Key::Name("prototype"), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[prototype],
    )?;
    if tagged {
        let tag = intrinsic(c, key::TO_STRING_TAG)?;
        let name = c.string_rooted(brand.name());
        install_members(
            c,
            prototype,
            &[Member::Data(Key::Rooted(tag), DataValue::Capture(0))],
            Attrs::CONFIGURABLE,
            &[name],
        )?;
    }
    install_symbol_method(
        c,
        prototype,
        key::INSPECT,
        inspect,
        "[nodejs.util.inspect.custom]",
    )?;
    Ok(constructor)
}

/// Node's `customInspect(depth, options, name, data)`; `args` are `(depth, options)`.
pub(crate) fn custom_inspect(
    c: &mut Context<'_>,
    this: RootId,
    name: &str,
    data: RootId,
    args: &[RootId],
) -> Outcome {
    let depth = arg(c, args, 0);
    if c.rooted_value(depth)
        .and_then(|value| value.as_number())
        .is_some_and(|depth| depth < 0.0)
    {
        return Ok(this);
    }
    let options = arg(c, args, 1);
    let copy = c.object_rooted()?;
    if c.is_object_rooted(options)? {
        for (key, value) in c
            .plain_enumerable_entries_rooted(options)
            .unwrap_or_default()
        {
            put(c, copy, &key, value)?;
        }
        let depth = get(c, options, "depth")?;
        let next = if is_nullish(c, depth) {
            c.null()
        } else {
            let depth = c.to_number(depth)?;
            c.number(depth - 1.0)
        };
        put(c, copy, "depth", next)?;
    }
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[data, copy])?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("{name} {text}")))
}
