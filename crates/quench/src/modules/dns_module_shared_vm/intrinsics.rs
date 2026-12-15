//! The module's fixed members: the cached holder object with the binding, the Resolver
//! classes and their default instances.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::delivery::{method, Delivery};
use super::tables::{ORDERS, QUERIES};
use crate::host::shared_vm::marked_operation;
use crate::modules::js::{get, put, Context, Outcome};
use quench_runtime::{RootId, RootedError};

/// The module's fixed members.
pub(super) struct Intrinsics {
    pub(super) holder: RootId,
    pub(super) binding: RootId,
}

pub(super) fn intrinsics(c: &mut Context<'_>) -> Result<Intrinsics, RootedError> {
    let holder =
        crate::host::shared_vm::commonjs::cached_native_binding(c, "\0dns:intrinsics", build)?;
    let binding = get(c, holder, "binding")?;
    Ok(Intrinsics { holder, binding })
}

pub(super) fn intrinsic(c: &mut Context<'_>, name: &str) -> Outcome {
    let holder = intrinsics(c)?.holder;
    get(c, holder, name)
}

fn build(c: &mut Context<'_>) -> Outcome {
    let holder = c.null_object_rooted()?;
    let binding = crate::host::shared_vm::commonjs::cares_binding(c)?;
    put(c, holder, "binding", binding)?;
    let order = c.string_rooted(ORDERS[0].0);
    put(c, holder, "order", order)?;
    let warned = c.boolean(false);
    put(c, holder, "warned", warned)?;

    let (base, prototype) = resolver_base_class(c)?;
    put(c, holder, "ResolverBase", base)?;
    for delivery in [Delivery::Callback, Delivery::Promise] {
        resolver_class(c, holder, (base, prototype), delivery)?;
    }
    let callback_default = get(c, holder, "defaultResolver")?;
    let handle = get(c, callback_default, "_handle")?;
    let promises_default = get(c, holder, "promisesDefaultResolver")?;
    put(c, promises_default, "_handle", handle)?;
    Ok(holder)
}

/// `ResolverBase`, with the methods every Resolver shares; returns the class and prototype.
fn resolver_base_class(c: &mut Context<'_>) -> Result<(RootId, RootId), RootedError> {
    let base = c.host_constructor_named(
        crate::host::shared_vm::operation!("dnsResolverBase"),
        "ResolverBase",
    )?;
    let prototype = get(c, base, "prototype")?;
    let undefined = c.undefined();
    for (name, operation) in [
        ("cancel", marked_operation!("dnsResolverCancel")),
        ("getServers", marked_operation!("dnsResolverGetServers")),
        ("setServers", marked_operation!("dnsResolverSetServers")),
        (
            "setLocalAddress",
            marked_operation!("dnsResolverSetLocalAddress"),
        ),
    ] {
        method(c, prototype, name, operation.id(), undefined)?;
    }
    Ok((base, prototype))
}

/// The `Resolver` (callback) or `PromisesResolver` class with its default instance.
fn resolver_class(
    c: &mut Context<'_>,
    holder: RootId,
    (base, prototype): (RootId, RootId),
    delivery: Delivery,
) -> Result<(), RootedError> {
    let promise = c.boolean(delivery.tag());
    let resolver = c.host_constructor_named_with_data(
        crate::host::shared_vm::operation!("dnsResolverConstruct"),
        "Resolver",
        promise,
    )?;
    c.set_prototype_rooted(resolver, base)?;
    let resolver_prototype = get(c, resolver, "prototype")?;
    c.set_prototype_rooted(resolver_prototype, prototype)?;
    define_queries(c, resolver_prototype, promise)?;
    method(
        c,
        resolver_prototype,
        "resolve",
        crate::host::shared_vm::operation!("dnsResolverResolve"),
        promise,
    )?;
    let instance = c.construct_rooted(resolver, resolver, &[])?;
    let (class_name, default_name) = match delivery {
        Delivery::Callback => ("Resolver", "defaultResolver"),
        Delivery::Promise => ("PromisesResolver", "promisesDefaultResolver"),
    };
    put(c, holder, class_name, resolver)?;
    put(c, holder, default_name, instance)?;
    Ok(())
}

/// One query method per `QUERIES` row, each carrying the delivery flag and its binding name.
fn define_queries(
    c: &mut Context<'_>,
    resolver_prototype: RootId,
    promise: RootId,
) -> Result<(), RootedError> {
    for (name, binding_name, _) in QUERIES {
        let binding_name_root = c.string_rooted(binding_name);
        let data = c.array_rooted(&[promise, binding_name_root])?;
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("dnsResolverQuery"),
            binding_name,
            data,
        )?;
        let key = c.string_rooted(name);
        install_members(
            c,
            resolver_prototype,
            &[
                Member::Data(Key::Rooted(key), DataValue::Capture(0)),
            ],
            Attrs::HIDDEN,
            &[function],
        )?;
    }
    Ok(())
}
