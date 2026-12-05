//! `Server` construction and options (lib/_http_server.js and `storeHTTPOptions`): the options
//! validated and stored on the server, the net server it is made on, and its listeners.

use super::*;

/// `storeHTTPOptions.call(server, options)`.
pub(crate) fn store_options(
    c: &mut Context<'_>,
    server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    store_classes(c, server, options)?;
    store_parser_options(c, server, options)?;
    store_timeouts(c, server, options)?;
    store_flags(c, server, options)?;
    store_upgrade_callback(c, server, options)
}

/// The request and response classes a server makes its exchanges with.
fn store_classes(c: &mut Context<'_>, server: RootId, options: RootId) -> Result<(), RootedError> {
    let incoming = get(c, options, "IncomingMessage")?;
    let incoming = if c.truthy_rooted(incoming)? {
        incoming
    } else {
        class(c, Class::IncomingMessage)?
    };
    put_slot(c, server, Slot::IncomingMessageClass, incoming)?;
    let response = get(c, options, "ServerResponse")?;
    let response = if c.truthy_rooted(response)? {
        response
    } else {
        class(c, Class::ServerResponse)?
    };
    put_slot(c, server, Slot::ServerResponseClass, response)
}

/// The header size limit and the lenient-parser flag.
fn store_parser_options(
    c: &mut Context<'_>,
    server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let max_header_size = get(c, options, "maxHeaderSize")?;
    if !is_undefined(c, max_header_size) {
        let maximum = c.number(MAX_SAFE_INTEGER);
        crate::modules::util_shared_vm::validate_integer(
            c,
            max_header_size,
            "maxHeaderSize",
            0.0,
            maximum,
        )?;
    }
    put(c, server, "maxHeaderSize", max_header_size)?;
    let insecure = get(c, options, "insecureHTTPParser")?;
    validate_boolean(c, insecure, "options.insecureHTTPParser")?;
    put(c, server, "insecureHTTPParser", insecure)
}

/// The request, headers and keep-alive timeouts, which the headers timeout may not exceed.
fn store_timeouts(c: &mut Context<'_>, server: RootId, options: RootId) -> Result<(), RootedError> {
    let request_timeout =
        validate_milliseconds(c, options, "requestTimeout", DEFAULT_REQUEST_TIMEOUT)?;
    put(c, server, "requestTimeout", request_timeout)?;
    let request_timeout = c.to_number(request_timeout)?;
    let headers_timeout = validate_milliseconds(
        c,
        options,
        "headersTimeout",
        DEFAULT_HEADERS_TIMEOUT.min(request_timeout),
    )?;
    put(c, server, "headersTimeout", headers_timeout)?;
    let headers = c.to_number(headers_timeout)?;
    if request_timeout > 0.0 && headers > 0.0 && headers > request_timeout {
        let received = crate::modules::util_shared_vm::range_error_received(c, headers_timeout)?;
        return Err(throw_coded(
            c,
            ErrorClass::RangeError,
            crate::modules::codes::OUT_OF_RANGE,
            &format!(
                "The value of \"headersTimeout\" is out of range. It must be <= requestTimeout. Received {received}"
            ),
        ));
    }
    for (name, default) in [
        ("keepAliveTimeout", DEFAULT_KEEP_ALIVE_TIMEOUT),
        ("keepAliveTimeoutBuffer", DEFAULT_KEEP_ALIVE_TIMEOUT_BUFFER),
        (
            "connectionsCheckingInterval",
            DEFAULT_CONNECTIONS_CHECKING_INTERVAL,
        ),
    ] {
        let value = validate_milliseconds(c, options, name, default)?;
        put(c, server, name, value)?;
    }
    Ok(())
}

/// The boolean behaviour flags: `requireHostHeader` and `rejectNonStandardBodyWrites` default
/// on their Node values; `joinDuplicateHeaders` is stored as given.
fn store_flags(c: &mut Context<'_>, server: RootId, options: RootId) -> Result<(), RootedError> {
    let require_host = get(c, options, "requireHostHeader")?;
    validate_boolean(c, require_host, "options.requireHostHeader")?;
    let require_host = if is_undefined(c, require_host) {
        c.boolean(true)
    } else {
        require_host
    };
    put(c, server, "requireHostHeader", require_host)?;
    let join = get(c, options, "joinDuplicateHeaders")?;
    validate_boolean(c, join, "options.joinDuplicateHeaders")?;
    put(c, server, "joinDuplicateHeaders", join)?;
    let reject = get(c, options, "rejectNonStandardBodyWrites")?;
    validate_boolean(c, reject, "options.rejectNonStandardBodyWrites")?;
    let reject = if is_undefined(c, reject) {
        c.boolean(false)
    } else {
        reject
    };
    put(c, server, "rejectNonStandardBodyWrites", reject)
}

