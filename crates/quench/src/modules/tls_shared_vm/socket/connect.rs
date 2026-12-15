//! `tls.connect`: option normalization and validation, then the client TLS socket.
use super::*;
use crate::modules::js::THIRD_ARGUMENT;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// The default `minDHSize` of a client TLS connection, in bits.
const DEFAULT_MIN_DH_SIZE: f64 = 1024.0;

pub(crate) fn connect(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let api = super::super::facade::install(context)?;
    let allow_unauthorized = allow_unauthorized(context, api)?;
    let module = get(context, api, "module")?;
    let options = context.object_rooted()?;
    let undefined = context.undefined();
    let default_min_dh_size = context.number(DEFAULT_MIN_DH_SIZE);
    set(context, options, "minDHSize", default_min_dh_size)?;
    let first = args.first().copied().unwrap_or(undefined);
    connect_target(context, options, first)?;
    let second = args.get(1).copied().unwrap_or(undefined);
    let third = args.get(THIRD_ARGUMENT).copied();
    apply_positional_options(context, options, first, second, third)?;
    apply_tls_defaults(context, options, module)?;
    validate_min_dh_size(context, options)?;
    reject_ip_servername(context, api, options)?;
    set_reject_unauthorized(context, options, allow_unauthorized)?;
    let constructor = get(context, api, "socketConstructor")?;
    let wrapped = get(context, options, "socket")?;
    let socket = context.construct_rooted(constructor, constructor, &[wrapped, options])?;
    super::super::sessions::set_purpose(
        context,
        socket,
        super::super::sessions::Purpose::ClientConnect,
    )?;
    prepare_socket(context, socket, options)?;
    once_secure_connect(context, socket, args)?;
    if context.truthy_rooted(wrapped)? {
        start(context, undefined, &[socket])?;
    } else {
        call_method(context, socket, "connect", &[options])?;
        start(context, undefined, &[socket])?;
    }
    Ok(socket)
}

/// Releases the control transfer, and applies the connect-only timeout Node projects onto the socket.
fn prepare_socket(
    context: &mut NativeContext<'_>,
    socket: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    call_method(context, socket, "_releaseControl", &[])?;
    // Node's tls.connect() applies the timeout option to a TLS socket that it
    // creates itself before starting the underlying connection. The generic
    // TLSSocket constructor intentionally forwards only its documented socket
    // options, so project this connect-only setting here as well.
    let timeout = get(context, options, "timeout")?;
    if context.truthy_rooted(timeout)? {
        call_method(context, socket, "setTimeout", &[timeout])?;
    }
    Ok(())
}

/// The trailing callback, when callable, listens once for secureConnect.
fn once_secure_connect(
    context: &mut NativeContext<'_>,
    socket: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    if let Some(callback) = args.last().copied() {
        if context.is_callable_rooted(callback)? {
            let event = context.string_rooted("secureConnect");
            call_method(context, socket, "once", &[event, callback])?;
        }
    }
    Ok(())
}

/// `net.connect`'s first argument: an options object, a local path, or a TCP port.
fn connect_target(
    context: &mut NativeContext<'_>,
    options: RootId,
    first: RootId,
) -> Result<(), RootedError> {
    if context.is_object_rooted(first)? {
        copy_options(context, options, first)?;
        return Ok(());
    }
    // Match net.connect's overload: a non-numeric string is a local
    // socket path, while a numeric string is a TCP port.
    let is_path = if context.string_text(first)?.is_some() {
        let zero = context.number(0.0);
        let numeric = context.subtract_rooted(first, zero)?;
        !context
            .rooted_value(numeric)
            .and_then(|value| value.as_number())
            .is_some_and(|number| number >= 0.0)
    } else {
        false
    };
    set(
        context,
        options,
        if is_path { "path" } else { "port" },
        first,
    )?;
    Ok(())
}

