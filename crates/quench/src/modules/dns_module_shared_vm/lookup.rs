//! `lookup` (`dns.lookup` and `dns/promises.lookup`): the options it reads, the outcomes it
//! knows without a lookup, and the `getaddrinfo` request for the rest.

use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::delivery::{ip_family, number, Delivery};
use super::errors::dns_exception;
use super::intrinsics::{intrinsic, intrinsics};
use super::request::{deliver, deliver_failure, refuse, request};
use super::tables::{FAMILIES, FAMILY_LIST, IPV4, IPV6, ORDERS, ORDER_LIST, THIRD_ARG};
use crate::modules::js::{arg, call_method, get, is_nullish, is_undefined, put, Context, Outcome};
use crate::modules::util_shared_vm::{validate_boolean, validate_function};
use quench_runtime::{RootId, RootedError};

/// The settings `lookup(hostname, options)` reads.
struct LookupOptions {
    family: f64,
    hints: f64,
    all: bool,
    order: String,
}

fn one_of_family(c: &mut Context<'_>, value: RootId, name: &str) -> Result<f64, RootedError> {
    match number(c, value).filter(|family| FAMILIES.contains(family)) {
        Some(family) => Ok(family),
        None => Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            name,
            &format!("must be one of: {FAMILY_LIST}"),
        )?),
    }
}

fn lookup_options(c: &mut Context<'_>, options: RootId) -> Result<LookupOptions, RootedError> {
    let order = intrinsic(c, "order")?;
    let mut settings = LookupOptions {
        family: 0.0,
        hints: 0.0,
        all: false,
        order: c.to_string(order)?,
    };
    if number(c, options).is_some() {
        settings.family = one_of_family(c, options, "family")?;
        return Ok(settings);
    }
    if c.is_object_rooted(options)? {
        apply_hints_and_family(c, options, &mut settings)?;
        apply_all_and_verbatim(c, options, &mut settings)?;
        apply_order(c, options, &mut settings)?;
    }
    Ok(settings)
}

fn apply_hints_and_family(
    c: &mut Context<'_>,
    options: RootId,
    settings: &mut LookupOptions,
) -> Result<(), RootedError> {
    let hints = get(c, options, "hints")?;
    if !is_nullish(c, hints) {
        settings.hints = hints_flags(c, hints)?;
    }
    let family = get(c, options, "family")?;
    if !is_nullish(c, family) {
        settings.family = family_value(c, family)?;
    }
    Ok(())
}

/// `options.hints`: a number whose bits are all `AI_*` flags the binding knows.
fn hints_flags(c: &mut Context<'_>, hints: RootId) -> Result<f64, RootedError> {
    let Some(value) = number(c, hints) else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            c,
            hints,
            "options.hints",
            "number",
        )?);
    };
    let hints = f64::from(value as i64 as u32);
    let binding = intrinsics(c)?.binding;
    let mut known = 0u32;
    for name in ["AI_ADDRCONFIG", "AI_ALL", "AI_V4MAPPED"] {
        let flag = get(c, binding, name)?;
        known |= number(c, flag).unwrap_or(0.0) as u32;
    }
    if hints as u32 & !known != 0 {
        let shown = c.number(hints);
        return Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            shown,
            "hints",
            "is invalid",
        )?);
    }
    Ok(hints)
}

/// `options.family`: `'IPv4'`, `'IPv6'`, or one of the numeric families.
fn family_value(c: &mut Context<'_>, family: RootId) -> Result<f64, RootedError> {
    Ok(match c.string_text(family)?.as_deref() {
        Some("IPv4") => IPV4,
        Some("IPv6") => IPV6,
        _ => one_of_family(c, family, "options.family")?,
    })
}