/// `shouldUpgradeCallback`: the default callback, or a given function.
fn store_upgrade_callback(
    c: &mut Context<'_>,
    server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let should_upgrade = get(c, options, "shouldUpgradeCallback")?;
    let should_upgrade = if is_undefined(c, should_upgrade) {
        function(c, Member::ShouldUpgrade, "shouldUpgradeCallback", &[])?
    } else if c.is_callable_rooted(should_upgrade)? {
        should_upgrade
    } else {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(
                c,
                should_upgrade,
                "options.shouldUpgradeCallback",
                "function",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    };
    put(c, server, "shouldUpgradeCallback", should_upgrade)
}

fn validate_milliseconds(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
    default: f64,
) -> Outcome {
    let value = get(c, options, name)?;
    if is_undefined(c, value) {
        return Ok(c.number(default));
    }
    let maximum = c.number(MAX_SAFE_INTEGER);
    crate::modules::util_shared_vm::validate_integer(c, value, name, 0.0, maximum)?;
    Ok(value)
}

fn validate_boolean(c: &mut Context<'_>, value: RootId, name: &str) -> Result<(), RootedError> {
    if is_undefined(c, value)
        || c.rooted_value(value)
            .is_some_and(|value| value.as_bool().is_some())
    {
        return Ok(());
    }
    Err(
        match crate::modules::util_shared_vm::argument_type_error(c, value, name, "boolean") {
            Ok(error) | Err(error) => error,
        },
    )
}

/// The HTTP fields a server takes after its socket server is made.
pub(crate) fn initialize_server(
    c: &mut Context<'_>,
    server: RootId,
    listener: RootId,
) -> Result<(), RootedError> {
    if c.truthy_rooted(listener)? {
        on(c, server, "request", listener)?;
    }
    put_bool(c, server, "httpAllowHalfOpen", false)?;
    let track = function(c, Member::TrackConnections, "setupConnectionsTracking", &[])?;
    on(c, server, "listening", track)?;
    put_number(c, server, "timeout", 0.0)?;
    let null = c.null();
    put(c, server, "maxHeadersCount", null)?;
    put_number(c, server, "maxRequestsPerSocket", 0.0)
}

/// `options` as the server constructors take it: a listener moves to `listener`.
pub(crate) fn server_options(
    c: &mut Context<'_>,
    options: RootId,
    listener: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if c.is_callable_rooted(options)? {
        return Ok((c.object_rooted()?, options));
    }
    if is_nullish(c, options) {
        return Ok((c.object_rooted()?, listener));
    }
    if !c.is_object_rooted(options)? || c.is_array_rooted(options)? {
        return Err(
            match crate::modules::util_shared_vm::argument_type_error(
                c, options, "options", "Object",
            ) {
                Ok(error) | Err(error) => error,
            },
        );
    }
    Ok((options, listener))
}

/// `new Server(options, listener)`.
pub(super) fn construct_server(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let server_class = class(c, Class::Server)?;
    if c.new_target_rooted().is_none()
        && !(c.is_object_rooted(this)? && c.instance_of_rooted(this, server_class)?)
    {
        return c.construct_rooted(server_class, server_class, args);
    }
    let (options, listener) = (arg(c, args, 0), arg(c, args, 1));
    let (options, listener) = server_options(c, options, listener)?;
    store_options(c, this, options)?;
    let net_options = c.object_rooted()?;
    put_bool(c, net_options, "allowHalfOpen", true)?;
    let no_delay = get(c, options, "noDelay")?;
    let no_delay = if is_nullish(c, no_delay) {
        c.boolean(true)
    } else {
        no_delay
    };
    put(c, net_options, "noDelay", no_delay)?;
    for name in ["keepAlive", "keepAliveInitialDelay", "highWaterMark"] {
        let value = get(c, options, name)?;
        put(c, net_options, name, value)?;
    }
    let net = class(c, Class::Net)?;
    let net_server = get(c, net, "Server")?;
    c.call_rooted(net_server, this, &[net_options])?;
    let connection = function(c, Module::ConnectionListener, "connectionListener", &[])?;
    on(c, this, "connection", connection)?;
    initialize_server(c, this, listener)?;
    Ok(this)
}

pub(crate) fn create_server(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let server = class(c, Class::Server)?;
    let (options, listener) = (arg(c, args, 0), arg(c, args, 1));
    c.construct_rooted(server, server, &[options, listener])
}

/// The members an HTTP server class shares with `https.Server`.
pub(crate) fn install_server_methods(
    c: &mut Context<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    methods(
        c,
        prototype,
        &[
            ("close", Member::Close),
            ("closeAllConnections", Member::CloseAllConnections),
            ("closeIdleConnections", Member::CloseIdleConnections),
            ("setTimeout", Member::SetTimeout),
        ],
    )?;
    let dispose = function(c, Member::AsyncDispose, "[Symbol.asyncDispose]", &[])?;
    let key = crate::modules::fs_shared_vm::classes::well_known_symbol(
        c,
        "asyncDispose",
        "nodejs.asyncDispose",
    )?;
    c.define_data_property_rooted(prototype, key, dispose, true, true, true)?;
    Ok(())
}

pub(crate) fn build_server(c: &mut Context<'_>) -> Outcome {
    let net = class(c, Class::Net)?;
    let net_server = get(c, net, "Server")?;
    let class = constructor(c, Member::ServerConstruct, "Server")?;
    crate::modules::stream_shared_vm::inherit(c, class, net_server)?;
    let prototype = get(c, class, "prototype")?;
    install_server_methods(c, prototype)?;
    Ok(class)
}

/// `Server.prototype.setTimeout(msecs, callback)`.
pub(super) fn set_timeout(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (msecs, callback) = (arg(c, args, 0), arg(c, args, 1));
    put(c, this, "timeout", msecs)?;
    if c.truthy_rooted(callback)? {
        on(c, this, "timeout", callback)?;
    }
    Ok(this)
}

/// The default `shouldUpgradeCallback`: whether the server listens for `upgrade`.
pub(super) fn should_upgrade(c: &mut Context<'_>, this: RootId) -> Outcome {
    let listening = listener_count(c, this, "upgrade")? > 0.0;
    Ok(c.boolean(listening))
}
