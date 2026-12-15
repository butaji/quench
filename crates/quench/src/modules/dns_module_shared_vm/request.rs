//! Record queries: a request wrap whose completion is delivered by callback or promise, and
//! the `Resolver` query and resolve entry points that start it.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::delivery::Delivery;
use super::errors::dns_exception;
use super::intrinsics::intrinsics;
use super::resolver::handle;
use super::tables::{QUERIES, THIRD_ARG};
use crate::modules::js::{arg, call_method, get, is_undefined, put, Context, Outcome};
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{RootId, RootedError};

/// Settle a promise-delivered request with `outcome`.
fn settle(
    c: &mut Context<'_>,
    request: RootId,
    outcome: Result<RootId, RootId>,
) -> Result<(), RootedError> {
    let promise = get(c, request, "promise")?;
    match outcome {
        Ok(value) => c.resolve_promise_rooted(promise, value),
        Err(error) => c.reject_promise_rooted(promise, error),
    }
}

/// Deliver a request's outcome: through its callback, or by settling its promise.
pub(super) fn deliver(
    c: &mut Context<'_>,
    request: RootId,
    outcome: Result<&[RootId], RootId>,
) -> Result<(), RootedError> {
    let promise = get(c, request, "promise")?;
    if !is_undefined(c, promise) {
        let outcome = match outcome {
            Ok(values) => Ok(values.first().copied().unwrap_or_else(|| c.undefined())),
            Err(error) => Err(error),
        };
        return settle(c, request, outcome);
    }
    let callback = get(c, request, "callback")?;
    let undefined = c.undefined();
    match outcome {
        Ok(values) => {
            let mut arguments = vec![c.null()];
            arguments.extend_from_slice(values);
            c.call_rooted(callback, undefined, &arguments)?;
        }
        Err(error) => {
            c.call_rooted(callback, undefined, &[error])?;
        }
    }
    Ok(())
}

/// A request wrap of `class` whose completion `delivery` decides, and its pending promise.
pub(super) fn request(
    c: &mut Context<'_>,
    class: &str,
    delivery: Delivery,
    callback: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let binding = intrinsics(c)?.binding;
    let class = get(c, binding, class)?;
    let request = c.construct_rooted(class, class, &[])?;
    let result = match delivery {
        Delivery::Promise => {
            let promise = c.pending_promise_rooted()?;
            install_members(
                c,
                request,
                &[
                    Member::Data(Key::Name("promise"), DataValue::Capture(0)),
                ],
                Attrs::HIDDEN,
                &[promise],
            )?;
            promise
        }
        Delivery::Callback => {
            put(c, request, "callback", callback)?;
            request
        }
    };
    Ok((request, result))
}

/// A request the binding refused: reported on the next tick (callback) or by rejection.
pub(super) fn refuse(
    c: &mut Context<'_>,
    delivery: Delivery,
    callback: RootId,
    promise: RootId,
    error: RootId,
) -> Outcome {
    match delivery {
        Delivery::Promise => {
            c.reject_promise_rooted(promise, error)?;
            Ok(promise)
        }
        Delivery::Callback => {
            crate::modules::stream_shared_vm::next_tick(c, callback, &[error])?;
            c.object_rooted()
        }
    }
}

/// A completion whose status is an error: `dns_exception(status, syscall, hostname)`
/// delivered through `this`.
pub(super) fn deliver_failure(
    c: &mut Context<'_>,
    request: RootId,
    status: RootId,
    syscall: &str,
    hostname: RootId,
) -> Outcome {
    let error = dns_exception(c, status, syscall, Some(hostname))?;
    deliver(c, request, Err(error))?;
    Ok(c.undefined())
}

/// The delivery a `Resolver` query method was bound with, and the binding method it calls.
fn query_binding(c: &mut Context<'_>) -> Result<(Delivery, RootId, String), RootedError> {
    let data = c.host_function_data()?;
    let promise_flag = get(c, data, "0")?;
    let delivery = Delivery::of(c.truthy_rooted(promise_flag)?);
    let binding_name = get(c, data, "1")?;
    let binding_text = c.to_string(binding_name)?;
    Ok((delivery, binding_name, binding_text))
}

/// `(name, options, callback)` of a query; a callback passed in the options slot moves there.
fn query_arguments(
    c: &mut Context<'_>,
    args: &[RootId],
    delivery: Delivery,
) -> Result<(RootId, RootId, bool), RootedError> {
    let name = arg(c, args, 0);
    let mut options = arg(c, args, 1);
    let mut callback = arg(c, args, THIRD_ARG);
    if delivery == Delivery::Callback && c.is_callable_rooted(options)? {
        callback = options;
        options = c.undefined();
    }
    crate::modules::util_shared_vm::validate_string(c, name, "name")?;
    if delivery == Delivery::Callback {
        validate_function(c, callback, "callback")?;
    }
    let ttl = wants_ttl(c, options)?;
    Ok((name, callback, ttl))
}