fn apply_all_and_verbatim(
    c: &mut Context<'_>,
    options: RootId,
    settings: &mut LookupOptions,
) -> Result<(), RootedError> {
    let all = get(c, options, "all")?;
    if !is_nullish(c, all) {
        settings.all = validate_boolean(c, all, "options.all")?;
    }
    let verbatim = get(c, options, "verbatim")?;
    if !is_nullish(c, verbatim) {
        let verbatim = validate_boolean(c, verbatim, "options.verbatim")?;
        if verbatim { ORDERS[0].0 } else { ORDERS[1].0 }.clone_into(&mut settings.order);
    }
    Ok(())
}

/// `options.order`, which overrides the `verbatim` spelling.
fn apply_order(
    c: &mut Context<'_>,
    options: RootId,
    settings: &mut LookupOptions,
) -> Result<(), RootedError> {
    let order = get(c, options, "order")?;
    if !is_nullish(c, order) {
        settings.order = validate_order(c, order, "options.order")?;
    }
    Ok(())
}

pub(super) fn validate_order(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<String, RootedError> {
    match c.string_text(value)? {
        Some(order) if ORDERS.iter().any(|(known, _)| *known == order) => Ok(order),
        _ => Err(crate::modules::util_shared_vm::argument_value_error(
            c,
            value,
            name,
            &format!("must be one of: {ORDER_LIST}"),
        )?),
    }
}

/// DEP0118, once: a falsy hostname is accepted only for compatibility.
fn warn_invalid_hostname(c: &mut Context<'_>, hostname: RootId) -> Result<(), RootedError> {
    let holder = intrinsics(c)?.holder;
    let warned = get(c, holder, "warned")?;
    if c.truthy_rooted(warned)? {
        return Ok(());
    }
    let yes = c.boolean(true);
    put(c, holder, "warned", yes)?;
    let shown = c.to_string(hostname)?;
    let global = c.global_root()?;
    let process = get(c, global, "process")?;
    let message = c.string_rooted(&format!(
        "The provided hostname \"{shown}\" is not a valid hostname, and is supported in the dns module solely for compatibility."
    ));
    let kind = c.string_rooted("DeprecationWarning");
    let code = c.string_rooted("DEP0118");
    call_method(c, process, "emitWarning", &[message, kind, code])?;
    Ok(())
}

fn address_record(c: &mut Context<'_>, address: RootId, family: f64) -> Outcome {
    let record = c.object_rooted()?;
    put(c, record, "address", address)?;
    let family = c.number(family);
    put(c, record, "family", family)?;
    Ok(record)
}

/// An outcome known without a lookup: an empty or numeric hostname.
fn immediate(
    c: &mut Context<'_>,
    delivery: Delivery,
    callback: RootId,
    values: &[RootId],
) -> Outcome {
    match delivery {
        Delivery::Promise => {
            let promise = c.pending_promise_rooted()?;
            let value = values.first().copied().unwrap_or_else(|| c.undefined());
            c.resolve_promise_rooted(promise, value)?;
            Ok(promise)
        }
        Delivery::Callback => {
            let mut arguments = vec![c.null()];
            arguments.extend_from_slice(values);
            crate::modules::stream_shared_vm::next_tick(c, callback, &arguments)?;
            c.object_rooted()
        }
    }
}

/// The `(options, callback)` slots of a lookup: a callback given in the options slot moves to
/// the callback slot, and options that are neither an object nor an integer are refused.
fn options_and_callback(
    c: &mut Context<'_>,
    delivery: Delivery,
    args: &[RootId],
) -> Result<(RootId, RootId), RootedError> {
    let mut options = arg(c, args, 1);
    let mut callback = arg(c, args, THIRD_ARG);
    if delivery == Delivery::Callback && c.is_callable_rooted(options)? {
        callback = options;
        options = c.undefined();
    } else if is_invalid_options(c, options)? {
        reject_options(c, delivery, args, options, callback)?;
    } else if delivery == Delivery::Callback {
        validate_function(c, callback, "callback")?;
    }
    Ok((options, callback))
}

fn is_invalid_options(c: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    Ok(
        !is_undefined(c, options)
            && number(c, options).is_none()
            && !c.is_object_rooted(options)?,
    )
}

/// Options of the wrong type: a callback is checked first, then the type error is thrown.
fn reject_options(
    c: &mut Context<'_>,
    delivery: Delivery,
    args: &[RootId],
    options: RootId,
    callback: RootId,
) -> Result<(), RootedError> {
    if delivery == Delivery::Callback {
        let target = if args.len() == THIRD_ARG {
            options
        } else {
            callback
        };
        validate_function(c, target, "callback")?;
    }
    Err(
        crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            options,
            "options",
            "of type object or integer",
        )?,
    )
}