/// Node's `normalizeConnectArgs()` reads the trailing arguments: a second string is the host
/// only for the `(port, host)` overload, and object arguments supply more options.
fn apply_positional_options(
    context: &mut NativeContext<'_>,
    options: RootId,
    first: RootId,
    second: RootId,
    third: Option<RootId>,
) -> Result<(), RootedError> {
    // When the first argument is an options object, a trailing string is ignored.
    if context.string_text(second)?.is_some() && !context.is_object_rooted(first)? {
        set(context, options, "host", second)?;
    } else if context.is_object_rooted(second)? && !context.is_callable_rooted(second)? {
        copy_options(context, options, second)?;
    }
    if let Some(third) = third {
        if context.is_object_rooted(third)? && !context.is_callable_rooted(third)? {
            copy_options(context, options, third)?;
        }
    }
    Ok(())
}

/// The default cipher list and identity checker that `tls.connect()` projects onto the options.
fn apply_tls_defaults(
    context: &mut NativeContext<'_>,
    options: RootId,
    module: RootId,
) -> Result<(), RootedError> {
    // `tls.connect()` passes the effective default cipher list through to
    // createSecureContext(). Node exposes this in the options object, and
    // callers that wrap createSecureContext rely on seeing the same default
    // as `tls.DEFAULT_CIPHERS`.
    let ciphers = get(context, options, "ciphers")?;
    if context
        .rooted_value(ciphers)
        .is_some_and(|value| value.is_undefined())
    {
        let default_ciphers = get(context, module, "DEFAULT_CIPHERS")?;
        set(context, options, "ciphers", default_ciphers)?;
    }
    let check_was_provided = context.has_own_property_rooted(options, "checkServerIdentity")?;
    if !check_was_provided {
        let check = get(context, module, "checkServerIdentity")?;
        set(context, options, "checkServerIdentity", check)?;
    }
    let check = get(context, options, "checkServerIdentity")?;
    if !context.is_callable_rooted(check)? {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            check,
            "options.checkServerIdentity",
            "function",
        )?);
    }
    Ok(())
}

/// Validates TLS-only connect options before delegating endpoint validation
/// to net.Socket.connect(). Node reports an invalid minDHSize even when
/// the caller also omitted the port, so the TLS option error takes
/// precedence over the later missing-endpoint error.
fn validate_min_dh_size(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<(), RootedError> {
    let min_dh_size = get(context, options, "minDHSize")?;
    let Some(number) = context
        .rooted_value(min_dh_size)
        .and_then(|value| value.as_number())
    else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            min_dh_size,
            "options.minDHSize",
            "number",
        )?);
    };
    // `validateNumber()` accepts positive fractional values and +Infinity;
    // it rejects values below one and NaN, but applies no upper bound.
    if number < 1.0 || number.is_nan() {
        let received = crate::modules::util_shared_vm::range_error_received(context, min_dh_size)?;
        return Err(throw_plain_coded(
            context,
            ErrorClass::RangeError,
            crate::modules::codes::OUT_OF_RANGE,
            &format!(
                "The value of \"options.minDHSize\" is out of range. It must be >= 1. Received {received}"
            ),
        ));
    }
    Ok(())
}

fn reject_ip_servername(
    context: &mut NativeContext<'_>,
    api: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let servername = get(context, options, "servername")?;
    if !context.truthy_rooted(servername)? {
        return Ok(());
    }
    let net = get(context, api, "identityNet")?;
    let is_ip = get(context, net, "isIP")?;
    let is_ip = context.call_rooted(is_ip, net, &[servername])?;
    if context.truthy_rooted(is_ip)? {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            context,
            servername,
            "options.servername",
            "Setting the TLS ServerName to an IP address is not permitted.",
        )?);
    }
    Ok(())
}

fn set_reject_unauthorized(
    context: &mut NativeContext<'_>,
    options: RootId,
    allow_unauthorized: bool,
) -> Result<(), RootedError> {
    let reject = if context.has_own_property_rooted(options, "rejectUnauthorized")? {
        let reject = get(context, options, "rejectUnauthorized")?;
        !context
            .rooted_value(reject)
            .is_some_and(|value| value.as_bool() == Some(false))
    } else {
        !allow_unauthorized
    };
    let reject = context.boolean(reject);
    set(context, options, "rejectUnauthorized", reject)
}
