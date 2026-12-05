//! The members `dns` and `dns/promises` export: the lookup entry points and result order, the
//! Resolver classes and default resolver, and the error codes both surfaces share.

use super::delivery::Delivery;
use super::intrinsics::{intrinsic, intrinsics};
use super::lookup::validate_order;
use super::resolver::resolver_set_servers;
use super::tables::{DEFAULT_RESOLVER_METHODS, ERROR_CODES};
use crate::host::shared_vm::marked_operation;
use crate::modules::js::{Context, Outcome, arg, call_method, get, put};
use quench_runtime::{RootId, RootedError};

pub(crate) fn get_default_result_order(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    intrinsic(c, "order")
}

pub(crate) fn set_default_result_order(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let order = arg(c, args, 0);
    let order = validate_order(c, order, "dnsOrder")?;
    let holder = intrinsics(c)?.holder;
    let order = c.string_rooted(&order);
    put(c, holder, "order", order)?;
    Ok(c.undefined())
}

/// The module `setServers`: the default resolver's servers, which both surfaces share.
pub(crate) fn set_default_servers(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let resolver = intrinsic(c, "defaultResolver")?;
    resolver_set_servers(c, resolver, args)
}

/// The members `dns` and `dns/promises` share, in export order up to the error codes.
fn surface(c: &mut Context<'_>, target: RootId, delivery: Delivery) -> Result<(), RootedError> {
    entry_points(c, target, delivery)?;
    if delivery == Delivery::Callback {
        address_flags(c, target)?;
    }
    for code in ERROR_CODES {
        let value = c.string_rooted(&format!("E{code}"));
        put(c, target, code, value)?;
    }
    default_resolver_members(c, target, delivery)
}

/// `lookup`, `lookupService` and the Resolver class of a surface, then its result order.
fn entry_points(
    c: &mut Context<'_>,
    target: RootId,
    delivery: Delivery,
) -> Result<(), RootedError> {
    let (lookup, service, class) = match delivery {
        Delivery::Callback => (
            marked_operation!("dnsLookup"),
            marked_operation!("dnsLookupService"),
            "Resolver",
        ),
        Delivery::Promise => (
            marked_operation!("dnsLookupPromise"),
            marked_operation!("dnsLookupServicePromise"),
            "PromisesResolver",
        ),
    };
    let lookup = c.host_function_named(lookup.id(), "lookup")?;
    put(c, target, "lookup", lookup)?;
    let service = c.host_function_named(service.id(), "lookupService")?;
    put(c, target, "lookupService", service)?;
    let class = intrinsic(c, class)?;
    put(c, target, "Resolver", class)?;
    result_order_members(c, target)
}

fn result_order_members(c: &mut Context<'_>, target: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        (
            "getDefaultResultOrder",
            marked_operation!("dnsGetDefaultResultOrder"),
        ),
        (
            "setDefaultResultOrder",
            marked_operation!("dnsSetDefaultResultOrder"),
        ),
        ("setServers", marked_operation!("dnsSetDefaultServers")),
    ] {
        let function = c.host_function_named(operation.id(), name)?;
        put(c, target, name, function)?;
    }
    Ok(())
}

/// The callback surface's `AI_*` flags, read off the binding.
fn address_flags(c: &mut Context<'_>, target: RootId) -> Result<(), RootedError> {
    let binding = intrinsics(c)?.binding;
    for (name, constant) in [
        ("ADDRCONFIG", "AI_ADDRCONFIG"),
        ("ALL", "AI_ALL"),
        ("V4MAPPED", "AI_V4MAPPED"),
    ] {
        let value = get(c, binding, constant)?;
        put(c, target, name, value)?;
    }
    Ok(())
}

/// The default resolver's methods, bound to it.
fn default_resolver_members(
    c: &mut Context<'_>,
    target: RootId,
    delivery: Delivery,
) -> Result<(), RootedError> {
    let resolver = match delivery {
        Delivery::Callback => "defaultResolver",
        Delivery::Promise => "promisesDefaultResolver",
    };
    let resolver = intrinsic(c, resolver)?;
    for name in DEFAULT_RESOLVER_METHODS {
        let function = get(c, resolver, name)?;
        let bound = call_method(c, function, "bind", &[resolver])?;
        put(c, target, name, bound)?;
    }
    Ok(())
}

pub(crate) fn promises(c: &mut Context<'_>) -> Outcome {
    crate::host::shared_vm::commonjs::cached_native_binding(c, "\0dns:promises", |c| {
        let module = c.object_rooted()?;
        surface(c, module, Delivery::Promise)?;
        Ok(module)
    })
}

pub(crate) fn module(c: &mut Context<'_>) -> Outcome {
    let module = c.object_rooted()?;
    surface(c, module, Delivery::Callback)?;
    let promises = promises(c)?;
    put(c, module, "promises", promises)?;
    Ok(module)
}