/// `options.ttl` of a query; options that are not an object ask for no TTLs.
fn wants_ttl(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    if !c.is_object_rooted(options)? {
        return Ok(false);
    }
    let ttl = get(c, options, "ttl")?;
    c.truthy_rooted(ttl)
}

/// The request of a `Resolver` query: its binding name, hostname, completion and TTL flag.
fn query_request(
    c: &mut Context<'_>,
    delivery: Delivery,
    callback: RootId,
    binding_name: RootId,
    name: RootId,
    ttl: bool,
) -> Result<(RootId, RootId), RootedError> {
    let (request, result) = request(c, "QueryReqWrap", delivery, callback)?;
    put(c, request, "bindingName", binding_name)?;
    put(c, request, "hostname", name)?;
    let complete = c.host_function_named(
        crate::host::shared_vm::operation!("dnsOnResolve"),
        "onresolve",
    )?;
    put(c, request, "oncomplete", complete)?;
    let ttl = c.boolean(ttl);
    put(c, request, "ttl", ttl)?;
    Ok((request, result))
}

/// The binding refused a query: throw it (callback) or reject the promise.
fn query_refused(
    c: &mut Context<'_>,
    delivery: Delivery,
    result: RootId,
    status: RootId,
    binding_text: &str,
    name: RootId,
) -> Result<(), RootedError> {
    let error = dns_exception(c, status, binding_text, Some(name))?;
    if delivery == Delivery::Callback {
        return Err(c.throw(error));
    }
    c.reject_promise_rooted(result, error)
}

pub(crate) fn resolver_query(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (delivery, binding_name, binding_text) = query_binding(c)?;
    let (name, callback, ttl) = query_arguments(c, args, delivery)?;
    let (request, result) = query_request(c, delivery, callback, binding_name, name, ttl)?;
    let handle = handle(c, this)?;
    let status = call_method(c, handle, &binding_text, &[request, name])?;
    if c.truthy_rooted(status)? {
        query_refused(c, delivery, result, status, &binding_text, name)?;
    }
    Ok(result)
}

/// `onresolve(err, result, ttls)`, called with the request as receiver.
pub(crate) fn on_resolve(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (status, mut result, ttls) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARG));
    if c.truthy_rooted(status)? {
        let binding_name = get(c, this, "bindingName")?;
        let binding_name = c.to_string(binding_name)?;
        let hostname = get(c, this, "hostname")?;
        return deliver_failure(c, this, status, &binding_name, hostname);
    }
    let ttl = get(c, this, "ttl")?;
    if c.truthy_rooted(ttls)? && c.truthy_rooted(ttl)? {
        result = records_with_ttls(c, result, ttls)?;
    }
    deliver(c, this, Ok(&[result]))?;
    Ok(c.undefined())
}

/// `{ address, ttl }` records from the answer addresses and their TTLs, by index.
fn records_with_ttls(c: &mut Context<'_>, addresses: RootId, ttls: RootId) -> Outcome {
    let addresses = c.array_like_values_rooted(addresses)?;
    let ttls = c.array_like_values_rooted(ttls)?;
    let mut records = Vec::with_capacity(addresses.len());
    for (index, address) in addresses.into_iter().enumerate() {
        let record = c.object_rooted()?;
        put(c, record, "address", address)?;
        let ttl = ttls.get(index).copied().unwrap_or_else(|| c.undefined());
        put(c, record, "ttl", ttl)?;
        records.push(record);
    }
    c.array_rooted(&records)
}

pub(crate) fn resolver_resolve(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let promise_flag = c.host_function_data()?;
    let delivery = Delivery::of(c.truthy_rooted(promise_flag)?);
    let hostname = arg(c, args, 0);
    let rrtype = arg(c, args, 1);
    let mut callback = arg(c, args, THIRD_ARG);
    let record = if let Some(text) = c.string_text(rrtype)? {
        match QUERIES
            .iter()
            .find(|(_, _, record)| !record.is_empty() && *record == text)
        {
            Some(entry) => entry.0,
            None => {
                return Err(crate::modules::util_shared_vm::argument_value_error(
                    c,
                    rrtype,
                    "rrtype",
                    "is invalid",
                )?);
            }
        }
    } else if delivery == Delivery::Callback && c.is_callable_rooted(rrtype)? {
        callback = rrtype;
        "resolve4"
    } else if delivery == Delivery::Promise && is_undefined(c, rrtype) {
        "resolve4"
    } else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c, rrtype, "rrtype", "string",
        )?);
    };
    let method = get(c, this, record)?;
    let arguments: Vec<RootId> = match delivery {
        Delivery::Callback => vec![hostname, callback],
        Delivery::Promise => vec![hostname],
    };
    c.call_rooted(method, this, &arguments)
}