pub(crate) fn lookup_callback(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    lookup(c, Delivery::Callback, args)
}

pub(crate) fn lookup_promise(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    lookup(c, Delivery::Promise, args)
}

fn lookup(c: &mut Context<'_>, delivery: Delivery, args: &[RootId]) -> Outcome {
    let hostname = arg(c, args, 0);
    if c.truthy_rooted(hostname)? {
        crate::modules::util_shared_vm::validate_string(c, hostname, "hostname")?;
    }
    let (options, callback) = options_and_callback(c, delivery, args)?;
    let settings = lookup_options(c, options)?;
    if !c.truthy_rooted(hostname)? {
        return empty_hostname_lookup(c, delivery, hostname, callback, &settings);
    }
    let text = c.to_string(hostname)?;
    let matched = ip_family(&text);
    if matched != 0.0 {
        return literal_lookup(c, delivery, hostname, callback, &settings, matched);
    }
    start_getaddrinfo(c, delivery, hostname, callback, &settings)
}

/// An empty hostname: DEP0118's warning, then an address-less answer for the family asked.
fn empty_hostname_lookup(
    c: &mut Context<'_>,
    delivery: Delivery,
    hostname: RootId,
    callback: RootId,
    settings: &LookupOptions,
) -> Outcome {
    warn_invalid_hostname(c, hostname)?;
    if settings.all {
        let empty = c.array_rooted(&[])?;
        return immediate(c, delivery, callback, &[empty]);
    }
    let family = if settings.family == IPV6 { IPV6 } else { IPV4 };
    let null = c.null();
    match delivery {
        Delivery::Promise => {
            let record = address_record(c, null, family)?;
            immediate(c, delivery, callback, &[record])
        }
        Delivery::Callback => {
            let family = c.number(family);
            immediate(c, delivery, callback, &[null, family])
        }
    }
}

/// A numeric hostname: the address itself, known without a lookup.
fn literal_lookup(
    c: &mut Context<'_>,
    delivery: Delivery,
    hostname: RootId,
    callback: RootId,
    settings: &LookupOptions,
    matched: f64,
) -> Outcome {
    let record = address_record(c, hostname, matched)?;
    match (delivery, settings.all) {
        (_, true) => {
            let list = c.array_rooted(&[record])?;
            immediate(c, delivery, callback, &[list])
        }
        (Delivery::Promise, false) => immediate(c, delivery, callback, &[record]),
        (Delivery::Callback, false) => {
            let family = c.number(matched);
            immediate(c, delivery, callback, &[hostname, family])
        }
    }
}

/// Start `getaddrinfo` for `hostname`; a refused call is reported through `delivery`.
fn start_getaddrinfo(
    c: &mut Context<'_>,
    delivery: Delivery,
    hostname: RootId,
    callback: RootId,
    settings: &LookupOptions,
) -> Outcome {
    let (request, result, family) = getaddrinfo_request(c, delivery, hostname, callback, settings)?;
    let binding = intrinsics(c)?.binding;
    let order_constant = ORDERS
        .iter()
        .find(|(name, _)| *name == settings.order)
        .map_or(ORDERS[0].1, |(_, constant)| constant);
    let order = get(c, binding, order_constant)?;
    let hints = c.number(settings.hints);
    let status = call_method(
        c,
        binding,
        "getaddrinfo",
        &[request, hostname, family, hints, order],
    )?;
    if c.truthy_rooted(status)? {
        let error = dns_exception(c, status, "getaddrinfo", Some(hostname))?;
        return refuse(c, delivery, callback, result, error);
    }
    Ok(result)
}

