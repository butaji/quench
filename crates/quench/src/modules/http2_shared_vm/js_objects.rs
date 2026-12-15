//! Building the host objects the classes are made of: methods, `Proxy` handlers, bound
//! functions, `util.inspect` hooks and the object copies Node's `ObjectAssign` and spread make.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;

/// Methods as a `class` body defines them: writable, configurable and not enumerable.
pub(super) fn class_methods<M: crate::modules::host_members::Members>(
    c: &mut Context<'_>,
    target: RootId,
    members: &[(&str, M)],
) -> Result<(), RootedError> {
    for &(name, member) in members {
        let value = function(c, member, name, &[])?;
        let key = c.string_rooted(name);
        define_data(c, target, &[(Key::Rooted(key), value)], Attrs::HIDDEN)?;
    }
    Ok(())
}

/// `new Proxy(target, handler)`.
pub(super) fn proxy(c: &mut Context<'_>, target: RootId, handler: RootId) -> Outcome {
    let global = c.global_root()?;
    let class = get(c, global, "Proxy")?;
    c.construct_rooted(class, class, &[target, handler])
}

/// The `Proxy` over `target` with a `handler` instance, made once and kept in its
/// `ProxySocket` slot (`session.socket`, `req.socket`, `res.socket`).
pub(super) fn cached_socket_proxy(c: &mut Context<'_>, target: RootId, handler: Class) -> Outcome {
    let cached = get_slot(c, target, Slot::ProxySocket)?;
    if c.is_object_rooted(cached)? {
        return Ok(cached);
    }
    let handler = class(c, handler)?;
    let proxy = proxy(c, target, handler)?;
    put_slot(c, target, Slot::ProxySocket, proxy)?;
    Ok(proxy)
}

/// A `Proxy` handler of the given traps.
pub(super) fn proxy_handler<M: crate::modules::host_members::Members>(
    c: &mut Context<'_>,
    traps: &[(&str, M)],
) -> Outcome {
    let handler = c.null_object_rooted()?;
    for &(name, member) in traps {
        let trap = function(c, member, name, &[])?;
        put(c, handler, name, trap)?;
    }
    Ok(handler)
}

/// `value` bound to `receiver` when it is a function (`value.bind(receiver)`), else itself.
pub(super) fn bound(c: &mut Context<'_>, value: RootId, receiver: RootId) -> Outcome {
    if c.is_callable_rooted(value)? {
        call_method(c, value, "bind", &[receiver])
    } else {
        Ok(value)
    }
}

/// `[util.inspect.custom](depth)`: `${name} ${format(fields)}`, or the object itself when
/// `depth` is negative.
pub(super) fn inspect_as(
    c: &mut Context<'_>,
    this: RootId,
    depth: RootId,
    name: &str,
    fields: RootId,
) -> Outcome {
    if c.rooted_value(depth)
        .and_then(|value| value.as_number())
        .is_some_and(|depth| depth < 0.0)
    {
        return Ok(this);
    }
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let shown = c.call_rooted(inspect, undefined, &[fields])?;
    let shown = c.to_string(shown)?;
    Ok(c.string_rooted(&format!("{name} {shown}")))
}

/// Install `[util.inspect.custom]` as member `member`.
pub(super) fn install_inspect<M: crate::modules::host_members::Members>(
    c: &mut Context<'_>,
    prototype: RootId,
    member: M,
) -> Result<(), RootedError> {
    let key = crate::modules::stream_shared_vm::utils::registered_symbol(
        c,
        "nodejs.util.inspect.custom",
    )?;
    let inspect = function(c, member, "[nodejs.util.inspect.custom]", &[])?;
    define_data(c, prototype, &[(Key::Rooted(key), inspect)], Attrs::HIDDEN)
}

/// A host closure of member `member` over `captures`.
pub(super) fn closure<M: crate::modules::host_members::Members>(
    c: &mut Context<'_>,
    member: M,
    captures: &[RootId],
) -> Outcome {
    function(c, member, "", captures)
}

/// `ObjectAssign(target, source)`: `source`'s own enumerable properties, when it is an object.
pub(super) fn assign(
    c: &mut Context<'_>,
    target: RootId,
    source: RootId,
) -> Result<(), RootedError> {
    if !c.is_object_rooted(source)? {
        return Ok(());
    }
    for key in c.enumerable_own_keys_rooted(source, true, true)? {
        let value = c.get_property_rooted(source, key)?;
        c.set_property_rooted(target, key, value, target)?;
    }
    Ok(())
}

/// `{ ...source }`.
pub(super) fn spread(c: &mut Context<'_>, source: RootId) -> Outcome {
    let copy = c.object_rooted()?;
    assign(c, copy, source)?;
    Ok(copy)
}
