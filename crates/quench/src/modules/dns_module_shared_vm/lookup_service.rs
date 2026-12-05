//! `lookupService` (`dns.lookupService` and `dns/promises.lookupService`): argument checks,
//! the `getnameinfo` request, and its completion.

use super::delivery::{Delivery, ip_family, number};
use super::errors::dns_exception;
use super::intrinsics::intrinsics;
use super::request::{deliver, deliver_failure, refuse, request};
use super::tables::{SERVICE_LOOKUP_ARGS, THIRD_ARG};
use crate::modules::js::{Context, Outcome, arg, call_method, get, is_undefined, put};
use crate::modules::util_shared_vm::validate_function;
use quench_runtime::{RootId, RootedError};

pub(crate) fn lookup_service_callback(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    lookup_service(c, Delivery::Callback, args)
}

pub(crate) fn lookup_service_promise(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    lookup_service(c, Delivery::Promise, args)
}

fn lookup_service(c: &mut Context<'_>, delivery: Delivery, args: &[RootId]) -> Outcome {
    if args.len() < required_arguments(delivery) {
        return Err(missing_arguments(c, delivery));
    }
    let (address, port, callback) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARG));
    check_address(c, address)?;
    let port_number = valid_port(c, port)?;
    if delivery == Delivery::Callback {
        validate_function(c, callback, "callback")?;
    }
    getnameinfo(c, delivery, callback, address, port_number)
}

/// A callback adds one argument to the address and port a `lookupService` call needs.
fn required_arguments(delivery: Delivery) -> usize {
    match delivery {
        Delivery::Callback => SERVICE_LOOKUP_ARGS + 1,
        Delivery::Promise => SERVICE_LOOKUP_ARGS,
    }
}

fn missing_arguments(c: &mut Context<'_>, delivery: Delivery) -> RootedError {
    let message = match delivery {
        Delivery::Callback => {
            "The \"address\", \"port\", and \"callback\" arguments must be specified"
        }
        Delivery::Promise => "The \"address\" and \"port\" arguments must be specified",
    };
    crate::modules::node_errors_shared_vm::throw_coded_type_error(
        c,
        crate::modules::codes::MISSING_ARGS,
        message,
    )
}

/// `address` must be a string that parses as an IP address.
fn check_address(c: &mut Context<'_>, address: RootId) -> Result<(), RootedError> {
    let text = crate::modules::util_shared_vm::validate_string(c, address, "address")?;
    if ip_family(&text) == 0.0 {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            address,
            "address",
            "is invalid",
        )?);
    }
    Ok(())
}

/// Start `getnameinfo` for `address` and `port`; a refused call is reported through `delivery`.
fn getnameinfo(
    c: &mut Context<'_>,
    delivery: Delivery,
    callback: RootId,
    address: RootId,
    port_number: f64,
) -> Outcome {
    let (request, result, port) = service_request(c, delivery, callback, address, port_number)?;
    let binding = intrinsics(c)?.binding;
    let status = call_method(c, binding, "getnameinfo", &[request, address, port])?;
    if c.truthy_rooted(status)? {
        let error = dns_exception(c, status, "getnameinfo", Some(address))?;
        return refuse(c, delivery, callback, result, error);
    }
    Ok(result)
}

/// The `GetNameInfoReqWrap` of a lookup service: returns the request, its pending result and
/// the port value passed to the binding.
fn service_request(
    c: &mut Context<'_>,
    delivery: Delivery,
    callback: RootId,
    address: RootId,
    port_number: f64,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let (request, result) = request(c, "GetNameInfoReqWrap", delivery, callback)?;
    put(c, request, "hostname", address)?;
    let port = c.number(port_number);
    put(c, request, "port", port)?;
    let complete = c.host_function_named(
        crate::host::shared_vm::operation!("dnsOnLookupService"),
        "onlookupservice",
    )?;
    put(c, request, "oncomplete", complete)?;
    Ok((request, result, port))
}

/// Node's `validatePort(port)` for `lookupService`.
fn valid_port(c: &mut Context<'_>, port: RootId) -> Result<f64, RootedError> {
    let candidate = match number(c, port) {
        Some(value) => Some(value),
        None => match c.string_text(port)? {
            Some(text) if !text.trim().is_empty() => Some(c.to_number(port)?),
            _ => None,
        },
    };
    match candidate {
        Some(value) if value.fract() == 0.0 && (0.0..=f64::from(u16::MAX)).contains(&value) => {
            Ok(value)
        }
        _ => {
            let received = crate::modules::util_shared_vm::argument_type_description(c, port)?;
            let limit = u32::from(u16::MAX) + 1;
            let error = c.range_error_rooted(&format!(
                "Port should be >= 0 and < {limit}. Received {received}."
            ))?;
            crate::modules::node_errors_shared_vm::decorate_range_error(
                c,
                error,
                crate::modules::codes::SOCKET_BAD_PORT,
            )?;
            Err(c.throw(error))
        }
    }
}

/// `onlookupservice(err, hostname, service)`, with the request as receiver.
pub(crate) fn on_lookup_service(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (status, hostname, service) = (arg(c, args, 0), arg(c, args, 1), arg(c, args, THIRD_ARG));
    if c.truthy_rooted(status)? {
        let address = get(c, this, "hostname")?;
        return deliver_failure(c, this, status, "getnameinfo", address);
    }
    let promise = get(c, this, "promise")?;
    if is_undefined(c, promise) {
        deliver(c, this, Ok(&[hostname, service]))?;
    } else {
        let record = c.object_rooted()?;
        put(c, record, "hostname", hostname)?;
        put(c, record, "service", service)?;
        deliver(c, this, Ok(&[record]))?;
    }
    Ok(c.undefined())
}