/// The `GetAddrInfoReqWrap` of a lookup, with the fields its completion reads; returns the
/// request, its pending result and the family value passed to the binding.
fn getaddrinfo_request(
    c: &mut Context<'_>,
    delivery: Delivery,
    hostname: RootId,
    callback: RootId,
    settings: &LookupOptions,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let (request, result) = request(c, "GetAddrInfoReqWrap", delivery, callback)?;
    let family = c.number(settings.family);
    put(c, request, "family", family)?;
    put(c, request, "hostname", hostname)?;
    let all = c.boolean(settings.all);
    install_members(
        c,
        request,
        &[
            Member::Data(Key::Name("all"), DataValue::Capture(0)),
        ],
        Attrs::HIDDEN,
        &[all],
    )?;
    let complete = c.host_function_named(
        crate::host::shared_vm::operation!("dnsOnLookup"),
        if settings.all {
            "onlookupall"
        } else {
            "onlookup"
        },
    )?;
    put(c, request, "oncomplete", complete)?;
    Ok((request, result, family))
}

/// Whether a lookup's result is delivered to a callback or to a promise.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Callback,
    Promise,
}

/// The request fields `onlookup` and `onlookupall` read when the binding completes.
struct Completion {
    family: f64,
    all: bool,
    delivery: Delivery,
}

fn completion(c: &mut Context<'_>, this: RootId) -> Result<Completion, RootedError> {
    let family = get(c, this, "family")?;
    let all = get(c, this, "all")?;
    let promise = get(c, this, "promise")?;
    Ok(Completion {
        family: number(c, family).unwrap_or(0.0),
        all: c.truthy_rooted(all)?,
        delivery: if is_undefined(c, promise) {
            Delivery::Callback
        } else {
            Delivery::Promise
        },
    })
}

/// `onlookup(err, addresses)` / `onlookupall(err, addresses)`, with the request as receiver.
pub(crate) fn on_lookup(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (status, addresses) = (arg(c, args, 0), arg(c, args, 1));
    if c.truthy_rooted(status)? {
        let hostname = get(c, this, "hostname")?;
        return deliver_failure(c, this, status, "getaddrinfo", hostname);
    }
    let fields = completion(c, this)?;
    let entries = c.array_like_values_rooted(addresses)?;
    if fields.all {
        deliver_all_addresses(c, this, fields.family, entries)?;
    } else {
        deliver_first_address(c, this, &fields, entries)?;
    }
    Ok(c.undefined())
}

/// The address family of `address`: the one asked for, or the one its text has.
fn family_of(c: &mut Context<'_>, family: f64, address: RootId) -> Result<f64, RootedError> {
    if family != 0.0 {
        return Ok(family);
    }
    let text = c.to_string(address)?;
    Ok(ip_family(&text))
}

fn deliver_all_addresses(
    c: &mut Context<'_>,
    this: RootId,
    family: f64,
    entries: Vec<RootId>,
) -> Result<(), RootedError> {
    let mut records = Vec::with_capacity(entries.len());
    for address in entries {
        let family = family_of(c, family, address)?;
        records.push(address_record(c, address, family)?);
    }
    let list = c.array_rooted(&records)?;
    deliver(c, this, Ok(&[list]))
}

fn deliver_first_address(
    c: &mut Context<'_>,
    this: RootId,
    fields: &Completion,
    entries: Vec<RootId>,
) -> Result<(), RootedError> {
    let address = entries.first().copied().unwrap_or_else(|| c.undefined());
    let resolved_family = family_of(c, fields.family, address)?;
    if fields.delivery == Delivery::Promise {
        let record = address_record(c, address, resolved_family)?;
        deliver(c, this, Ok(&[record]))
    } else {
        let family = c.number(resolved_family);
        deliver(c, this, Ok(&[address, family]))
    }
}
